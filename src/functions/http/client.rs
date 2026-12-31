// SPDX-License-Identifier: AGPL-3.0-or-later
use std::{time::{Duration, Instant}};
use crate::core::luau::vm;
use crate::core::logging::{log, tell};
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_RAWSETFIELD_ADDR};
use crate::core::luau::offsets::{TT_STRING, TT_TABLE};
use crate::core::luau::stack::{
    base_slot, lua_arg_bool, lua_arg_string, lua_index2addr, lua_push_bool, lua_push_nil,
    lua_push_number, lua_push_string, table_ptr, top_slot,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::{CreateTableFn, SetFieldFn};
use crate::core::luau::values::{RAW_NIL, RawValue, read_value, table_any, tstring_bytes};

pub(crate) const EXECUTOR_VERSION: &str = env!("CARGO_PKG_VERSION");

const TEXT: &str = "text/plain; charset=utf-8";

fn validate_http_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("only http:// and https:// URLs are allowed".into());
    }
    Ok(())
}

fn http_agent(url: &str) -> Result<ureq::Agent, String> {
    validate_http_url(url)?;
    let mut builder = ureq::AgentBuilder::new()
        .user_agent(&format!("Rakione/{EXECUTOR_VERSION}"))
        .resolver(crate::functions::security::roblox_hosts::resolve)
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(30));
    if let Some(proxy) = crate::functions::http::spoof::current_proxy() {
        if crate::functions::security::roblox_hosts::blocked(url_host(url)) {
            return Err(crate::functions::security::roblox_hosts::BLOCKED.into());
        }
        builder = builder.proxy(ureq::Proxy::new(&proxy).map_err(|e| format!("spoofer proxy: {e}"))?);
    }
    Ok(builder.build())
}

fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let auth = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let host = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
    host.strip_prefix('[').and_then(|h| h.split_once(']')).map_or_else(|| host.split(':').next().unwrap_or(""), |(h, _)| h)
}

fn response_body(resp: ureq::Response) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    const MAX: u64 = 256 << 20;
    let mut body = Vec::new();
    resp.into_reader().take(MAX + 1).read_to_end(&mut body)?;
    if body.len() as u64 > MAX {
        return Err(std::io::Error::other("response is larger than 256 MiB"));
    }
    Ok(body)
}

fn http_get(url: &str) -> Result<Vec<u8>, String> {
    let agent = http_agent(url)?;
    let mut req = agent.get(url).set("User-Agent", crate::functions::http::web_id::HTTPGET_USER_AGENT);
    for (name, value) in crate::functions::http::web_id::session_headers(crate::functions::http::spoof::game_id().as_deref()) {
        req = req.set(name, &value);
    }
    for (name, value) in crate::functions::http::spoof::current_ip_headers() {
        req = req.set(name, &value);
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    response_body(resp).map_err(|e| e.to_string())
}

struct CachedGet {
    started: Instant,
    stored: Instant,
    body: Vec<u8>,
}

struct GetCache(std::collections::BTreeMap<String, CachedGet>);

static GET_CACHE: std::sync::Mutex<GetCache> = std::sync::Mutex::new(GetCache(std::collections::BTreeMap::new()));

impl GetCache {
    const LIFETIME: Duration = Duration::from_secs(5);
    const MAX_ENTRY: usize = 8 << 20;
    const MAX_TOTAL: usize = 32 << 20;

    fn drop_expired(&mut self, now: Instant) {
        self.0.retain(|_, c| now.duration_since(c.stored) < Self::LIFETIME);
    }

    fn get(&mut self, url: &str, now: Instant) -> Option<Vec<u8>> {
        self.drop_expired(now);
        self.0.get(url).map(|c| c.body.clone())
    }

    fn put(&mut self, url: &str, body: Option<&[u8]>, started: Instant, now: Instant) {
        self.drop_expired(now);
        if self.0.get(url).is_some_and(|c| c.started > started) {
            return;
        }
        self.0.remove(url);
        let Some(body) = body.filter(|b| url.len() + b.len() <= Self::MAX_ENTRY) else { return };
        while self.size() + url.len() + body.len() > Self::MAX_TOTAL {
            let Some(oldest) = self.0.iter().min_by_key(|(_, c)| c.stored).map(|(url, _)| url.clone()) else { break };
            self.0.remove(&oldest);
        }
        self.0.insert(url.to_owned(), CachedGet { started, stored: now, body: body.to_vec() });
    }

    fn size(&self) -> usize {
        self.0.iter().map(|(url, c)| url.len() + c.body.len()).sum()
    }
}

fn http_post(url: &str, body: &[u8]) -> Result<Vec<u8>, String> {
    let agent = http_agent(url)?;
    let mut req = agent.post(url).set("Content-Type", TEXT);
    if let Some(id) = crate::functions::http::spoof::game_id() {
        for (name, value) in crate::functions::http::web_id::session_headers(Some(&id)) {
            req = req.set(name, &value);
        }
    }
    for (name, value) in crate::functions::http::spoof::current_ip_headers() {
        req = req.set(name, &value);
    }
    let resp = req.send_bytes(body).map_err(|e| e.to_string())?;
    response_body(resp).map_err(|e| e.to_string())
}

pub(super) struct HttpResponse {
    pub(super) status: u16,
    pub(super) message: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

const FINGERPRINT_HEADER: &str = "Rakione-Fingerprint";

fn fingerprint() -> Option<&'static str> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let id = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .map(|id| id.trim().to_owned())
            .find(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        if id.is_none() {
            tell("request: this system has no machine id, so no fingerprint header is sent");
        }
        id.map(|id| fingerprint_of(&id))
    })
    .as_deref()
}

