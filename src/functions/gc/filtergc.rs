// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P};
use crate::core::exec::owned::TT_THREAD;
use crate::core::logging::log;
use crate::core::luau::heap::{collect_gc_objects, gc_global, push_gc_array};
use crate::core::luau::offsets::{
    CL_NUPS, P_IS_VARARG, P_K, P_NUMPARAMS, P_SIZEK, P_SIZEP, TT_FUNCTION, TT_TABLE, TT_USERDATA, T_METATABLE,
};
use crate::core::luau::stack::{lua_arg_bool, lua_arg_string, lua_push_nil, table_ptr};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::values::{
    GcPause, RawValue, lua_push_raw, raw_equal, read_value, same_value, table_any, table_entries,
    tstring_bytes, upvalue_value,
};
use crate::functions::closures::checks::is_executor_closure;
use crate::functions::debug::info::closure_debugname;
use crate::functions::identity::caps::is_exec_thread;

#[derive(Default)]
struct FunctionFilter {
    name: Option<Vec<u8>>,
    ignore_executor: bool,
    constants: Option<Vec<RawValue>>,
    upvalues: Option<Vec<RawValue>>,
    is_c: Option<bool>,
    variadic: Option<bool>,
    proto_count: Option<usize>,
    param_count: Option<usize>,
    const_count: Option<usize>,
    up_count: Option<usize>,
}

#[derive(Default)]
struct TableFilter {
    keys: Option<Vec<RawValue>>,
    values: Option<Vec<RawValue>>,
    pairs: Option<Vec<(RawValue, RawValue)>>,
    metatable: Option<usize>,
}

enum GcFilter {
    Function(FunctionFilter),
    Table(TableFilter),
    Thread { ignore_executor: bool },
    Userdata,
}

unsafe fn parse_gc_filter(
    kind: &str,
    options: usize,
    skip: &mut std::collections::HashSet<usize>,
) -> Result<GcFilter, String> {
    let mut filter = match kind {
        "function" => GcFilter::Function(FunctionFilter { ignore_executor: true, ..Default::default() }),
        "table" => GcFilter::Table(TableFilter::default()),
        "thread" => GcFilter::Thread { ignore_executor: true },
        "userdata" => GcFilter::Userdata,
        _ => return Err("filtergc: filterType must be \"function\", \"table\", \"thread\" or \"userdata\"".into()),
    };
    skip.insert(options);
    for (key, value) in table_entries(options) {
        if key.tt != 5 {
            return Err("filtergc: option names must be strings".into());
        }
        let name = String::from_utf8_lossy(tstring_bytes(key.value)).into_owned();
        let wrong_type = || format!("filtergc: wrong type for option '{name}'");
        let mut table = || {
            if value.tt != TT_TABLE {
                return Err(wrong_type());
            }
            skip.insert(value.value);
            Ok(table_entries(value.value))
        };
        let values_of = |entries: Vec<(RawValue, RawValue)>| -> Vec<RawValue> {
            entries.into_iter().map(|(_, v)| v).collect()
        };
        match (&mut filter, name.as_str()) {
            (GcFilter::Function(f), "Name") => {
                if value.tt != 5 {
                    return Err(wrong_type());
                }
                f.name = Some(tstring_bytes(value.value).to_vec());
            }
            (
                GcFilter::Function(FunctionFilter { ignore_executor, .. }) | GcFilter::Thread { ignore_executor },
                "IgnoreExecutor",
            ) => {
                if value.tt != 1 {
                    return Err(wrong_type());
                }
                *ignore_executor = value.value as u32 != 0;
            }
            (GcFilter::Function(f), "Constants") => f.constants = Some(values_of(table()?)),
            (GcFilter::Function(f), "Upvalues") => f.upvalues = Some(values_of(table()?)),
            (GcFilter::Function(f), "IsCClosure") | (GcFilter::Function(f), "IsVariadic") => {
                if value.tt != 1 {
                    return Err(wrong_type());
                }
                let b = Some(value.value as u32 != 0);
                if name == "IsCClosure" { f.is_c = b } else { f.variadic = b }
            }
            (GcFilter::Function(f), "ProtoCount" | "ParameterCount" | "ConstantCount" | "UpvalueCount") => {
                if value.tt != 3 {
                    return Err(wrong_type());
                }
                let n = Some(f64::from_bits(value.value as u64) as usize);
                match name.as_str() {
                    "ProtoCount" => f.proto_count = n,
                    "ParameterCount" => f.param_count = n,
                    "ConstantCount" => f.const_count = n,
                    _ => f.up_count = n,
                }
            }
            (GcFilter::Function(_), "Hash") => {
                return Err("filtergc: option 'Hash' is not supported (no getfunctionhash)".into());
            }
            (GcFilter::Table(f), "Keys") => f.keys = Some(values_of(table()?)),
            (GcFilter::Table(f), "Values") => f.values = Some(values_of(table()?)),
            (GcFilter::Table(f), "KeyValuePairs") => f.pairs = Some(table()?),
            (GcFilter::Table(f), "Metatable") => {
                if value.tt != TT_TABLE {
                    return Err(wrong_type());
                }
                f.metatable = Some(value.value);
            }
            _ => return Err(format!("filtergc: unknown {kind} filter option '{name}'")),
        }
    }
    Ok(filter)
}

