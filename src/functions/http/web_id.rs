// SPDX-License-Identifier: AGPL-3.0-or-later
pub const HTTPGET_USER_AGENT: &str = "Roblox/WinInet";

pub fn is_luarmor(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "luarmor.net" || host.ends_with(".luarmor.net")
}

pub const LUARMOR_WORKAROUND: (&str, &str) = ("Seliware-Fingerprint", "Seliware/1.0");

static JOB_ID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_job_id(id: &str) {
    if (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        *JOB_ID.lock().unwrap_or_else(|e| e.into_inner()) = id.to_owned();
    }
}

pub fn session_headers(spoofed: Option<&str>) -> Vec<(&'static str, String)> {
    let job = JOB_ID.lock().unwrap_or_else(|e| e.into_inner());
    let id = spoofed.unwrap_or(job.as_str());
    if id.is_empty() {
        return Vec::new();
    }
    vec![("Roblox-Game-Id", id.to_owned()), ("Roblox-Session-Id", format!("{{\"GameId\":\"{id}\"}}"))]
}

pub fn hide_queries(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("://") {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("://") {
        let address = &rest[start..];
        let end = address.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`')).unwrap_or(address.len());
        let shown = address[..end].find('?');
        out.push_str(&rest[..start + shown.unwrap_or(end)]);
        if shown.is_some() {
            out.push_str("?<hidden>");
        }
        rest = &address[end..];
    }
    out.push_str(rest);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::{hide_queries, is_luarmor, session_headers, set_job_id};

    #[test]
    fn queries_are_hidden() {
        for (text, shown) in [
            ("no address? right", "no address? right"),
            ("request: GET https://a.net/b", "request: GET https://a.net/b"),
            ("request: GET https://a.net/k?key=S3CRET&x=1", "request: GET https://a.net/k?<hidden>"),
            ("https://a.net/k?key=S3CRET: status code 404", "https://a.net/k?<hidden> status code 404"),
            ("\"http://a/?S3CRET\" and wss://b/?S3CRET?S3CRET (cached)", "\"http://a/?<hidden>\" and wss://b/?<hidden> (cached)"),
            ("https://é.net/?S3CRETé ok?", "https://é.net/?<hidden> ok?"),
        ] {
            assert_eq!(hide_queries(text), shown);
        }
    }

    #[test]
    fn job_id_headers() {
        assert!(session_headers(None).is_empty());
        set_job_id("0a1B-22");
        for bad in ["", "a\r\nX: y", "a\"b", &"a".repeat(65)] {
            set_job_id(bad);
        }
        let expected = [("Roblox-Game-Id", "0a1B-22"), ("Roblox-Session-Id", r#"{"GameId":"0a1B-22"}"#)];
        assert_eq!(session_headers(None), expected.map(|(name, value)| (name, value.to_owned())));
        let uuid = "123e4567-e89b-42d3-a456-426614174000";
        let spoofed = [("Roblox-Game-Id", uuid), ("Roblox-Session-Id", r#"{"GameId":"123e4567-e89b-42d3-a456-426614174000"}"#)];
        assert_eq!(session_headers(Some(uuid)), spoofed.map(|(name, value)| (name, value.to_owned())));
    }

    #[test]
    fn only_luarmor_is_luarmor() {
        for host in ["luarmor.net", "api.luarmor.net", "SDKAPI-public.Luarmor.net."] {
            assert!(is_luarmor(host), "{host}");
        }
        for host in ["", "notluarmor.net", "luarmor.net.evil.com", "luarmor.com"] {
            assert!(!is_luarmor(host), "{host}");
        }
    }
}