pub(crate) fn current_fingerprint() -> Option<String> {
    let spoofed = crate::functions::http::spoof::spoofed_fingerprint();
    crate::functions::http::spoof::fingerprint(spoofed.as_deref(), fingerprint()).map(str::to_owned)
}

pub(crate) fn hwid() -> String {
    current_fingerprint().unwrap_or_else(real_hwid)
}

pub(crate) fn real_hwid() -> String {
    fingerprint().map_or_else(|| fingerprint_of(&"0".repeat(32)), str::to_owned)
}

fn fingerprint_of(machine_id: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(format!("rakione-fingerprint:{machine_id}")).iter().map(|b| format!("{b:02x}")).collect()
}

fn http_request(url: &str, method: &str, headers: &[(String, String)], body: Option<&[u8]>) -> HttpResponse {
    let failed = |e: String| {
        tell(&format!("request: {url} FAILED: {e}"));
        let body = crate::functions::security::roblox_hosts::told(&e).as_bytes().to_vec();
        HttpResponse { status: 0, message: "Request failed".into(), headers: Vec::new(), body }
    };
    if headers.iter().any(|(name, value)| name.eq_ignore_ascii_case("Host") && crate::functions::security::roblox_hosts::blocked(value)) {
        return failed(crate::functions::security::roblox_hosts::BLOCKED.into());
    }
    let agent = match http_agent(url) {
        Ok(agent) => agent,
        Err(e) => return failed(e),
    };
    let mut req = agent.request(method, url);
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("Content-Length") {
            req = req.set(name, value);
        }
    }
    for (name, value) in crate::functions::http::web_id::session_headers(crate::functions::http::spoof::game_id().as_deref()) {
        req = req.set(name, &value);
    }
    let luarmor = req.request_url().is_ok_and(|url| crate::functions::http::web_id::is_luarmor(url.host()));
    let mut fingerprint_header = FINGERPRINT_HEADER;
    if luarmor && !crate::functions::scripts::decompile::settings_have("luarmor_workaround=false") {
        let (header, user_agent) = crate::functions::http::web_id::LUARMOR_WORKAROUND;
        fingerprint_header = header;
        req = req.set("User-Agent", user_agent);
    }
    if let Some(id) = current_fingerprint() {
        req = req.set(fingerprint_header, &id);
    }
    for (name, value) in crate::functions::http::spoof::current_ip_headers() {
        req = req.set(name, &value);
    }
    let result = match body {
        Some(b) => {
            if !req.has("Content-Type") {
                req = req.set("Content-Type", TEXT);
            }
            req.send_bytes(b)
        }
        None => req.call(),
    };
    let resp = match result {
        Ok(resp) | Err(ureq::Error::Status(_, resp)) => resp,
        Err(e) => return failed(e.to_string()),
    };
    let mut headers = Vec::new();
    for name in resp.headers_names() {
        let value = resp.all(&name).join(", ");
        let name: Vec<String> = name
            .split('-')
            .map(|w| w.split_at_checked(1).map_or_else(|| w.to_owned(), |(first, rest)| first.to_uppercase() + rest))
            .collect();
        headers.push((name.join("-"), value));
    }
    let (status, message) = (resp.status(), resp.status_text().to_owned());
    match response_body(resp) {
        Ok(body) => HttpResponse { status, message, headers, body },
        Err(e) => failed(e.to_string()),
    }
}

