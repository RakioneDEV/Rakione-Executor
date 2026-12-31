// SPDX-License-Identifier: AGPL-3.0-or-later
use sha2::Digest;

const IP_HEADERS: [&str; 3] = ["X-Forwarded-For", "X-Real-IP", "Client-IP"];

#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub fingerprint: String,
    pub ip: String,
    pub user_id: u64,
    pub game_id: String,
}

pub(crate) fn enabled() -> bool {
    crate::functions::scripts::decompile::settings_have("spoofer=true")
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Part {
    Hwid,
    Ip,
    UserId,
    GameId,
}

impl Part {
    fn off_line(self) -> &'static str {
        match self {
            Part::Hwid => "spoof_hwid=false",
            Part::Ip => "spoof_ip=false",
            Part::UserId => "spoof_userid=false",
            Part::GameId => "spoof_gameid=false",
        }
    }
}

fn part_on(settings: &str, part: Part) -> bool {
    settings.lines().any(|l| l == "spoofer=true") && !settings.lines().any(|l| l == part.off_line())
}

pub(crate) fn spoofs(part: Part) -> bool {
    crate::functions::scripts::decompile::settings_text().is_some_and(|t| part_on(&t, part))
}

pub(crate) fn current_proxy() -> Option<String> {
    if !spoofs(Part::Ip) {
        return None;
    }
    let raw = crate::functions::scripts::decompile::settings_value("spoofer_proxy")?;
    let url = proxy_url(&raw);
    if url.is_none() && !raw.trim().is_empty() {
        crate::core::logging::tell("spoofer: spoofer_proxy is not an http:// or socks5:// proxy, so none is used");
    }
    url
}

pub(crate) fn proxy_url(raw: &str) -> Option<String> {
    let url = raw.trim().trim_end_matches('/');
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("socks5://"))?;
    let bad = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '/' | '?' | '#');
    let host = rest.rsplit_once('@').map_or(rest, |(_, h)| h);
    let mut parts = host.split(':');
    let port_ok = |p: Option<&str>| p.is_none_or(|p| p.parse::<u16>().is_ok());
    if parts.next().is_none_or(str::is_empty) || !port_ok(parts.next()) || parts.next().is_some() || rest.contains(bad) {
        return None;
    }
    ureq::Proxy::new(url).ok().map(|_| url.to_owned())
}

fn random_bytes<const N: usize>() -> [u8; N] {
    use std::io::Read;
    let mut buf = [0u8; N];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return buf;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let mut seed = format!("rakione-spoof:{nanos}:{}", std::process::id()).into_bytes();
    let mut filled = 0;
    while filled < N {
        let block = sha2::Sha256::digest(&seed);
        let n = block.len().min(N - filled);
        buf[filled..filled + n].copy_from_slice(&block[..n]);
        filled += n;
        seed = block.to_vec();
    }
    buf
}

pub(crate) fn random_fingerprint(entropy: &[u8]) -> String {
    sha2::Sha256::digest([&b"rakione-spoof-fingerprint:"[..], entropy].concat()).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn public_ipv4(b: [u8; 4]) -> Option<String> {
    let bad = match b {
        [0 | 10 | 127, ..] => true,
        [100, 64..=127, ..] => true,
        [169, 254, ..] => true,
        [172, 16..=31, ..] => true,
        [192, 0, 0 | 2, _] | [192, 168, ..] | [198, 18..=19, ..] => true,
        [198, 51, 100, _] | [203, 0, 113, _] => true,
        [224..=255, ..] => true,
        _ => false,
    };
    (!bad).then(|| format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]))
}

fn random_ip() -> String {
    loop {
        if let Some(ip) = public_ipv4(random_bytes::<4>()) {
            return ip;
        }
    }
}

const USER_ID_MIN: u64 = 100_000_000;
const USER_ID_MAX: u64 = 5_999_999_999;

pub(crate) fn user_id_from(bytes: [u8; 8]) -> u64 {
    USER_ID_MIN + u64::from_le_bytes(bytes) % (USER_ID_MAX - USER_ID_MIN + 1)
}