unsafe fn table_matches(t: usize, f: &TableFilter) -> bool {
    f.metatable.is_none_or(|mt| *((t + T_METATABLE) as *const usize) == mt)
        && f.keys.iter().flatten().all(|&want| table_any(t, |k, _| raw_equal(k, want)))
        && f.values.iter().flatten().all(|&want| table_any(t, |_, v| same_value(v, want)))
        && f.pairs.iter().flatten().all(|&(wk, wv)| table_any(t, |k, v| raw_equal(k, wk) && same_value(v, wv)))
}

unsafe fn function_matches(c: usize, f: &FunctionFilter) -> bool {
    let is_c = *((c + CL_IS_C) as *const u8) != 0;
    if f.ignore_executor && is_executor_closure(c) {
        return false;
    }
    let proto = if is_c { 0 } else { *((c + CL_P) as *const usize) };
    if let Some(name) = &f.name {
        if closure_debugname(c).as_deref() != Some(name.as_slice()) {
            return false;
        }
    }
    if f.is_c.is_some_and(|w| w != is_c) || f.up_count.is_some_and(|n| *((c + CL_NUPS) as *const u8) as usize != n) {
        return false;
    }
    if f.proto_count.is_some() || f.param_count.is_some() || f.variadic.is_some() || f.const_count.is_some() {
        if proto == 0 {
            return false;
        }
        if f.proto_count.is_some_and(|n| (*((proto + P_SIZEP) as *const i32)).max(0) as usize != n)
            || f.param_count.is_some_and(|n| *((proto + P_NUMPARAMS) as *const u8) as usize != n)
            || f.variadic.is_some_and(|v| (*((proto + P_IS_VARARG) as *const u8) != 0) != v)
            || f.const_count.is_some_and(|n| (*((proto + P_SIZEK) as *const i32)).max(0) as usize != n)
        {
            return false;
        }
    }
    if let Some(wanted) = &f.constants {
        if proto == 0 {
            return false;
        }
        let k = *((proto + P_K) as *const usize);
        let sizek = (*((proto + P_SIZEK) as *const i32)).max(0) as usize;
        if !wanted.iter().all(|&w| k != 0 && (0..sizek).any(|i| same_value(read_value(k + 16 * i), w))) {
            return false;
        }
    }
    if let Some(wanted) = &f.upvalues {
        if proto == 0 {
            return false;
        }
        let nup = *((c + CL_NUPS) as *const u8) as usize;
        if !wanted.iter().all(|&w| (0..nup).any(|i| same_value(upvalue_value(c, i), w))) {
            return false;
        }
    }
    true
}

unsafe fn filtergc(l: usize) -> Result<(), String> {
    let kind = lua_arg_string(l, 0).unwrap_or_default();
    let options = table_ptr(l, 2);
    if options == 0 {
        return Err("filtergc: filterOptions must be a table".into());
    }
    let return_one = lua_arg_bool(l, 2);
    let global = gc_global(l).ok_or("filtergc: VM primitives unresolved")?;
    let mut skip = std::collections::HashSet::new();
    let filter = parse_gc_filter(&kind, options, &mut skip)?;
    let _pause = GcPause::new(global);
    let tt = match filter {
        GcFilter::Function(_) => TT_FUNCTION,
        GcFilter::Table(_) => TT_TABLE,
        GcFilter::Thread { .. } => u32::from(TT_THREAD),
        GcFilter::Userdata => TT_USERDATA,
    };
    let mut objs = collect_gc_objects(global, |t| t == tt);
    objs.retain(|&(addr, _)| {
        !skip.contains(&addr)
            && match &filter {
                GcFilter::Function(f) => function_matches(addr, f),
                GcFilter::Table(f) => table_matches(addr, f),
                GcFilter::Thread { ignore_executor } => !(*ignore_executor && is_exec_thread(addr)),
                GcFilter::Userdata => true,
            }
    });
    log!(&format!("filtergc: kind={kind} -> {} matches", objs.len()));
    if !return_one {
        push_gc_array(l, &objs);
    } else if let Some(&(value, tt)) = objs.first() {
        lua_push_raw(l, RawValue { value, extra: 0, tt });
    } else {
        lua_push_nil(l);
    }
    Ok(())
}

pub(crate) extern "C" fn rk_filtergc(l: usize) -> i32 {
    match unsafe { filtergc(l) } {
        Ok(()) => 1,
        Err(msg) => unsafe { lua_raise(l, &msg) },
    }
}