const HTTP_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS", "PATCH"];

unsafe fn text_value(v: RawValue) -> Option<Vec<u8>> {
    match v.tt {
        TT_STRING => Some(tstring_bytes(v.value).to_vec()),
        3 => Some(f64::from_bits(v.value as u64).to_string().into_bytes()),
        _ => None,
    }
}

unsafe fn text_pairs(v: RawValue) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if v.tt == TT_TABLE {
        table_any(v.value, |k, v| {
            if let (Some(k), Some(v)) = (text_value(k), text_value(v)) {
                let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
                pairs.push((text(k), text(v)));
            }
            false
        });
    }
    pairs
}

pub(super) enum HttpCall {
    Get { url: String, no_cache: bool },
    Post(String, Vec<u8>),
    Request { url: String, method: String, headers: Vec<(String, String)>, body: Option<Vec<u8>> },
}

pub(super) enum HttpReply {
    Body(Vec<u8>),
    Response(HttpResponse),
}

impl HttpCall {
    pub(super) fn run(self) -> HttpReply {
        let body = |what: &str, result: Result<Vec<u8>, String>| match result {
            Ok(body) => {
                log!(&format!("{what} -> {} bytes", body.len()));
                HttpReply::Body(body)
            }
            Err(e) => {
                tell(&format!("{what} FAILED: {e}"));
                let reply = crate::functions::security::roblox_hosts::REPLY;
                HttpReply::Body(if crate::functions::security::roblox_hosts::told(&e) == reply { reply.into() } else { Vec::new() })
            }
        };
        match self {
            Self::Get { url, no_cache } => {
                let cache = || GET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
                let cached = if no_cache { None } else { cache().get(&url, Instant::now()) };
                if let Some(cached) = cached {
                    return body(&format!("httpget: {url} (cached)"), Ok(cached));
                }
                let started = Instant::now();
                let result = http_get(&url);
                cache().put(&url, result.as_deref().ok(), started, Instant::now());
                body(&format!("httpget: {url}"), result)
            }
            Self::Post(url, data) => body(&format!("httppost: {url} ({} bytes body)", data.len()), http_post(&url, &data)),
            Self::Request { url, method, headers, body } => {
                log!(&format!("request: {method} {url}"));
                HttpReply::Response(http_request(&url, &method, &headers, body.as_deref()))
            }
        }
    }
}

pub(super) unsafe fn httpget_call(l: usize) -> Option<HttpCall> {
    let base = *base_slot(l);
    let top = *top_slot(l);
    let n = if top > base { (top - base) / 16 } else { 0 };
    for i in 0..n.min(4) {
        if let Some(url) = lua_arg_string(l, i) {
            if validate_http_url(&url).is_err() {
                return None;
            }
            return Some(HttpCall::Get { url, no_cache: lua_arg_bool(l, i + 1) });
        }
    }
    None
}

pub(super) unsafe fn httppost_call(l: usize) -> Option<HttpCall> {
    let (url, body) = {
        let base = *base_slot(l);
        let top = *top_slot(l);
        let n = if top > base { (top - base) / 16 } else { 0 };
        let mut strs = (0..n.min(4) as i32).filter_map(|i| {
            let v = read_value(lua_index2addr(l, i + 1));
            (v.tt == TT_STRING).then(|| tstring_bytes(v.value).to_vec())
        });
        let url = strs.next()?;
        let url = String::from_utf8_lossy(&url).into_owned();
        if validate_http_url(&url).is_err() {
            return None;
        }
        (url, strs.next().unwrap_or_default())
    };
    Some(HttpCall::Post(url, body))
}

