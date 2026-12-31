// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{DESCRIPTOR_NAME, MEMBER_CHECK_PROLOGUE_BYTES, MEMBER_GET_CHECK_CALL, MEMBER_GET_CHECK_CALL_2, MEMBER_OWNER_CLASS};
use crate::core::roblox::state::LuaState;
use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::hooks::memory::{alloc_trampoline, patch_via_shared_alias, write_jmp_rax};
use crate::core::hooks::rearm::TRAMPOLINE_REARM;
use crate::core::logging::log;
use crate::core::luau::addrs::LUA_ERROR_ADDR;
use crate::core::luau::offsets::TT_FUNCTION;
use crate::core::luau::peek::{sig_rd, std_string};
use crate::core::luau::stack::lua_push_string;
use crate::functions::closures::checks::is_executor_closure;
use crate::functions::identity::caps::is_exec_thread;

const BLOCKED_MEMBERS: &[(&str, &[&str])] = &[
    ("AccountService", &["*"]),
    ("AppUpdateService", &["Perform*"]),
    ("AvatarEditorService", &["NoPrompt*", "Perform*", "Prompt*", "Signal*", "SetAllowInventoryReadAccess"]),
    ("BrowserService", &["*"]),
    ("CaptureService", &["*"]),
    ("ContentProvider", &["SetBaseUrl"]),
    ("CreatorStoreService", &["PerformCreatorStorePurchase"]),
    ("DataModel", &["Load", "OpenScreenshotsFolder", "OpenVideosFolder"]),
    ("FileManagerService", &["*"]),
    ("FilePickerService", &["*"]),
    ("FriendsCallingService", &["StartCall"]),
    ("GuiService", &["OpenBrowserWindow", "OpenNativeOverlay", "TakeScreenshot", "ToggleRecording"]),
    ("CoreGui", &["TakeScreenshot", "ToggleRecording"]),
    ("HttpRbxApiService", &["*"]),
    ("HttpService", &["RequestInternal"]),
    ("InsertService", &["GetLocalFileContents", "LoadLocalAsset"]),
    ("LinkingService", &["*"]),
    ("LogService", &["ExecuteScript"]),
    ("MarketplaceService", &[
        "GetRobuxBalance", "GetUserSubscriptionDetailsInternal*", "GetUserSubscriptionPaymentHistory*", "Perform*",
        "PrepareCollectibles*", "RedeemGamePassFreeTrial",
    ]),
    ("MessageBusService", &["*"]),
    ("OpenCloudService", &["*"]),
    ("PermissionsService", &["SetPermissions"]),
    ("PlatformCloudStorageService", &["*"]),
    ("Player", &["AddToBlockList", "UpdatePlayerBlocked"]),
    ("Players", &["ReportAbuse*", "ReportAvatarAbuse*", "ReportChatAbuse*"]),
    ("ScriptContext", &["AddCoreScriptLocal"]),
    ("ScriptProfilerService", &["SaveScriptProfilingData"]),
    ("SocialService", &["InvokeIrisInvite"]),
    ("TextChatService", &["SendUniverseChat*"]),
    ("VirtualFileSystem", &["*"]),
    ("WebViewService", &["*"]),
];

const BLOCKED_PROMPTS: (&str, &[&str]) = ("MarketplaceService", &["Prompt*"]);

const MEMBER_ALLOWED: usize = 0;

const MEMBER_BLOCKED: usize = 1;

const MEMBER_PROMPT: usize = 2;

const MEMBER_HIDDEN: usize = 3;

fn member_rule(class: &[u8], member: &[u8]) -> usize {
    let listed = |&(c, members): &(&str, &[&str])| {
        c.as_bytes() == class
            && members.iter().any(|m| match m.strip_suffix('*') {
                Some(start) => member.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start.as_bytes())),
                None => member.eq_ignore_ascii_case(m.as_bytes()),
            })
    };
    if BLOCKED_MEMBERS.iter().any(listed) {
        if class == b"DataModel" { MEMBER_HIDDEN } else { MEMBER_BLOCKED }
    } else if listed(&BLOCKED_PROMPTS) {
        MEMBER_PROMPT
    } else {
        MEMBER_ALLOWED
    }
}

unsafe fn caller_is_executor(l: usize) -> bool {
    if is_exec_thread(l) {
        return true;
    }
    use crate::core::roblox::state::CallInfo;
    let st = l as *const LuaState;
    let (mut ci, base_ci) = ((*st).ci as *const CallInfo, (*st).base_ci as *const CallInfo);
    if base_ci.is_null() {
        return false;
    }
    while ci > base_ci {
        let func = (*ci).func as usize;
        if func != 0 && *((func + 12) as *const u32) == TT_FUNCTION {
            let c = *(func as *const usize);
            if c != 0 && is_executor_closure(c) {
                return true;
            }
        }
        ci = ci.sub(1);
    }
    false
}

static MEMBER_BLOCKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

static MEMBER_RULES: [std::sync::atomic::AtomicUsize; 8192] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 8192];

static MEMBER_GETS: [std::sync::atomic::AtomicUsize; 2] = [const { std::sync::atomic::AtomicUsize::new(0) }; 2];

fn member_names(descriptor: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let class = std_string(sig_rd(sig_rd(descriptor + MEMBER_OWNER_CLASS)? + DESCRIPTOR_NAME)?)?;
    Some((class, std_string(sig_rd(descriptor + DESCRIPTOR_NAME)?)?))
}

unsafe fn member_check_addr(member_get: usize) -> Option<usize> {
    let target = |offset: usize| {
        let call = member_get + offset;
        (*(call as *const u8) == 0xE8)
            .then(|| (call + 5).wrapping_add_signed(((call + 1) as *const i32).read_unaligned() as isize))
    };
    target(MEMBER_GET_CHECK_CALL).filter(|&t| target(MEMBER_GET_CHECK_CALL_2) == Some(t))
}

