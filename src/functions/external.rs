// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::stack::{lua_arg_string, lua_arg_u32, lua_push_number};
use crate::core::luau::thunk::lua_raise;

pub(crate) fn message_box(message: String, title: String, flags: u32) -> u32 {
    let buttons = match flags & 0x0f {
        1 => rfd::MessageButtons::OkCancel,
        3 => rfd::MessageButtons::YesNoCancel,
        4 => rfd::MessageButtons::YesNo,
        _ => rfd::MessageButtons::Ok,
    };
    let result = rfd::MessageDialog::new()
        .set_title(title)
        .set_description(message)
        .set_buttons(buttons)
        .show();
    match result {
        rfd::MessageDialogResult::Ok => 1,
        rfd::MessageDialogResult::Cancel => 2,
        rfd::MessageDialogResult::Yes => 6,
        rfd::MessageDialogResult::No => 7,
        rfd::MessageDialogResult::Custom(_) => 1,
    }
}

pub(crate) extern "C" fn rk_messagebox(l: usize) -> i32 {
    unsafe {
        let Some(message) = lua_arg_string(l, 0) else {
            return lua_raise(l, "messagebox: message string expected");
        };
        let title = lua_arg_string(l, 1).unwrap_or_else(|| "Rakione".to_owned());
        let flags = lua_arg_u32(l, 2).unwrap_or(0);
        lua_push_number(l, f64::from(message_box(message, title, flags)));
        1
    }
}