pub(super) unsafe fn request_call(l: usize) -> Result<HttpCall, i32> {
    if table_ptr(l, 1) == 0 {
        return Err(lua_raise(l, "request: expected an options table"));
    }
    let option = |name: &std::ffi::CStr| {
        let value = vm::get_field(l, 1, name).map(|_| read_value(*top_slot(l) - 16));
        if value.is_some() {
            *top_slot(l) -= 16;
        }
        value.unwrap_or(RAW_NIL)
    };
    let text = |v| text_value(v).map(|b| String::from_utf8_lossy(&b).into_owned());
    let url = text(option(c"Url")).unwrap_or_default();
    if let Err(e) = validate_http_url(&url) {
        return Err(lua_raise(l, &format!("request: {e}")));
    }
    let method = text(option(c"Method")).unwrap_or_else(|| "GET".into()).to_ascii_uppercase();
    let body = text_value(option(c"Body"));
    let mut headers = text_pairs(option(c"Headers"));
    let mut cookies: Vec<String> = text_pairs(option(c"Cookies")).iter().map(|(k, v)| format!("{k}={v}")).collect();
    if !cookies.is_empty() {
        headers.retain(|(name, value)| {
            let cookie = name.eq_ignore_ascii_case("Cookie");
            if cookie {
                cookies.insert(0, value.clone());
            }
            !cookie
        });
        headers.push(("Cookie".into(), cookies.join("; ")));
    }
    if !HTTP_METHODS.contains(&method.as_str()) {
        return Err(lua_raise(l, "request: unsupported Method"));
    }
    Ok(HttpCall::Request { url, method, headers, body })
}

pub(super) unsafe fn push_http_reply(l: usize, reply: HttpReply) {
    let resp = match reply {
        HttpReply::Body(body) => return lua_push_string(l, &body),
        HttpReply::Response(resp) => resp,
    };
    let ctf = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let sff = LUA_RAWSETFIELD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ctf == 0 || sff == 0 {
        return lua_push_nil(l);
    }
    let create: CreateTableFn = std::mem::transmute(ctf);
    let setfield: SetFieldFn = std::mem::transmute(sff);
    create(l, 0, 8);
    lua_push_string(l, &resp.body);
    setfield(l, -2, b"Body\0".as_ptr().cast());
    lua_push_number(l, f64::from(resp.status));
    setfield(l, -2, b"StatusCode\0".as_ptr().cast());
    lua_push_bool(l, (200..300).contains(&resp.status));
    setfield(l, -2, b"Success\0".as_ptr().cast());
    lua_push_string(l, resp.message.as_bytes());
    setfield(l, -2, b"StatusMessage\0".as_ptr().cast());
    create(l, 0, resp.headers.len() as u32);
    for (name, value) in &resp.headers {
        if let Ok(name) = std::ffi::CString::new(name.as_str()) {
            lua_push_string(l, value.as_bytes());
            setfield(l, -2, name.as_ptr());
        }
    }
    setfield(l, -2, b"Headers\0".as_ptr().cast());
}

#[cfg(test)]
mod http_tests {
    use super::{GetCache, HttpCall, HttpReply};
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    #[test]
    fn only_http_and_https_urls_are_accepted() {
        assert!(super::validate_http_url("https://example.com/").is_ok());
        assert!(super::validate_http_url("http://example.com/").is_ok());
        for url in ["file:///etc/passwd", "FILE:///etc/passwd", "ftp://example.com/"] {
            assert!(super::validate_http_url(url).is_err(), "accepted {url}");
        }
    }