fn random_game_id() -> String {
    uuid_v4(random_bytes::<16>())
}

pub(crate) fn uuid_v4(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn valid_fingerprint(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_ip(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| public_ipv4(ip.octets()).as_deref() == Some(s))
}

fn valid_user_id(id: u64) -> bool {
    (USER_ID_MIN..=USER_ID_MAX).contains(&id)
}

fn valid_game_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { matches!(c, b'0'..=b'9' | b'a'..=b'f') })
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::trim)
}

impl Identity {
    fn random() -> Self {
        Identity { fingerprint: random_fingerprint(&random_bytes::<32>()), ip: random_ip(), user_id: user_id_from(random_bytes::<8>()), game_id: random_game_id() }
    }

    fn serialize(&self) -> String {
        format!("fingerprint={}\nip={}\nuser_id={}\ngame_id={}\n", self.fingerprint, self.ip, self.user_id, self.game_id)
    }

    fn parse_complete(text: &str) -> Option<Identity> {
        Some(Identity {
            fingerprint: get(text, "fingerprint").filter(|v| valid_fingerprint(v))?.to_owned(),
            ip: get(text, "ip").filter(|v| valid_ip(v))?.to_owned(),
            user_id: get(text, "user_id").and_then(|v| v.parse::<u64>().ok()).filter(|id| valid_user_id(*id))?,
            game_id: get(text, "game_id").filter(|v| valid_game_id(v))?.to_owned(),
        })
    }

    fn parse_or_fill(text: &str) -> Identity {
        let random = Identity::random();
        Identity {
            fingerprint: get(text, "fingerprint").filter(|v| valid_fingerprint(v)).map_or(random.fingerprint, str::to_owned),
            ip: get(text, "ip").filter(|v| valid_ip(v)).map_or(random.ip, str::to_owned),
            user_id: get(text, "user_id").and_then(|v| v.parse::<u64>().ok()).filter(|id| valid_user_id(*id)).unwrap_or(random.user_id),
            game_id: get(text, "game_id").filter(|v| valid_game_id(v)).map_or(random.game_id, str::to_owned),
        }
    }
}

static STORE: std::sync::Mutex<Option<Identity>> = std::sync::Mutex::new(None);

fn path() -> Option<std::path::PathBuf> {
    crate::functions::scripts::decompile::config_file("spoof.conf")
}

fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub fn identity() -> Identity {
    let mut kept = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = path() else {
        return kept.get_or_insert_with(Identity::random).clone();
    };
    identity_at(&path, &mut kept)
}

fn identity_at(path: &std::path::Path, kept: &mut Option<Identity>) -> Identity {
    let text = std::fs::read_to_string(path).ok();
    if let Some(id) = text.as_deref().and_then(Identity::parse_complete) {
        *kept = None;
        return id;
    }
    let id = match (text.as_deref(), kept.take()) {
        (None, Some(id)) => id,
        (text, _) => Identity::parse_or_fill(text.unwrap_or("")),
    };
    match write_atomic(path, &id.serialize()) {
        Ok(()) => {}
        Err(e) => {
            crate::core::logging::tell(&format!("spoofer: cannot save spoof.conf ({e}); the values last until this process ends"));
            *kept = Some(id.clone());
        }
    }
    id
}

pub fn peek() -> Option<Identity> {
    Identity::parse_complete(&std::fs::read_to_string(path()?).ok()?)
}

pub fn rotate() -> Identity {
    let mut kept = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = path() else {
        let id = Identity::random();
        *kept = Some(id.clone());
        return id;
    };
    rotate_at(&path, &mut kept)
}

fn rotate_at(path: &std::path::Path, kept: &mut Option<Identity>) -> Identity {
    let id = Identity::random();
    match write_atomic(path, &id.serialize()) {
        Ok(()) => *kept = None,
        Err(e) => {
            crate::core::logging::tell(&format!("spoofer: cannot save spoof.conf ({e}); the values last until this process ends"));
            *kept = Some(id.clone());
        }
    }
    id
}

