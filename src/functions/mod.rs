// SPDX-License-Identifier: AGPL-3.0-or-later
pub mod crypt;
pub(crate) mod dialogs;
pub mod drawing;
pub mod http;
pub mod instances;
pub mod scripts;
pub(crate) mod security;
pub mod websocket;

#[cfg(target_os = "linux")]
pub(crate) mod filesystem;
#[cfg(target_os = "linux")]
pub(crate) mod closures;
#[cfg(target_os = "linux")]
pub(crate) mod compat;
#[cfg(target_os = "linux")]
pub(crate) mod console;
#[cfg(target_os = "linux")]
pub(crate) mod environment;
#[cfg(target_os = "linux")]
pub(crate) mod gc;
#[cfg(target_os = "linux")]
pub(crate) mod misc;
#[cfg(target_os = "linux")]
pub(crate) mod metatable;
#[cfg(target_os = "linux")]
pub(crate) mod signals;
#[cfg(target_os = "linux")]
pub(crate) mod identity;
#[cfg(target_os = "linux")]
pub(crate) mod debug;
#[cfg(target_os = "linux")]
pub(crate) mod input;
#[cfg(target_os = "linux")]
pub(crate) mod external;
pub(crate) mod sdl;
pub(crate) mod raknet;
pub(crate) mod fflags;
pub(crate) mod widgets;

use crate::core::roblox::state::LuaState;
use crate::core::luau::vm;
use crate::core::diagnostics::dumps::{rk_capdump, rk_iddump, rk_protodump, rk_sigdump, rk_udump};
use crate::core::logging::{RateLimit, log};
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_PUSHCCLOSURE_ADDR, LUA_RAWSETFIELD_ADDR};
use crate::core::luau::offsets::{LUA_GLOBALSINDEX, TT_STRING, T_FLAGS};
use crate::core::luau::stack::{table_ptr, top_slot};
use crate::core::luau::thunk::set_function;
use crate::core::luau::types::{CreateTableFn, SetFieldFn};
use crate::core::luau::values::{
    lua_push_raw, raw_field, read_value, table_entries, tstring_bytes, write_value,
};
use crate::functions::closures::checks::{rk_iscclosure, rk_isexecutorclosure, rk_islclosure};
use crate::functions::closures::forward::rk_newcclosure;
use crate::functions::closures::hook::{rk_clonefunction, rk_hookfunction, rk_isfunctionhooked, rk_restorefunction};
use crate::functions::closures::loadstring::rk_loadstring;
use crate::functions::compat::strict;
use crate::functions::crypt::aes::{rk_crypt_decrypt, rk_crypt_encrypt};
use crate::functions::crypt::api::{
    rk_crypt_b64decode, rk_crypt_b64encode, rk_crypt_generatebytes, rk_crypt_generatekey,
    rk_crypt_hash, rk_crypt_hmac, rk_crypt_lz4compress, rk_crypt_lz4decompress, rk_crypt_random,
};
use crate::functions::debug::constants::{
    rk_debug_getconstant, rk_debug_getconstants, rk_debug_setconstant,
};
use crate::functions::debug::info::rk_debug_getinfo;
use crate::functions::debug::protos::{rk_debug_getproto, rk_debug_getprotos, wrap_debug_info};
use crate::functions::debug::stack::{rk_debug_getstack, rk_debug_setstack};
use crate::functions::debug::upvalues::{
    rk_debug_getupvalue, rk_debug_getupvalues, rk_debug_setupvalue,
};
use crate::functions::environment::{
    game_globals, rk_finish, rk_getfenv, rk_getgenv, rk_getrenv, rk_name,
};
use crate::functions::filesystem::{rk_movefile, rk_renamefile, 
    rk_appendfile, rk_delfile, rk_delfolder, rk_getcustomasset, rk_isfile, rk_isfolder,
    rk_listfiles, rk_loadfile, rk_makefolder, rk_readfile, rk_writefile,
};
use crate::functions::gc::filtergc::rk_filtergc;
use crate::functions::console::{
    rk_rconsoleclear, rk_rconsoleerr, rk_rconsoleinfo, rk_rconsoleinput, rk_rconsolename, rk_rconsoleprint,
    rk_rconsolewarn,
};
#[cfg(target_os = "linux")]
use crate::functions::external::rk_messagebox;
use crate::functions::console::{rk_rconsolehidden, rk_rconsolehide, rk_rconsoleshow};
use crate::functions::gc::getgc::{rk_getgc, rk_heap_instances};
use crate::functions::http::api::{
    rk_http_poll, rk_http_yielding, rk_httpget, rk_httpget_start, rk_httppost, rk_httppost_start,
    rk_request, rk_request_start,
};
use crate::functions::identity::api::{
    rk_getthreadidentity, rk_idbump, rk_idrestore, rk_rawidentity, rk_setthreadidentity,
};
use crate::functions::identity::elevate::{rk_capsnap, rk_elevate, rk_markself};
use crate::functions::instances::cache::{
    rk_cache_invalidate, rk_cache_iscached, rk_cache_replace, rk_cloneref,
};
use crate::functions::instances::lookup::rk_compareinstances;
use crate::functions::instances::members::{rk_getcallbackvalue, rk_hold_duration, rk_properties, rk_raw_property, rk_render_bindings, rk_scriptable};
use crate::functions::metatable::hookmetamethod::rk_hookmetamethod;
use crate::functions::metatable::namecall::{rk_index_hook, rk_namecall_hook, rk_spoof_register};
use crate::functions::metatable::raw::{
    rk_getnamecallmethod, rk_getrawmetatable, rk_isreadonly, rk_makereadonly, rk_setnamecallmethod,
    rk_setrawmetatable, rk_setreadonly,
};
use crate::functions::misc::gate::{rk_gameok, rk_notgame};
use crate::functions::misc::teleport;
use crate::functions::misc::info::{
    rk_checkcaller, rk_executecode, rk_getclipboard, rk_gethwid, rk_getreg, rk_identifyexecutor,
    rk_setclipboard,
};
use crate::functions::scripts::bytecode::{
    rk_decompile_poll, rk_decompile_start, rk_scriptbytecode, rk_scriptclosure, rk_scripthash,
};
use crate::functions::scripts::env::rk_scriptenv;
use crate::functions::scripts::hash::rk_getfunctionhash;
use crate::functions::scripts::running::{
    rk_getcallingscript, rk_getscriptfromthread, rk_getscriptthread, rk_loaded_modules, rk_running_scripts,
    rk_thread_scripts,
};
use crate::functions::signals::api::{rk_connection_op, rk_connections, rk_signal_handlers};
use crate::functions::signals::replicate::rk_replicatesignal;