    fn received(send: impl FnOnce(&str)) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let head = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            String::from_utf8(head).unwrap()
        });
        send(&url);
        head.join().unwrap()
    }

    #[test]
    fn fingerprint_hides_the_machine_id() {
        let id = "0123456789abcdef0123456789abcdef";
        let print = super::fingerprint_of(id);
        assert!(print.len() == 64 && !print.contains(id));
        assert_eq!(print, super::fingerprint_of(id));
        assert_ne!(print, super::fingerprint_of("1123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn http_user_agent() {
        let has = |head: &str, agent: &str| {
            let line = format!("User-Agent: {agent}");
            assert!(head.lines().any(|l| l.eq_ignore_ascii_case(&line)), "{head}");
        };
        has(&received(|url| assert_eq!(super::http_get(url).unwrap(), b"ok")), "Roblox/WinInet");
        let heads = [
            received(|url| assert_eq!(super::http_post(url, b"").unwrap(), b"ok")),
            received(|url| assert_eq!(super::http_request(url, "GET", &[], None).status, 200)),
        ];
        for head in heads {
            has(&head, &format!("Rakione/{}", super::EXECUTOR_VERSION));
        }
    }

    fn empty_cache() -> GetCache {
        GetCache(std::collections::BTreeMap::new())
    }

    #[test]
    fn requests_to_roblox_are_blocked() {
        let blocked = |e: &str| assert!(e.contains("Rakione blocks"), "{e}");
        blocked(&super::http_get("https://economy.roblox.com/v1/user/currency").unwrap_err());
        blocked(&super::http_post("http://www.roblox.com/", b"").unwrap_err());
        let host = [("host".to_string(), "economy.roblox.com".to_string())];
        for (url, headers) in [("https://apis.roblox.com/", &[][..]), ("http://127.0.0.1:9/", &host[..])] {
            let reply = super::http_request(url, "GET", headers, None);
            assert_eq!(reply.status, 0);
            assert_eq!(reply.body, b"Nice try.");
        }
        const MOVED: &str = "302 Found\r\nLocation: https://economy.roblox.com/\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(httpget(&[MOVED], &[false]), ["Nice try."]);
    }

    #[test]
    fn url_hosts() {
        for (url, host) in [
            ("https://example.com/a?b=c", "example.com"),
            ("http://example.com:8080/", "example.com"),
            ("http://u:p@example.com:80/x", "example.com"),
            ("http://economy.roblox.com@example.com/", "example.com"),
            ("http://example.com\\@economy.roblox.com/", "example.com"),
            ("http://[::1]:80/", "::1"),
            ("https://example.com", "example.com"),
        ] {
            assert_eq!(super::url_host(url), host, "{url}");
        }
    }

    #[test]
    fn cache_expires() {
        let (mut cache, t) = (empty_cache(), Instant::now());
        cache.put("a", Some(b"\0\xff"), t, t);
        assert_eq!(cache.get("a", t).unwrap(), b"\0\xff");
        assert!(cache.get("b", t).is_none());
        assert!(cache.get("a", t + GetCache::LIFETIME - Duration::from_millis(1)).is_some());
        assert!(cache.get("a", t + GetCache::LIFETIME).is_none());
        assert_eq!(cache.size(), 0);
    }

    #[test]
    fn cache_keeps_the_newest_download() {
        let (mut cache, t) = (empty_cache(), Instant::now());
        let later = t + Duration::from_secs(1);
        cache.put("a", Some(b"new"), later, later);
        cache.put("a", Some(b"slow old"), t, later);
        cache.put("a", None, t, later);
        assert_eq!(cache.get("a", later).unwrap(), b"new");
        cache.put("a", None, later, later);
        assert!(cache.get("a", later).is_none());
    }

    #[test]
    fn cache_is_bounded() {
        let (mut cache, t) = (empty_cache(), Instant::now());
        cache.put("big", Some(&vec![0; GetCache::MAX_ENTRY]), t, t);
        assert!(cache.get("big", t).is_none());
        let body = vec![0; GetCache::MAX_ENTRY - 1];
        for i in 0..5 {
            let now = t + Duration::from_millis(i);
            cache.put(&i.to_string(), Some(&body), now, now);
            assert!(cache.size() <= GetCache::MAX_TOTAL);
        }
        assert!(cache.get("0", t).is_none());
        assert!((1..5).all(|i| cache.get(&i.to_string(), t).is_some()));
    }

    fn httpget(replies: &'static [&'static str], calls: &[bool]) -> Vec<String> {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for reply in replies {
                let (mut stream, _) = server.accept().unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                    head.push(byte[0]);
                }
                write!(stream, "HTTP/1.1 {reply}").unwrap();
            }
        });
        let get = |&no_cache: &bool| match (HttpCall::Get { url: url.clone(), no_cache }).run() {
            HttpReply::Body(body) => String::from_utf8(body).unwrap(),
            HttpReply::Response(_) => unreachable!(),
        };
        calls.iter().map(get).collect()
    }

    const ONE: &str = "200 OK\r\nContent-Length: 1\r\n\r\n1";
    const TWO: &str = "200 OK\r\nContent-Length: 1\r\n\r\n2";
    const ERROR: &str = "404 Not Found\r\nContent-Length: 1\r\n\r\nx";

    #[test]
    fn httpget_no_cache_downloads_again() {
        assert_eq!(httpget(&[ONE, TWO], &[false, false, true, false]), ["1", "1", "2", "2"]);
    }

    #[test]
    fn httpget_errors_are_not_cached() {
        assert_eq!(httpget(&[ERROR, ONE, ERROR, TWO], &[false, false, true, false]), ["", "1", "", "2"]);
    }
}

#[cfg(test)]
mod hwid_tests {
    #[test]
    fn hwid_is_a_stable_sha256_hex_and_matches_the_header_value() {
        let h = super::hwid();
        assert_eq!(h.len(), 64);
        assert!(h.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(h, super::hwid());
        if let Some(header) = super::current_fingerprint() {
            assert_eq!(h, header);
        }
    }
}
