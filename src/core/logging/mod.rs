// SPDX-License-Identifier: AGPL-3.0-or-later
pub mod logpath;
pub mod trace;

pub const PUBLIC: bool = cfg!(feature = "public");

pub fn clean(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = ["/home/", "0x"].iter().filter_map(|p| rest.find(p)).min() {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (start, end, with): (_, fn(char) -> bool, _) = if rest.starts_with("0x") {
            (2, |c| !c.is_ascii_hexdigit(), "<hidden>")
        } else {
            (6, |c| c == '/' || c.is_whitespace() || c == '"' || c == '\'', "~")
        };
        let len = rest[start..].find(end).map_or(rest.len(), |n| start + n);
        let part_of_a_word = start == 2 && out.ends_with(|c: char| c.is_ascii_alphanumeric());
        out.push_str(if len > start && !part_of_a_word { with } else { &rest[..len] });
        rest = &rest[len..];
    }
    out + rest
}

pub fn shown(line: &str) -> String {
    if PUBLIC { clean(line) } else { line.to_owned() }
}

#[cfg(target_os = "linux")]
pub(crate) mod session;
#[cfg(target_os = "linux")]
pub(crate) use session::{dev_var, log_script, tell, write_log, RateLimit};

macro_rules! dev_log {
    ($msg:expr) => {
        if !$crate::core::logging::PUBLIC {
            $crate::core::logging::write_log($msg)
        }
    };
}
pub(crate) use dev_log as log;

#[cfg(test)]
mod clean_tests {
    use super::clean;

    #[test]
    fn hides_addresses_and_home_folders() {
        assert_eq!(clean("hooked at 0x7fc7af10631e (rva 0x354631E), 3 left"), "hooked at <hidden> (rva <hidden>), 3 left");
        assert_eq!(clean("open \"/home/some.one/x/é.lua\": no"), "open \"~/x/é.lua\": no");
        assert_eq!(clean("dir=/home/me"), "dir=~");
        assert_eq!(clean("0x /home/ 1280x720 é"), "0x /home/ 1280x720 é");
    }
}