type Stamp = (u128, u64, u64);

fn stamp_of(path: &std::path::Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((m.mtime() as u128 * 1_000_000_000 + m.mtime_nsec() as u128, m.len(), m.ino()))
}

struct UserIdCache {
    seen: Option<Stamp>,
    id: u64,
}

fn refresh_user_id(path: &std::path::Path, cache: &mut UserIdCache, force: bool) -> bool {
    let now = stamp_of(path);
    if !force && cache.id != 0 && now.is_some() && now == cache.seen {
        return false;
    }
    let mut kept = None;
    let id = identity_at(path, &mut kept).user_id;
    cache.seen = stamp_of(path);
    cache.id = id;
    true
}

static USER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static USER_ID_CACHE: std::sync::Mutex<UserIdCache> = std::sync::Mutex::new(UserIdCache { seen: None, id: 0 });
static USER_ID_CHECKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn refresh_user_id_now() -> u64 {
    use std::sync::atomic::Ordering::Relaxed;
    let id = match path() {
        Some(path) => {
            let mut cache = USER_ID_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            refresh_user_id(&path, &mut cache, true);
            cache.id
        }
        None => identity().user_id,
    };
    USER_ID.store(id, Relaxed);
    id
}

pub(crate) fn current_user_id() -> u64 {
    use std::sync::atomic::Ordering::Relaxed;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let last = USER_ID_CHECKED.load(Relaxed);
    let due = USER_ID.load(Relaxed) == 0 || now.saturating_sub(last) >= 1000;
    if due && USER_ID_CHECKED.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
        if let (Some(path), Ok(mut cache)) = (path(), USER_ID_CACHE.try_lock()) {
            if refresh_user_id(&path, &mut cache, false) {
                USER_ID.store(cache.id, Relaxed);
            }
        }
    }
    USER_ID.load(Relaxed)
}

fn due(now: u64, last: u64, period: u64) -> bool {
    now.saturating_sub(last) >= period
}

static ON_CACHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static ON_CHECKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn still_on() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let last = ON_CHECKED.load(Relaxed);
    if due(now, last, 1000) && ON_CHECKED.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
        ON_CACHED.store(spoofs(Part::UserId), Relaxed);
    }
    ON_CACHED.load(Relaxed)
}

pub(crate) fn note_enabled(on: bool) {
    use std::sync::atomic::Ordering::Relaxed;
    ON_CACHED.store(on, Relaxed);
    ON_CHECKED.store(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64), Relaxed);
}

pub fn real_fingerprint() -> String {
    crate::functions::http::client::real_hwid()
}

pub(crate) fn game_id() -> Option<String> {
    spoofs(Part::GameId).then(|| identity().game_id)
}

pub(crate) fn spoofed_fingerprint() -> Option<String> {
    spoofs(Part::Hwid).then(|| identity().fingerprint)
}

pub(crate) fn ip_headers(on: bool, proxied: bool, ip: &str) -> Vec<(&'static str, String)> {
    if on && !proxied { IP_HEADERS.iter().map(|name| (*name, ip.to_owned())).collect() } else { Vec::new() }
}

pub(crate) fn fingerprint<'a>(fake: Option<&'a str>, real: Option<&'a str>) -> Option<&'a str> {
    fake.or(real)
}