pub(crate) unsafe fn install_executor_api(l: usize) {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let setf = LUA_RAWSETFIELD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if pcc == 0 || setf == 0 {
        log!("exec: executor-API primitives unresolved, skipping global injection");
        return;
    }
    crate::core::luau::heap::speed_up_gc(l);
    let setfield: SetFieldFn = std::mem::transmute(setf);
    let inject = |name: &'static [u8], f: vm::CFunction| set_function(l, LUA_GLOBALSINDEX, "", name, f);
    inject(b"__rk_gameok\0", rk_gameok);
    inject(b"__rk_queueonteleport\0", teleport::rk_queueonteleport);
    inject(b"__rk_clearteleportqueue\0", teleport::rk_clearteleportqueue);
    inject(b"__rk_teleporting\0", teleport::rk_teleporting);
    inject(b"__rk_httpget\0", rk_httpget);
    inject(b"__rk_namecall_hook\0", rk_namecall_hook);
    inject(b"__rk_index_hook\0", rk_index_hook);
    inject(b"__rk_spoof_register\0", rk_spoof_register);
    inject(b"__rk_httppost\0", rk_httppost);
    inject(b"__rk_httpget_start\0", rk_httpget_start);
    inject(b"__rk_httppost_start\0", rk_httppost_start);
    inject(b"__rk_request_start\0", rk_request_start);
    inject(b"__rk_http_poll\0", rk_http_poll);
    inject(b"__rk_dialog_start\0", crate::functions::dialogs::rk_dialog_start);
    inject(b"__rk_dialog_poll\0", crate::functions::dialogs::rk_dialog_poll);
        inject(b"__rk_setframecap\0", crate::functions::drawing::gles_overlay::rk_setframecap);
    inject(b"__rk_http_yielding\0", rk_http_yielding);
    inject(b"loadstring\0", rk_loadstring);
    inject(b"setclipboard\0", rk_setclipboard);
    inject(b"toclipboard\0", rk_setclipboard);
    inject(b"setrbxclipboard\0", rk_setclipboard);
    inject(b"getconstants\0", rk_debug_getconstants);
    inject(b"getconstant\0", rk_debug_getconstant);
    inject(b"setconstant\0", rk_debug_setconstant);
    inject(b"getupvalues\0", rk_debug_getupvalues);
    inject(b"getupvalue\0", rk_debug_getupvalue);
    inject(b"setupvalue\0", rk_debug_setupvalue);
    inject(b"getprotos\0", rk_debug_getprotos);
    inject(b"getproto\0", rk_debug_getproto);
    inject(b"getstack\0", rk_debug_getstack);
    inject(b"setstack\0", rk_debug_setstack);
    inject(b"getinfo\0", rk_debug_getinfo);
    inject(b"rconsoleprint\0", rk_rconsoleprint);
    inject(b"rconsoleinfo\0", rk_rconsoleinfo);
    inject(b"rconsolewarn\0", rk_rconsolewarn);
    inject(b"rconsoleerr\0", rk_rconsoleerr);
    inject(b"rconsoleclear\0", rk_rconsoleclear);
    inject(b"rconsolename\0", rk_rconsolename);
    inject(b"rconsoleinput\0", rk_rconsoleinput);
    #[cfg(target_os = "linux")]
    {
        inject(b"__rk_messagebox\0", rk_messagebox);
        inject(b"rconsoleshow\0", rk_rconsoleshow);
        inject(b"rconsolehide\0", rk_rconsolehide);
        inject(b"rconsolehidden\0", rk_rconsolehidden);
    }
    inject(b"newcclosure\0", rk_newcclosure);
    #[cfg(target_os = "linux")]
    {
        inject(b"mouse1click\0", input::rk_mouse1click);
        inject(b"mouse1press\0", input::rk_mouse1press);
        inject(b"mouse1release\0", input::rk_mouse1release);
        inject(b"mouse2click\0", input::rk_mouse2click);
        inject(b"mouse2press\0", input::rk_mouse2press);
        inject(b"mouse2release\0", input::rk_mouse2release);
        inject(b"mousemoverel\0", input::rk_mousemoverel);
        inject(b"mousemoveabs\0", input::rk_mousemoveabs);
        inject(b"keypress\0", input::rk_keypress);
        inject(b"keyrelease\0", input::rk_keyrelease);
        inject(b"keyclick\0", input::rk_keyclick);
        inject(b"keytap\0", input::rk_keytap);
        inject(b"mousescroll\0", input::rk_mousescroll);
        inject(b"isrbxactive\0", input::rk_isrbxactive);
        inject(b"iswindowactive\0", input::rk_isrbxactive);
        inject(b"isgameactive\0", input::rk_isrbxactive);
    }
    inject(b"clonefunction\0", rk_clonefunction);
    inject(b"hookfunction\0", rk_hookfunction);
    inject(b"replaceclosure\0", rk_hookfunction);
    inject(b"hookfunc\0", rk_hookfunction);
    inject(b"restorefunction\0", rk_restorefunction);
    inject(b"restorefunc\0", rk_restorefunction);
    inject(b"isfunctionhooked\0", rk_isfunctionhooked);
    inject(b"ishooked\0", rk_isfunctionhooked);
    inject(b"readfile\0", rk_readfile);
    inject(b"writefile\0", rk_writefile);
    inject(b"appendfile\0", rk_appendfile);
    inject(b"isfile\0", rk_isfile);
    inject(b"isfolder\0", rk_isfolder);
    inject(b"makefolder\0", rk_makefolder);
    inject(b"delfolder\0", rk_delfolder);
    inject(b"delfile\0", rk_delfile);
    inject(b"loadfile\0", rk_loadfile);
    inject(b"listfiles\0", rk_listfiles);
    inject(b"getcustomasset\0", rk_getcustomasset);
    inject(b"getgc\0", rk_getgc);
    inject(b"filtergc\0", rk_filtergc);
    inject(b"__rk_heap_instances\0", rk_heap_instances);
    inject(b"__rk_running_scripts\0", rk_running_scripts);
    inject(b"__rk_thread_scripts\0", rk_thread_scripts);
    inject(b"__rk_signal_handlers\0", rk_signal_handlers);
    inject(b"__rk_connections\0", rk_connections);
    inject(b"__rk_connection_op\0", rk_connection_op);
    inject(b"__rk_scriptable\0", rk_scriptable);
    inject(b"__rk_replicatesignal\0", rk_replicatesignal);
    inject(b"__rk_fire_foreign\0", crate::functions::signals::foreign::rk_fire_foreign);
    inject(b"__rk_signal_parameters\0", crate::functions::signals::describe::rk_signal_parameters);
    inject(b"cansignalreplicate\0", crate::functions::signals::describe::rk_signal_replicates);
    inject(b"__rk_raw_property\0", rk_raw_property);
    inject(b"__rk_render_bindings\0", rk_render_bindings);
    inject(b"getcallbackvalue\0", rk_getcallbackvalue);
    inject(b"getcallbackmember\0", rk_getcallbackvalue);
    inject(b"__rk_properties\0", rk_properties);
    inject(b"__rk_hold_duration\0", rk_hold_duration);
    inject(b"__rk_loaded_modules\0", rk_loaded_modules);
    inject(b"getclipboard\0", rk_getclipboard);
    inject(b"executecode\0", rk_executecode);
    inject(b"getgenv\0", rk_getgenv);
    inject(b"getrenv\0", rk_getrenv);
    inject(b"getfenv\0", rk_getfenv);
    inject(b"cloneref\0", rk_cloneref);
    inject(b"clonereference\0", rk_cloneref);
    inject(b"getrawmetatable\0", rk_getrawmetatable);
    inject(b"setrawmetatable\0", rk_setrawmetatable);
    inject(b"setreadonly\0", rk_setreadonly);
    inject(b"isreadonly\0", rk_isreadonly);
    inject(b"makereadonly\0", rk_makereadonly);
    inject(b"hookmetamethod\0", rk_hookmetamethod);
    inject(b"getnamecallmethod\0", rk_getnamecallmethod);
    inject(b"setnamecallmethod\0", rk_setnamecallmethod);
    inject(b"request\0", rk_request);
    inject(b"http_request\0", rk_request);
    crate::functions::websocket::ws_lua::install(l);
    crate::functions::drawing::drawing_lua::install(l);
    inject(b"base64encode\0", rk_crypt_b64encode);
    inject(b"base64decode\0", rk_crypt_b64decode);
    inject(b"base64_encode\0", rk_crypt_b64encode);
    inject(b"base64_decode\0", rk_crypt_b64decode);
    inject(b"lz4compress\0", rk_crypt_lz4compress);
    inject(b"lz4decompress\0", rk_crypt_lz4decompress);
    inject(b"identifyexecutor\0", rk_identifyexecutor);
    inject(b"getexecutorname\0", rk_identifyexecutor);
    crate::core::luau::stack::lua_push_string(l, crate::functions::misc::info::IDENTITY_VERSION.as_bytes());
    setfield(l, LUA_GLOBALSINDEX, c"executorVers".as_ptr());
    inject(b"gethwid\0", rk_gethwid);
    inject(b"getreg\0", rk_getreg);
    inject(b"checkcaller\0", rk_checkcaller);
    inject(b"getthreadidentity\0", rk_getthreadidentity);
    inject(b"getidentity\0", rk_getthreadidentity);
    inject(b"getthreadcontext\0", rk_getthreadidentity);
    inject(b"setthreadidentity\0", rk_setthreadidentity);
    inject(b"setidentity\0", rk_setthreadidentity);
    inject(b"setthreadcontext\0", rk_setthreadidentity);
    inject(b"__rk_rawidentity\0", rk_rawidentity);
    inject(b"__rk_idbump\0", rk_idbump);
    inject(b"__rk_idrestore\0", rk_idrestore);
    inject(b"getcallingscript\0", rk_getcallingscript);
    inject(b"iscclosure\0", rk_iscclosure);
    inject(b"islclosure\0", rk_islclosure);
    inject(b"isexecutorclosure\0", rk_isexecutorclosure);
    inject(b"checkclosure\0", rk_isexecutorclosure);
    inject(b"isourclosure\0", rk_isexecutorclosure);
    inject(b"compareinstances\0", rk_compareinstances);
    inject(b"getscriptfromthread\0", rk_getscriptfromthread);
    inject(b"getscriptthread\0", rk_getscriptthread);
    inject(b"get_script_thread\0", rk_getscriptthread);
    inject(b"getfunctionhash\0", rk_getfunctionhash);
    inject(b"__rk_raknet_listen\0", crate::functions::raknet::rk_listen);
    inject(b"__rk_raknet_poll\0", crate::functions::raknet::rk_poll);
    inject(b"__rk_raknet_send\0", crate::functions::raknet::rk_send);
    inject(b"__rk_protect\0", crate::functions::closures::hook::rk_protect);
    inject(b"__rk_unhooked\0", crate::functions::closures::hook::rk_unhooked);
    inject(b"__rk_standin\0", crate::functions::widgets::rk_standin);
    inject(b"setstackhidden\0", crate::functions::debug::hidden::rk_setstackhidden);
    inject(b"sethiddenstack\0", crate::functions::debug::hidden::rk_setstackhidden);
    inject(b"getfflag\0", crate::functions::fflags::rk_getfflag);
    inject(b"get_fflag\0", crate::functions::fflags::rk_getfflag);
    inject(b"getfastflag\0", crate::functions::fflags::rk_getfflag);
    inject(b"setfflag\0", crate::functions::fflags::rk_setfflag);
    inject(b"set_fflag\0", crate::functions::fflags::rk_setfflag);
    inject(b"setfastflag\0", crate::functions::fflags::rk_setfflag);
    inject(b"getfunctionbytecode\0", crate::functions::scripts::hash::rk_getfunctionbytecode);
    inject(b"get_function_bytecode\0", crate::functions::scripts::hash::rk_getfunctionbytecode);
    inject(b"__rk_threadof\0", crate::functions::scripts::running::rk_threadof);
    inject(b"__rk_runonactor\0", crate::functions::scripts::actorvms::rk_runonactor);
    inject(b"__rk_getactorthreads\0", crate::functions::scripts::actorvms::rk_getactorthreads);
    inject(b"__rk_getactorfromthread\0", crate::functions::scripts::actorvms::rk_getactorfromthread);
    inject(b"__rk_runonthread\0", crate::functions::scripts::actorvms::rk_runonthread);
    inject(b"__rk_isparallel\0", crate::functions::scripts::actorvms::rk_isparallel);
    inject(b"hookproto\0", crate::functions::closures::protohook::rk_hookproto);
    inject(b"hook_proto\0", crate::functions::closures::protohook::rk_hookproto);
    inject(b"isprotohooked\0", crate::functions::closures::protohook::rk_isprotohooked);
    inject(b"is_proto_hooked\0", crate::functions::closures::protohook::rk_isprotohooked);
    inject(b"restoreproto\0", crate::functions::closures::protohook::rk_restoreproto);
    inject(b"restore_proto\0", crate::functions::closures::protohook::rk_restoreproto);
    inject(b"__rk_setinfo\0", crate::functions::debug::info::rk_debug_setinfo);
    inject(b"__rk_box_open\0", crate::functions::widgets::rk_box_open);
    inject(b"__rk_box_poll\0", crate::functions::widgets::rk_box_poll);
    inject(b"__rk_box_close\0", crate::functions::widgets::rk_box_close);
    inject(b"__rk_regex_match\0", crate::functions::widgets::rk_regex_match);
    inject(b"__rk_regex_replace\0", crate::functions::widgets::rk_regex_replace);
    inject(b"__rk_regex_escape\0", crate::functions::widgets::rk_regex_escape);
    inject(b"__rk_watch_open\0", crate::functions::widgets::rk_watch_open);
    inject(b"__rk_watch_read\0", crate::functions::widgets::rk_watch_read);
    inject(b"__rk_watch_close\0", crate::functions::widgets::rk_watch_close);
    inject(b"__rk_threadenv\0", crate::functions::scripts::running::rk_threadenv);
    inject(b"movefile\0", rk_movefile);
    inject(b"renamefile\0", rk_renamefile);
    inject(b"isnewcclosure\0", crate::functions::closures::checks::rk_isnewcclosure);
    inject(b"is_new_cclosure\0", crate::functions::closures::checks::rk_isnewcclosure);
    inject(b"isexecutorthread\0", crate::functions::scripts::running::rk_isexecutorthread);
    inject(b"getallthreads\0", crate::functions::scripts::running::rk_getallthreads);
    inject(b"get_all_threads\0", crate::functions::scripts::running::rk_getallthreads);
    inject(b"rconsolecreate\0", rk_rconsoleshow);
    inject(b"consolecreate\0", rk_rconsoleshow);
    inject(b"console_create\0", rk_rconsoleshow);
    inject(b"rconsole_create\0", rk_rconsoleshow);
    inject(b"rconsoledestroy\0", rk_rconsolehide);
    inject(b"consoledestroy\0", rk_rconsolehide);
    inject(b"console_destroy\0", rk_rconsolehide);
    inject(b"rconsole_destroy\0", rk_rconsolehide);
    inject(b"rconsolesettitle\0", rk_rconsolename);
    inject(b"consolesettitle\0", rk_rconsolename);
    inject(b"__rk_scriptenv\0", rk_scriptenv);
    inject(b"__rk_scriptclosure\0", rk_scriptclosure);
    inject(b"__rk_scriptbytecode\0", rk_scriptbytecode);
    inject(b"__rk_decompile_start\0", rk_decompile_start);
    inject(b"__rk_decompile_poll\0", rk_decompile_poll);
    inject(b"__rk_scripthash\0", rk_scripthash);
    inject(b"__rk_iddump\0", rk_iddump);
    inject(b"__rk_capsnap\0", rk_capsnap);
    inject(b"__rk_elevate\0", rk_elevate);
    if strict() {
        inject(b"__rk_name\0", rk_name);
        inject(b"__rk_finish\0", rk_finish);
    }
    inject(b"__rk_markself\0", rk_markself);
    inject(b"__rk_udump\0", rk_udump);
    inject(b"__rk_capdump\0", rk_capdump);
    inject(b"__rk_sigdump\0", rk_sigdump);
    inject(b"__rk_notgame\0", rk_notgame);
    inject(b"__rk_protodump\0", rk_protodump);
    {
        let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(tag) = vm::get_field(l, LUA_GLOBALSINDEX, c"_G") {
            *top_slot(l) -= 16;
            if tag == 0 && ct != 0 {
                let create: CreateTableFn = std::mem::transmute(ct);
                create(l, 0, 0);
                setfield(l, LUA_GLOBALSINDEX, b"_G\0".as_ptr().cast());
            }
        }
    }
    {
        static RL: RateLimit = RateLimit::new();
        RL.log(|| "exec: injected executor globals + filesystem + env/metatable/network + base64".to_string());
    }

    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ct != 0 {
        let create: CreateTableFn = std::mem::transmute(ct);
        create(l, 0, 4);
        set_function(l, -2, "base64.", b"encode\0", rk_crypt_b64encode);
        set_function(l, -2, "base64.", b"decode\0", rk_crypt_b64decode);
        set_function(l, -2, "base64.", b"base64_encode\0", rk_crypt_b64encode);
        set_function(l, -2, "base64.", b"base64_decode\0", rk_crypt_b64decode);
        setfield(l, LUA_GLOBALSINDEX, b"base64\0".as_ptr().cast());
        create(l, 0, 15);
        let field = |name: &'static [u8], f: vm::CFunction| set_function(l, -2, "crypt.", name, f);
        field(b"base64encode\0", rk_crypt_b64encode);
        field(b"base64decode\0", rk_crypt_b64decode);
        field(b"base64_encode\0", rk_crypt_b64encode);
        field(b"base64_decode\0", rk_crypt_b64decode);
        field(b"hash\0", rk_crypt_hash);
        field(b"hmac\0", rk_crypt_hmac);
        field(b"generatebytes\0", rk_crypt_generatebytes);
        field(b"generatekey\0", rk_crypt_generatekey);
        field(b"random\0", rk_crypt_random);
        field(b"lz4compress\0", rk_crypt_lz4compress);
        field(b"lz4decompress\0", rk_crypt_lz4decompress);
        field(b"encrypt\0", rk_crypt_encrypt);
        field(b"decrypt\0", rk_crypt_decrypt);
        if vm::get_field(l, LUA_GLOBALSINDEX, c"base64").is_some() {
            setfield(l, -2, b"base64\0".as_ptr().cast());
        }
        setfield(l, LUA_GLOBALSINDEX, b"crypt\0".as_ptr().cast());
        create(l, 0, 3);
        let cache_fns: [(&'static [u8], extern "C" fn(usize) -> i32); 3] = [
            (b"invalidate\0", rk_cache_invalidate),
            (b"iscached\0", rk_cache_iscached),
            (b"replace\0", rk_cache_replace),
        ];
        for (name, f) in cache_fns {
            set_function(l, -2, "cache.", name, f);
        }
        setfield(l, LUA_GLOBALSINDEX, b"cache\0".as_ptr().cast());
        static RL: RateLimit = RateLimit::new();
        RL.log(|| "exec: injected crypt library + base64 table".to_string());
    } else {
        log!("exec: lua_createtable unresolved, crypt library skipped");
    }

    {
        let pushed = vm::get_field(l, LUA_GLOBALSINDEX, c"debug");
        let mut dbg = if pushed.is_some() { table_ptr(l, -1) } else { 0 };
        let globals = (*(l as *const LuaState)).gt as usize;
        if dbg != 0 && ct != 0 && globals != game_globals(l) && raw_field(globals, b"debug").is_none() {
            let entries = table_entries(dbg);
            let create: CreateTableFn = std::mem::transmute(ct);
            create(l, 0, 32);
            for (k, v) in entries {
                if k.tt != TT_STRING {
                    continue;
                }
                if let Ok(name) = std::ffi::CString::new(tstring_bytes(k.value)) {
                    lua_push_raw(l, v);
                    setfield(l, -2, name.as_ptr());
                }
            }
            dbg = table_ptr(l, -1);
            lua_push_raw(l, read_value(*top_slot(l) - 16));
            setfield(l, LUA_GLOBALSINDEX, c"debug".as_ptr());
            write_value(*top_slot(l) - 32, read_value(*top_slot(l) - 16));
            *top_slot(l) -= 16;
        }
        if dbg != 0 {
            let ro = *((dbg + T_FLAGS) as *const u8);
            *((dbg + T_FLAGS) as *mut u8) = 0;
            let dfield = |name: &'static [u8], f: vm::CFunction| set_function(l, -2, "debug.", name, f);
            dfield(b"getupvalue\0", rk_debug_getupvalue);
            dfield(b"getupvalues\0", rk_debug_getupvalues);
            dfield(b"setupvalue\0", rk_debug_setupvalue);
            dfield(b"getinfo\0", rk_debug_getinfo);
            dfield(b"getconstants\0", rk_debug_getconstants);
            dfield(b"getconstant\0", rk_debug_getconstant);
            dfield(b"setconstant\0", rk_debug_setconstant);
            dfield(b"getproto\0", rk_debug_getproto);
            dfield(b"getprotos\0", rk_debug_getprotos);
            dfield(b"getstack\0", rk_debug_getstack);
            dfield(b"setstack\0", rk_debug_setstack);
            if globals != game_globals(l) {
                wrap_debug_info(l);
            }
            *((dbg + T_FLAGS) as *mut u8) = ro;
            *top_slot(l) -= 16;
            log!("exec: augmented debug table");
        } else {
            if pushed.is_some() {
                *top_slot(l) -= 16;
            }
            log!("exec: debug table not found, debug.* not injected");
        }
    }
}