extern "C" fn member_check_blocks(l: usize, _inst: usize, descriptor: usize, caller: usize) -> usize {
    use std::sync::atomic::Ordering::Relaxed;
    let slot = &MEMBER_RULES[(descriptor >> 4) % MEMBER_RULES.len()];
    let seen = slot.load(Relaxed);
    let rule = if seen & !7 == descriptor {
        seen & 7
    } else {
        let Some((class, member)) = member_names(descriptor) else { return 0 };
        let rule = member_rule(&class, &member);
        slot.store(descriptor | rule, Relaxed);
        rule
    };
    let fetched = || MEMBER_GETS.iter().map(|g| g.load(Relaxed)).any(|g| g != 0 && (g..g + 0x200).contains(&caller));
    let refused = match rule {
        MEMBER_BLOCKED => !fetched() && unsafe { caller_is_executor(l) },
        MEMBER_HIDDEN => unsafe { caller_is_executor(l) },
        MEMBER_PROMPT => !fetched() && unsafe { is_exec_thread(l) },
        _ => false,
    };
    if !refused {
        return 0;
    }
    let Some((class, member)) = member_names(descriptor) else { return 0 };
    let msg = format!(
        "{}:{} is blocked for executor scripts",
        String::from_utf8_lossy(&class),
        String::from_utf8_lossy(&member)
    );
    if MEMBER_BLOCKS.fetch_add(1, Relaxed) < 20 {
        log!(&format!("member block: {msg}"));
    }
    unsafe { lua_push_string(l, msg.as_bytes()) };
    1
}

pub(crate) unsafe fn install_member_call_block(img: &Image) {
    use std::sync::atomic::Ordering::Relaxed;
    const PATCH_LEN: usize = MEMBER_CHECK_PROLOGUE_BYTES.len();
    const ORIG_PROLOGUE: [u8; PATCH_LEN] = MEMBER_CHECK_PROLOGUE_BYTES;
    let Ok(member_get) = resolve_one(img, &crate::core::roblox::sigs::MEMBER_GET) else {
        log!("member block: OFF, member_get did not resolve");
        return;
    };
    let Some(addr) = member_check_addr(member_get) else {
        log!("member block: OFF, no permission check in member_get");
        return;
    };
    let lua_error = LUA_ERROR_ADDR.load(Relaxed);
    if lua_error == 0 || std::slice::from_raw_parts(addr as *const u8, PATCH_LEN) != ORIG_PROLOGUE {
        log!("member block: OFF, lua_error unresolved or prologue differs");
        return;
    }
    MEMBER_GETS[0].store(member_get, Relaxed);
    match resolve_one(img, &crate::core::roblox::sigs::MEMBER_GET_DIRECT) {
        Ok(a) => MEMBER_GETS[1].store(a, Relaxed),
        Err(_) => log!("member block: member_get_direct did not resolve, so some blocked methods can't be fetched either"),
    }
    let Some(tramp) = alloc_trampoline() else {
        log!("member block: OFF, mmap failed");
        return;
    };
    let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
    let mut off = 0usize;
    let mut put = |bytes: &[u8]| {
        buf[off..off + bytes.len()].copy_from_slice(bytes);
        off += bytes.len();
    };
    put(&[0x57, 0x56, 0x52, 0x51, 0x50]);
    put(&[0x48, 0x8B, 0x4C, 0x24, 0x28]);
    put(&[0x48, 0xB8]);
    put(&(member_check_blocks as usize as u64).to_le_bytes());
    put(&[0xFF, 0xD0]);
    put(&[0x48, 0x85, 0xC0]);
    put(&[0x75, 5 + 12 + PATCH_LEN as u8]);
    put(&[0x58, 0x59, 0x5A, 0x5E, 0x5F]);
    put(&ORIG_PROLOGUE);
    let mut jmp = [0u8; 12];
    write_jmp_rax(addr + PATCH_LEN, &mut jmp);
    put(&jmp);
    put(&[0x58, 0x59, 0x5A, 0x5E, 0x5F]);
    write_jmp_rax(lua_error, &mut jmp);
    put(&jmp);
    TRAMPOLINE_REARM.lock().unwrap().push(tramp);
    let mut patch = [0u8; PATCH_LEN];
    write_jmp_rax(tramp, &mut patch);
    match patch_via_shared_alias(addr, &patch) {
        Ok(()) => log!(&format!("member block: ON, hooked {addr:#x} -> {tramp:#x}")),
        Err(e) => log!(&format!("member block: OFF, patch failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{MEMBER_BLOCKED, MEMBER_HIDDEN, member_rule};

    #[test]
    fn hides_data_model_methods() {
        assert_eq!(member_rule(b"DataModel", b"load"), MEMBER_HIDDEN);
    }

    #[test]
    fn blocks_reported_sensitive_standard_service_methods() {
        for (class, member) in [
            ("CoreGui", "TakeScreenshot"),
            ("CoreGui", "ToggleRecording"),
            ("GuiService", "TakeScreenshot"),
            ("GuiService", "ToggleRecording"),
            ("AvatarEditorService", "PromptAllowInventoryReadAccess"),
            ("AvatarEditorService", "SignalCreateOutfitFailed"),
            ("AvatarEditorService", "SignalSetFavoritePermissionDenied"),
            ("AppUpdateService", "PerformManagedUpdate"),
        ] {
            assert_eq!(member_rule(class.as_bytes(), member.as_bytes()), MEMBER_BLOCKED, "{class}.{member}");
        }
    }
}