pub(crate) fn current_ip_headers() -> Vec<(&'static str, String)> {
    let on = spoofs(Part::Ip);
    ip_headers(on, on && current_proxy().is_some(), &if on { identity().ip } else { String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_can_be_left_real() {
        let all = [Part::Hwid, Part::Ip, Part::UserId, Part::GameId];
        assert!(all.iter().all(|p| part_on("spoofer=true\n", *p)));
        let only_ip_userid = "spoofer=true\nspoof_hwid=false\nspoof_gameid=false\n";
        assert_eq!(all.map(|p| part_on(only_ip_userid, p)), [false, true, true, false]);
        assert!(all.iter().all(|p| !part_on("spoofer=false\nspoof_ip=true\n", *p)));
    }

    #[test]
    fn due_after_the_period() {
        assert!(due(2000, 1000, 1000));
        assert!(!due(1999, 1000, 1000));
        assert!(!due(500, 1000, 1000));
        assert!(due(5, 0, 0));
    }

    #[test]
    fn fingerprint_has_the_real_format() {
        let print = random_fingerprint(&random_bytes::<32>());
        assert!(print.len() == 64 && print.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(print, random_fingerprint(&random_bytes::<32>()));
        assert_eq!(random_fingerprint(b"a"), random_fingerprint(b"a"));
    }

    #[test]
    fn user_ids_are_in_range() {
        for b in [[0u8; 8], [255; 8], [1, 2, 3, 4, 5, 6, 7, 8], 5_999_999_999u64.to_le_bytes(), 6_000_000_000u64.to_le_bytes()] {
            let id = user_id_from(b);
            assert!((USER_ID_MIN..=USER_ID_MAX).contains(&id), "{id}");
        }
    }

    #[test]
    fn ips_are_public() {
        for b in [[10, 0, 0, 1], [127, 0, 0, 1], [192, 168, 1, 1], [172, 20, 0, 1], [169, 254, 1, 1], [100, 64, 0, 1], [0, 1, 2, 3], [224, 0, 0, 1], [255, 255, 255, 255], [203, 0, 113, 5]] {
            assert_eq!(public_ipv4(b), None, "{b:?}");
        }
        assert_eq!(public_ipv4([8, 8, 4, 4]).as_deref(), Some("8.8.4.4"));
        assert_eq!(public_ipv4([172, 32, 0, 1]).as_deref(), Some("172.32.0.1"));
        for _ in 0..50 {
            let ip = random_ip();
            let parts: Vec<u8> = ip.split('.').map(|p| p.parse().unwrap()).collect();
            assert_eq!(parts.len(), 4);
            assert!(public_ipv4([parts[0], parts[1], parts[2], parts[3]]).is_some(), "{ip}");
        }
    }

    #[test]
    fn headers_follow_the_setting() {
        assert!(ip_headers(false, false, "8.8.4.4").is_empty());
        assert!(ip_headers(true, true, "8.8.4.4").is_empty());
        let on = ip_headers(true, false, "8.8.4.4");
        let names: Vec<&str> = on.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["X-Forwarded-For", "X-Real-IP", "Client-IP"]);
        assert!(on.iter().all(|(_, v)| v == "8.8.4.4"));
        assert_eq!(fingerprint(None, Some("real")), Some("real"));
        assert_eq!(fingerprint(None, None), None);
        assert_eq!(fingerprint(Some("fake"), Some("real")), Some("fake"));
        assert_eq!(fingerprint(Some("fake"), None), Some("fake"));
    }

    #[test]
    fn proxy_urls_are_checked() {
        for ok in ["http://127.0.0.1:8080", "socks5://127.0.0.1:1080", " http://proxy.example:3128/ ", "socks5://user:pw@host:1080", "http://proxy.example"] {
            assert!(proxy_url(ok).is_some(), "{ok}");
        }
        assert_eq!(proxy_url(" http://h:1/ ").as_deref(), Some("http://h:1"));
        for bad in ["", "   ", "127.0.0.1:8080", "https://h:1", "socks4://h:1", "socks://h:1", "ftp://h", "http://", "socks5://", "http://:80", "http://h:1/path", "http://h :1", "http://h:x", "http://h:1\nx", "javascript:alert(1)"] {
            assert_eq!(proxy_url(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn game_ids_are_uuid_v4() {
        for b in [[0u8; 16], [255; 16], [1; 16], random_bytes::<16>()] {
            let id = uuid_v4(b);
            assert!(valid_game_id(&id), "{id}");
            assert_eq!(id.len(), 36);
            assert_eq!(id, id.to_lowercase());
        }
        assert_eq!(uuid_v4([0; 16]), "00000000-0000-4000-8000-000000000000");
        assert_eq!(uuid_v4([255; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_ne!(random_game_id(), random_game_id());
        for bad in ["", "123e4567-e89b-12d3-a456-426614174000", "123e4567-e89b-42d3-c456-426614174000", "123E4567-E89B-42D3-A456-426614174000", "123e4567e89b42d3a456426614174000", "123e4567-e89b-42d3-a456-42661417400"] {
            assert!(!valid_game_id(bad), "{bad}");
        }
    }

    #[test]
    fn spoofed_session_headers_use_the_game_id() {
        let id = random_game_id();
        let headers = crate::functions::http::web_id::session_headers(Some(&id));
        assert_eq!(headers[0], ("Roblox-Game-Id", id.clone()));
        assert_eq!(headers[1], ("Roblox-Session-Id", format!("{{\"GameId\":\"{id}\"}}")));
    }

    #[test]
    fn stored_values_round_trip_and_heal() {
        let id = Identity::random();
        assert_eq!(Identity::parse_complete(&id.serialize()), Some(id.clone()));
        assert_eq!(Identity::parse_or_fill(&id.serialize()), id);
        let broken = format!("fingerprint=zz\nip=10.0.0.1\nuser_id=5\ngame_id={}\n", id.game_id);
        assert_eq!(Identity::parse_complete(&broken), None);
        let healed = Identity::parse_or_fill(&broken);
        assert_eq!(healed.game_id, id.game_id);
        assert!(valid_fingerprint(&healed.fingerprint) && valid_ip(&healed.ip) && valid_user_id(healed.user_id));
        assert_eq!(Identity::parse_complete(&healed.serialize()), Some(healed));
        let partial = id.serialize().replace("user_id=", "uid=");
        assert_eq!(Identity::parse_complete(&partial), None);
        assert_eq!(Identity::parse_or_fill(&partial).fingerprint, id.fingerprint);
        assert!(Identity::parse_complete("").is_none());
        assert!(valid_user_id(Identity::parse_or_fill("").user_id));
    }

    #[test]
    fn writes_are_atomic_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rakione-spoof-test-{}", std::process::id()));
        let file = dir.join("sub/spoof.conf");
        write_atomic(&file, "a=1\n").unwrap();
        write_atomic(&file, "a=2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a=2\n");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rakione-spoof-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("spoof.conf")
    }

    #[test]
    fn rotate_replaces_the_file_with_new_values_at_once() {
        let file = temp_file("rotate");
        let mut kept = None;
        let first = identity_at(&file, &mut kept);
        assert_eq!(identity_at(&file, &mut kept), first);
        let second = rotate_at(&file, &mut kept);
        assert_ne!(second, first);
        assert_ne!(second.fingerprint, first.fingerprint);
        assert_eq!(identity_at(&file, &mut None), second);
        assert_eq!(Identity::parse_complete(&std::fs::read_to_string(&file).unwrap()), Some(second));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn user_id_follows_the_file_only_when_it_changed() {
        let file = temp_file("userid");
        let mut cache = UserIdCache { seen: None, id: 0 };
        assert!(refresh_user_id(&file, &mut cache, false));
        let first = cache.id;
        assert!(valid_user_id(first));
        assert!(!refresh_user_id(&file, &mut cache, false), "unchanged file: no re-read");
        let rotated = rotate_at(&file, &mut None);
        assert!(refresh_user_id(&file, &mut cache, false), "rotation noticed");
        assert_eq!(cache.id, rotated.user_id);
        let mut edited = rotated.clone();
        edited.user_id = if rotated.user_id == USER_ID_MIN { USER_ID_MIN + 1 } else { USER_ID_MIN };
        write_atomic(&file, &edited.serialize()).unwrap();
        assert!(refresh_user_id(&file, &mut cache, false));
        assert_eq!(cache.id, edited.user_id);
        assert!(refresh_user_id(&file, &mut cache, true));
        std::fs::remove_file(&file).unwrap();
        assert!(refresh_user_id(&file, &mut cache, false));
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
