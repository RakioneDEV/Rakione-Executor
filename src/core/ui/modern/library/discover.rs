// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RemoteScript {
    pub id: String,
    pub title: String,
    pub description: String,
    pub game: String,
    pub owner: String,
    pub views: u64,
    pub verified: bool,
    pub has_key: bool,
    pub patched: bool,
    pub universal: bool,
    pub free: bool,
    pub image_url: String,
    pub script: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscoverMode {
    #[default]
    All,
    Free,
    Paid,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum TriState {
    #[default]
    Any,
    Yes,
    No,
}

impl TriState {
    pub fn as_param(self) -> Option<&'static str> {
        match self {
            TriState::Any => None,
            TriState::Yes => Some("1"),
            TriState::No => Some("0"),
        }
    }

    pub fn is_set(self) -> bool {
        self != TriState::Any
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscoverSort {
    #[default]
    Trending,
    UpdatedAt,
    Views,
    Likes,
    Dislikes,
    CreatedAt,
    Accuracy,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Desc,
    Asc,
}

#[derive(Clone)]
pub struct DiscoverFilters {
    pub mode: DiscoverMode,
    pub verified: TriState,
    pub key: TriState,
    pub universal: TriState,
    pub patched: TriState,
    pub owner: String,
    pub place_id: String,
    pub strict: bool,
    pub order: SortOrder,
}

impl Default for DiscoverFilters {
    fn default() -> Self {
        Self {
            mode: DiscoverMode::All,
            verified: TriState::Any,
            key: TriState::Any,
            universal: TriState::Any,
            patched: TriState::Any,
            owner: String::new(),
            place_id: String::new(),
            strict: true,
            order: SortOrder::Desc,
        }
    }
}

impl DiscoverFilters {
    pub fn active_count(&self) -> usize {
        usize::from(self.mode != DiscoverMode::All)
            + usize::from(self.verified.is_set())
            + usize::from(self.key.is_set())
            + usize::from(self.universal.is_set())
            + usize::from(self.patched.is_set())
            + usize::from(!self.owner.trim().is_empty())
            + usize::from(!self.place_id.trim().is_empty())
            + usize::from(!self.strict)
    }

    pub fn has_api_filters(&self) -> bool {
        self.mode != DiscoverMode::All
            || self.verified.is_set()
            || self.key.is_set()
            || self.universal.is_set()
            || self.patched.is_set()
            || !self.owner.trim().is_empty()
            || !self.place_id.trim().is_empty()
    }
}

struct DecodedImage {
    url: String,
    image: Option<egui::ColorImage>,
}

pub struct DiscoverState {
    pub filters: DiscoverFilters,
    pub sort: DiscoverSort,
    pub items: Vec<RemoteScript>,
    pub selected: Option<usize>,
    pub loading: bool,
    pub error: Option<String>,
    pub copied_at: Option<Instant>,
    pub filters_open: bool,
    pub initialized: bool,
    pub page: u32,
    pub has_more: bool,
    rx: Option<Receiver<Result<(Vec<RemoteScript>, bool, bool), String>>>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    thumbs_inflight: HashSet<String>,
    thumb_tx: std::sync::mpsc::Sender<DecodedImage>,
    thumb_rx: Receiver<DecodedImage>,
    detail_inflight: HashSet<String>,
    detail_tx: std::sync::mpsc::Sender<(String, String, String, String)>,
    detail_rx: Receiver<(String, String, String, String)>,
}

impl Default for DiscoverState {
    fn default() -> Self {
        let (thumb_tx, thumb_rx) = channel();
        let (detail_tx, detail_rx) = channel();
        Self {
            filters: DiscoverFilters::default(),
            sort: DiscoverSort::Trending,
            items: Vec::new(),
            selected: None,
            loading: false,
            error: None,
            copied_at: None,
            filters_open: false,
            initialized: false,
            page: 1,
            has_more: false,
            rx: None,
            thumbs: HashMap::new(),
            thumbs_inflight: HashSet::new(),
            thumb_tx,
            thumb_rx,
            detail_inflight: HashSet::new(),
            detail_tx,
            detail_rx,
        }
    }
}

impl DiscoverState {
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            if let Ok(res) = rx.try_recv() {
                self.loading = false;
                self.rx = None;
                match res {
                    Ok((items, has_more, append)) => {
                        self.error = None;
                        self.has_more = has_more;
                        if append {
                            let existing: HashSet<String> = self.items.iter().map(|s| s.id.clone()).collect();
                            for item in items {
                                if !existing.contains(&item.id) {
                                    self.items.push(item);
                                }
                            }
                        } else {
                            self.selected = None;
                            self.items = items;
                        }
                    }
                    Err(e) => {
                        self.error = Some(e);
                    }
                }
            }
        }
        while let Ok(decoded) = self.thumb_rx.try_recv() {
            self.thumbs_inflight.remove(&decoded.url);
            let tex = decoded.image.map(|img| {
                ctx.load_texture(format!("disc_thumb:{}", decoded.url), img, egui::TextureOptions::LINEAR)
            });
            self.thumbs.insert(decoded.url, tex);
        }
        while let Ok((id, script, desc, owner)) = self.detail_rx.try_recv() {
            self.detail_inflight.remove(&id);
            if let Some(item) = self.items.iter_mut().find(|s| s.id == id) {
                if !script.is_empty() {
                    item.script = script;
                }
                if !desc.is_empty() {
                    item.description = desc;
                }
                if item.owner.is_empty() && !owner.is_empty() {
                    item.owner = owner;
                }
            }
        }
    }

    pub fn request_detail(&mut self, settings: &Settings, id: &str) {
        if id.is_empty() || self.detail_inflight.contains(id) || settings.script_provider == "rscripts" {
            return;
        }
        self.detail_inflight.insert(id.to_string());
        let id_owned = id.to_string();
        let tx = self.detail_tx.clone();
        std::thread::spawn(move || {
            let url = format!("https://scriptblox.com/api/script/{}", urlencode(&id_owned));
            let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build();
            let Ok(resp) = agent.get(&url).set("User-Agent", concat!("Rakione/", env!("CARGO_PKG_VERSION"))).call() else {
                let _ = tx.send((id_owned, String::new(), String::new(), String::new()));
                return;
            };
            let Ok(body) = resp.into_string() else {
                let _ = tx.send((id_owned, String::new(), String::new(), String::new()));
                return;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) else {
                let _ = tx.send((id_owned, String::new(), String::new(), String::new()));
                return;
            };
            let s = val.get("script").unwrap_or(&val);
            let script = s.get("script").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let desc = s.get("features").or_else(|| s.get("description")).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let owner = extract_owner(s);
            let _ = tx.send((id_owned, script, desc, owner));
        });
    }

    pub fn request_thumb(&mut self, url: &str) {
        if url.is_empty() || self.thumbs.contains_key(url) || self.thumbs_inflight.contains(url) {
            return;
        }
        self.thumbs_inflight.insert(url.to_string());
        let url_owned = url.to_string();
        let tx = self.thumb_tx.clone();
        std::thread::spawn(move || {
            let image = download_and_decode(&url_owned);
            let _ = tx.send(DecodedImage { url: url_owned, image });
        });
    }

    pub fn fetch(&mut self, settings: &Settings, query: String) {
        self.page = 1;
        self.fetch_page(settings, query, 1, false);
    }

    pub fn fetch_more(&mut self, settings: &Settings, query: String) {
        let next = self.page + 1;
        self.page = next;
        self.fetch_page(settings, query, next, true);
    }

    fn fetch_page(&mut self, settings: &Settings, query: String, page: u32, append: bool) {
        self.initialized = true;
        self.loading = true;
        self.error = None;
        let provider = settings.script_provider.clone();
        let rscripts_key = settings.rscripts_api_key.trim().to_string();
        let filters = self.filters.clone();
        let sort = self.sort;
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let res = if provider == "rscripts" {
                fetch_rscripts(&query, &rscripts_key, &filters, sort, page)
            } else {
                fetch_scriptblox(&query, &filters, sort, page)
            };
            let _ = tx.send(res.map(|(items, has_more)| (items, has_more, append)));
        });
    }
}

fn download_and_decode(url: &str) -> Option<egui::ColorImage> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build();
    let referer = if url.contains("rscripts.net") {
        "https://rscripts.net/"
    } else if url.contains("scriptblox.com") {
        "https://scriptblox.com/"
    } else {
        ""
    };
    let mut req = agent
        .get(url)
        .set("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .set("Accept", "image/webp,image/png,image/jpeg,image/*;q=0.8,*/*;q=0.5");
    if !referer.is_empty() {
        req = req.set("Referer", referer);
    }
    let resp = req.call().ok()?;
    let mut bytes = Vec::new();
    resp.into_reader().take(4 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    let dyn_img = image::load_from_memory(&bytes).ok()?;
    let rgba = dyn_img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn first_non_empty_str<'a>(candidates: &[Option<&'a serde_json::Value>]) -> &'a str {
    for c in candidates {
        if let Some(s) = c.and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            return s;
        }
    }
    ""
}

fn resolve_image_url(base: &str, raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        String::new()
    } else if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else if raw.starts_with("//") {
        format!("https:{raw}")
    } else if raw.starts_with('/') {
        format!("{base}{raw}")
    } else {
        format!("{base}/{raw}")
    }
}

fn extract_owner(item: &serde_json::Value) -> String {
    if let Some(o) = item.get("owner") {
        if let Some(s) = o.as_str().filter(|s| !s.is_empty()) {
            return s.to_string();
        }
        if let Some(s) = o.get("username").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            return s.to_string();
        }
    }
    if let Some(s) = item.get("user").and_then(|u| u.get("username")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    if let Some(s) = item.get("author").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    String::new()
}

fn fetch_scriptblox(query: &str, filters: &DiscoverFilters, sort: DiscoverSort, page: u32) -> Result<(Vec<RemoteScript>, bool), String> {
    let q = query.trim();
    let is_trending = q.is_empty() && sort == DiscoverSort::Trending && !filters.has_api_filters() && page == 1;
    let mut url = if !q.is_empty() {
        format!("https://scriptblox.com/api/script/search?q={}&max=20&page={page}", urlencode(q))
    } else if is_trending {
        "https://scriptblox.com/api/script/trending".to_string()
    } else {
        format!("https://scriptblox.com/api/script/fetch?max=20&page={page}")
    };

    if url.contains('?') {
        let sort_param = match sort {
            DiscoverSort::Trending | DiscoverSort::UpdatedAt => "updatedAt",
            DiscoverSort::Views => "views",
            DiscoverSort::Likes => "likeCount",
            DiscoverSort::Dislikes => "dislikeCount",
            DiscoverSort::CreatedAt => "createdAt",
            DiscoverSort::Accuracy => {
                if !q.is_empty() { "accuracy" } else { "updatedAt" }
            }
        };
        let order_param = match filters.order {
            SortOrder::Desc => "desc",
            SortOrder::Asc => "asc",
        };
        url.push_str(&format!("&sortBy={sort_param}&order={order_param}"));
        match filters.mode {
            DiscoverMode::Free => url.push_str("&mode=free"),
            DiscoverMode::Paid => url.push_str("&mode=paid"),
            DiscoverMode::All => {}
        }
        if let Some(v) = filters.verified.as_param() {
            url.push_str(&format!("&verified={v}"));
        }
        if let Some(v) = filters.key.as_param() {
            url.push_str(&format!("&key={v}"));
        }
        if let Some(v) = filters.universal.as_param() {
            url.push_str(&format!("&universal={v}"));
        }
        if let Some(v) = filters.patched.as_param() {
            url.push_str(&format!("&patched={v}"));
        }
        let owner = filters.owner.trim();
        if !owner.is_empty() {
            url.push_str(&format!("&owner={}", urlencode(owner)));
        }
        let place_id = filters.place_id.trim();
        if !place_id.is_empty() && place_id.chars().all(|c| c.is_ascii_digit()) {
            url.push_str(&format!("&placeId={place_id}"));
        }
        if !q.is_empty() {
            url.push_str(&format!("&strict={}", filters.strict));
        }
    }

    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).build();
    let body = agent
        .get(&url)
        .set("User-Agent", concat!("Rakione/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| format!("ScriptBlox request failed: {e}"))?
        .into_string()
        .map_err(|e| format!("ScriptBlox read failed: {e}"))?;

    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("Invalid JSON: {e}"))?;
    let result = val.get("result");
    let arr = result
        .and_then(|r| r.get("scripts"))
        .and_then(|s| s.as_array())
        .ok_or_else(|| "Unexpected ScriptBlox response".to_string())?;
    let total_pages = result.and_then(|r| r.get("totalPages")).and_then(|v| v.as_u64());
    let has_more = if is_trending {
        true
    } else if let Some(tp) = total_pages {
        (page as u64) < tp
    } else {
        !arr.is_empty()
    };

    let raw_count = arr.len();
    let mut out = Vec::with_capacity(raw_count);
    for item in arr {
        let verified = item.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
        let has_key = item.get("key").and_then(|v| v.as_bool()).unwrap_or(false);
        let patched = item.get("isPatched").and_then(|v| v.as_bool()).unwrap_or(false);
        let universal = item.get("isUniversal").and_then(|v| v.as_bool()).unwrap_or(false);
        let script_type = item.get("scriptType").and_then(|v| v.as_str()).unwrap_or("free");
        let free = !script_type.eq_ignore_ascii_case("paid");

        if filters.mode == DiscoverMode::Free && !free {
            continue;
        }
        if filters.mode == DiscoverMode::Paid && free {
            continue;
        }
        if matches!(filters.key, TriState::No) && has_key {
            continue;
        }
        if matches!(filters.key, TriState::Yes) && !has_key {
            continue;
        }
        if matches!(filters.verified, TriState::Yes) && !verified {
            continue;
        }
        if matches!(filters.verified, TriState::No) && verified {
            continue;
        }
        if matches!(filters.universal, TriState::Yes) && !universal {
            continue;
        }
        if matches!(filters.universal, TriState::No) && universal {
            continue;
        }
        if matches!(filters.patched, TriState::No) && patched {
            continue;
        }
        if matches!(filters.patched, TriState::Yes) && !patched {
            continue;
        }

        let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled").to_string();
        let description = item
            .get("features")
            .or_else(|| item.get("description"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let game = if universal {
            "Universal".to_string()
        } else {
            item.get("game")
                .and_then(|g| g.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("Game")
                .to_string()
        };
        let owner = extract_owner(item);
        let views = item.get("views").and_then(|v| v.as_u64()).unwrap_or(0);
        let id = item
            .get("slug")
            .or_else(|| item.get("_id"))
            .and_then(|v| v.as_str())
            .unwrap_or(&title)
            .to_string();
        let script = item.get("script").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let raw_img = first_non_empty_str(&[
            item.get("image"),
            item.get("game").and_then(|g| g.get("imageUrl")),
        ]);
        let image_url = resolve_image_url("https://scriptblox.com", raw_img);

        out.push(RemoteScript {
            id,
            title,
            description,
            game,
            owner,
            views,
            verified,
            has_key,
            patched,
            universal,
            free,
            image_url,
            script,
        });
    }
    if sort == DiscoverSort::Views {
        out.sort_by(|a, b| b.views.cmp(&a.views));
    }
    Ok((out, has_more))
}

fn rscripts_error_message(body: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    let err = val.get("error")?;
    if let Some(msg) = err.as_str().filter(|s| !s.is_empty()) {
        return Some(msg.to_string());
    }
    let msg = err.get("message").and_then(|v| v.as_str()).unwrap_or("");
    let code = err.get("code").and_then(|v| v.as_str()).unwrap_or("");
    match (code.is_empty(), msg.is_empty()) {
        (false, false) => Some(format!("{code}: {msg}")),
        (true, false) => Some(msg.to_string()),
        (false, true) => Some(code.to_string()),
        (true, true) => None,
    }
}

fn fetch_rscripts(query: &str, api_key: &str, filters: &DiscoverFilters, sort: DiscoverSort, page: u32) -> Result<(Vec<RemoteScript>, bool), String> {
    if api_key.is_empty() {
        return Err("RScripts.net requires an API key. Add one in Settings → General.".to_string());
    }
    let q = if query.trim().is_empty() { "universal" } else { query.trim() };
    let url = format!("https://api.rscripts.net/v1/search?q={}&limit=20&page={page}&includeScript=true", urlencode(q));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).build();
    let body = match agent
        .get(&url)
        .set("Authorization", &format!("Bearer {api_key}"))
        .set("X-Api-Key", api_key)
        .set("User-Agent", concat!("Rakione/", env!("CARGO_PKG_VERSION")))
        .call()
    {
        Ok(resp) => resp.into_string().map_err(|e| format!("RScripts read failed: {e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let err_body = resp.into_string().unwrap_or_default();
            if let Some(msg) = rscripts_error_message(&err_body) {
                return Err(format!("RScripts ({status}): {msg}"));
            }
            return Err(format!("RScripts HTTP {status}"));
        }
        Err(e) => return Err(format!("RScripts request failed: {e}")),
    };

    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("Invalid JSON: {e}"))?;
    if val.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let msg = rscripts_error_message(&body).unwrap_or_else(|| "Request rejected by RScripts.net".to_string());
        return Err(msg);
    }

    let data = val.get("data");
    let arr = data
        .and_then(|d| {
            d.as_array()
                .or_else(|| d.get("results").and_then(|v| v.as_array()))
                .or_else(|| d.get("scripts").and_then(|v| v.as_array()))
                .or_else(|| d.get("items").and_then(|v| v.as_array()))
        })
        .or_else(|| val.get("results").and_then(|v| v.as_array()))
        .or_else(|| val.get("scripts").and_then(|v| v.as_array()))
        .ok_or_else(|| {
            if let Some(msg) = rscripts_error_message(&body) {
                msg
            } else {
                let keys: Vec<&str> = val.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
                format!("Unexpected RScripts response (keys: {})", keys.join(", "))
            }
        })?;

    let raw_count = arr.len();
    let total = data.and_then(|d| d.get("total")).and_then(|v| v.as_u64());
    let total_pages = val
        .get("meta")
        .and_then(|m| m.get("totalPages").or_else(|| m.get("pagination").and_then(|p| p.get("totalPages"))))
        .and_then(|v| v.as_u64());
    let has_more = if let Some(tp) = total_pages {
        (page as u64) < tp
    } else if let Some(t) = total {
        (page as u64 * 20) < t
    } else {
        raw_count >= 15
    };

    let mut out = Vec::with_capacity(raw_count);
    for item in arr {
        let verified = item.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
        let has_key = item.get("keySystem").or_else(|| item.get("key")).and_then(|v| v.as_bool()).unwrap_or(false);
        let patched = item.get("patched").or_else(|| item.get("isPatched")).and_then(|v| v.as_bool()).unwrap_or(false);
        let universal = item.get("universal").or_else(|| item.get("isUniversal")).and_then(|v| v.as_bool()).unwrap_or(false);
        let free = !item.get("paid").and_then(|v| v.as_bool()).unwrap_or(false);
        if filters.mode == DiscoverMode::Free && !free {
            continue;
        }
        if filters.mode == DiscoverMode::Paid && free {
            continue;
        }
        if matches!(filters.key, TriState::No) && has_key {
            continue;
        }
        if matches!(filters.key, TriState::Yes) && !has_key {
            continue;
        }
        if matches!(filters.verified, TriState::Yes) && !verified {
            continue;
        }
        if matches!(filters.verified, TriState::No) && verified {
            continue;
        }
        if matches!(filters.universal, TriState::Yes) && !universal {
            continue;
        }
        if matches!(filters.universal, TriState::No) && universal {
            continue;
        }
        if matches!(filters.patched, TriState::No) && patched {
            continue;
        }
        if matches!(filters.patched, TriState::Yes) && !patched {
            continue;
        }
        let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled").to_string();
        let description = item.get("description").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let game = item
            .get("game")
            .and_then(|g| g.get("title").or_else(|| g.get("name")))
            .and_then(|v| v.as_str())
            .unwrap_or(if universal { "Universal" } else { "Game" })
            .to_string();
        let owner = extract_owner(item);
        let views = item.get("views").and_then(|v| v.as_u64()).unwrap_or(0);
        let id = item
            .get("slug")
            .or_else(|| item.get("id"))
            .or_else(|| item.get("_id"))
            .and_then(|v| v.as_str())
            .unwrap_or(&title)
            .to_string();
        let script = item
            .get("rawScript")
            .or_else(|| item.get("script"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let raw_script_img = first_non_empty_str(&[
            item.get("image"),
            item.get("imageUrl"),
            item.get("thumbnail"),
            item.get("img"),
        ]);
        let raw_game_img = first_non_empty_str(&[
            item.get("gameThumbnail"),
            item.get("game").and_then(|g| g.get("imgurl")),
            item.get("game").and_then(|g| g.get("image")),
            item.get("game").and_then(|g| g.get("imageUrl")),
            item.get("game").and_then(|g| g.get("gameThumbnail")),
            item.get("game").and_then(|g| g.get("thumbnail")),
            item.get("game").and_then(|g| g.get("logo")),
            item.get("game").and_then(|g| g.get("thumbnails")).and_then(|t| t.as_array()).and_then(|a| a.first()),
        ]);
        let script_img = resolve_image_url("https://rscripts.net", raw_script_img);
        let game_img = resolve_image_url("https://rscripts.net", raw_game_img);
        let image_url = if !script_img.is_empty() && !script_img.contains("rscripts.net/") {
            script_img
        } else if !game_img.is_empty() && !game_img.contains("rscripts.net/") {
            game_img
        } else {
            String::new()
        };

        out.push(RemoteScript {
            id,
            title,
            description,
            game,
            owner,
            views,
            verified,
            has_key,
            patched,
            universal,
            free,
            image_url,
            script,
        });
    }
    if sort == DiscoverSort::Views {
        out.sort_by(|a, b| b.views.cmp(&a.views));
    }
    Ok((out, has_more))
}

fn format_views(v: u64) -> String {
    if v >= 1_000_000 {
        format!("{:.1}M views", v as f64 / 1_000_000.0)
    } else if v >= 1_000 {
        format!("{:.1}k views", v as f64 / 1_000.0)
    } else {
        format!("{v} views")
    }
}

fn meta_line(s: &RemoteScript) -> String {
    if s.owner.is_empty() {
        format!("{}  ·  {}", s.game, format_views(s.views))
    } else {
        format!("{}  ·  {}  ·  {}", s.game, s.owner, format_views(s.views))
    }
}

fn status_label(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    ui.label(egui::RichText::new(text).size(11.0).color(color));
}

fn script_badges(ui: &mut egui::Ui, s: &RemoteScript) {
    let acc = theme::accent(ui);
    if s.verified {
        status_label(ui, "Verified", egui::Color32::from_rgb(184, 232, 207));
    }
    if s.has_key {
        status_label(ui, "Key", egui::Color32::from_rgb(246, 227, 168));
    } else {
        status_label(ui, "No Key", egui::Color32::from_rgb(184, 232, 207));
    }
    if s.universal {
        status_label(ui, "Universal", acc.hover);
    }
    if s.patched {
        status_label(ui, "Patched", egui::Color32::from_rgb(255, 179, 180));
    }
}

fn cover_uv(img_size: egui::Vec2, rect_size: egui::Vec2) -> egui::Rect {
    if img_size.x <= 0.0 || img_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    let img_aspect = img_size.x / img_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if img_aspect > rect_aspect {
        let frac = rect_aspect / img_aspect;
        let pad = (1.0 - frac) * 0.5;
        egui::Rect::from_min_max(egui::pos2(pad, 0.0), egui::pos2(1.0 - pad, 1.0))
    } else {
        let frac = img_aspect / rect_aspect;
        let pad = (1.0 - frac) * 0.5;
        egui::Rect::from_min_max(egui::pos2(0.0, pad), egui::pos2(1.0, 1.0 - pad))
    }
}

fn paint_thumb(ui: &mut egui::Ui, rect: egui::Rect, tex: Option<&egui::TextureHandle>, _fallback: &str, _universal: bool) {
    let p = ui.painter();
    p.rect_filled(rect, theme::radius(6), egui::Color32::from_rgb(13, 13, 16));
    if let Some(t) = tex {
        let uv = cover_uv(t.size_vec2(), rect.size());
        p.image(t.id(), rect, uv, egui::Color32::WHITE);
    } else {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Image load failed",
            egui::FontId::proportional(12.0),
            DIM,
        );
    }
    p.rect_stroke(rect, theme::radius(6), egui::Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
}

impl ModernApp {
    pub(super) fn discover_list(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.lib.discover.poll(&ctx);
        if self.lib.discover.loading && self.lib.discover.items.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(18.0));
                    ui.label(egui::RichText::new("Loading scripts...").color(DIM));
                });
            });
            return;
        }
        if let Some(err) = self.lib.discover.error.clone() {
            if self.lib.discover.items.is_empty() {
                widgets::empty_state(ui, "Could not load scripts", &err);
                return;
            }
        }
        if self.lib.discover.items.is_empty() {
            widgets::empty_state(ui, "No scripts found", "Try another search or adjust Filters.");
            return;
        }
        let acc = theme::accent(ui);
        let avail_w = ui.available_width();
        let cols = ((avail_w / 250.0).floor() as usize).clamp(1, 5);
        let gap = 10.0;
        let card_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(170.0);
        let urls: Vec<String> = self.lib.discover.items.iter().map(|s| s.image_url.clone()).collect();
        for u in &urls {
            self.lib.discover.request_thumb(u);
        }

        let mut clicked = None;
        let mut load_more = false;
        let count = self.lib.discover.items.len();

        let scroll_out = egui::ScrollArea::vertical()
            .id_salt("lib_discover_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut i = 0;
                while i < count {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for col in 0..cols {
                            let idx = i + col;
                            if idx >= count {
                                break;
                            }
                            let s = &self.lib.discover.items[idx];
                            let selected = self.lib.discover.selected == Some(idx);
                            let fill = if selected { acc.muted } else { egui::Color32::from_rgb(20, 20, 24) };
                            let stroke = if selected {
                                egui::Stroke::new(1.0, acc.alpha(140))
                            } else {
                                egui::Stroke::new(1.0, BORDER)
                            };
                            let tex = self.lib.discover.thumbs.get(&s.image_url).and_then(|t| t.as_ref());
                            let frame = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(theme::radius(8))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width((card_w - 18.0).max(120.0));
                                    ui.vertical(|ui| {
                                        let thumb_w = ui.available_width();
                                        let (thumb_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(thumb_w, (thumb_w * 0.5625).clamp(80.0, 140.0)),
                                            egui::Sense::hover(),
                                        );
                                        paint_thumb(ui, thumb_rect, tex, &s.game, s.universal);
                                        ui.add_space(6.0);
                                        ui.add(egui::Label::new(egui::RichText::new(&s.title).color(TEXT).strong()).truncate());
                                        ui.label(egui::RichText::new(meta_line(s)).small().color(DIM));
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            script_badges(ui, s);
                                        });
                                    });
                                });
                            let resp = ui.interact(frame.response.rect, ui.scope_id().with(("disc_card", idx)), egui::Sense::click());
                            if resp.clicked() {
                                clicked = Some(idx);
                            }
                        }
                    });
                    ui.add_space(gap);
                    i += cols;
                }
                if self.lib.discover.loading {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0));
                        ui.label(egui::RichText::new("Loading more scripts...").small().color(DIM));
                    });
                } else if self.lib.discover.has_more {
                    if widgets::normal(ui, "Load more").clicked() {
                        load_more = true;
                    }
                }
            });

        if self.lib.discover.loading {
            ctx.request_repaint();
        }
        let near_bottom = scroll_out.content_size.y <= scroll_out.inner_rect.height() + 40.0
            || scroll_out.state.offset().y + scroll_out.inner_rect.height() >= scroll_out.content_size.y - 160.0;
        if near_bottom && !self.lib.discover.loading && self.lib.discover.has_more {
            load_more = true;
        }

        if let Some(i) = clicked {
            self.lib.discover.selected = Some(i);
            if let Some(item) = self.lib.discover.items.get(i).cloned() {
                if item.script.is_empty() || item.description.is_empty() {
                    self.lib.discover.request_detail(&self.settings, &item.id);
                }
            }
        }
        if load_more {
            self.lib.discover.fetch_more(&self.settings, self.lib.filter.search.clone());
        }
    }

    pub(super) fn discover_popup(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.lib.discover.selected else { return };
        let Some(s) = self.lib.discover.items.get(idx).cloned() else { return };
        self.lib.discover.request_thumb(&s.image_url);
        let detail_loading = self.lib.discover.detail_inflight.contains(&s.id);
        let mut close = false;
        let copied = self
            .lib
            .discover
            .copied_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("disc_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(165));
                if resp.clicked() {
                    close = true;
                }
            });

        let modal_max_h = (screen.height() - 48.0).clamp(280.0, 620.0);
        let modal_w = (screen.width() - 48.0).clamp(320.0, 560.0);

        egui::Area::new(egui::Id::unique("disc_modal_card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(theme::radius(12))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(modal_max_h);
                        let acc = theme::accent(ui);

                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&s.title).font(theme::head(16.0)).color(TEXT)).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icons::button(ui, Icon::Close, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(8.0);

                        let body_max_h = (modal_max_h - 110.0).max(160.0);
                        egui::ScrollArea::vertical()
                            .id_salt("disc_modal_body_scroll")
                            .max_height(body_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let tex = self.lib.discover.thumbs.get(&s.image_url).and_then(|t| t.as_ref());
                                let (thumb_rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 160.0), egui::Sense::hover());
                                paint_thumb(ui, thumb_rect, tex, &s.game, s.universal);
                                ui.add_space(10.0);

                                ui.label(egui::RichText::new(meta_line(&s)).small().color(DIM));
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    script_badges(ui, &s);
                                });

                                if !s.description.is_empty() {
                                    ui.add_space(8.0);
                                    ui.add(egui::Label::new(egui::RichText::new(&s.description).color(TEXT)).wrap());
                                } else if detail_loading {
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(13.0));
                                        ui.label(egui::RichText::new("Loading details...").small().color(DIM));
                                    });
                                }

                                ui.add_space(10.0);
                                let frame = egui::Frame::new()
                                    .fill(theme::EDITOR_BG)
                                    .stroke(egui::Stroke::new(1.0, BORDER))
                                    .corner_radius(theme::radius(8))
                                    .inner_margin(egui::Margin { left: 12, right: 42, top: 10, bottom: 10 })
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        egui::ScrollArea::vertical()
                                            .id_salt("disc_popup_code_scroll")
                                            .max_height(180.0)
                                            .auto_shrink([false, true])
                                            .show(ui, |ui| {
                                                if s.script.is_empty() {
                                                    if detail_loading {
                                                        ui.horizontal(|ui| {
                                                            ui.add(egui::Spinner::new().size(13.0));
                                                            ui.label(egui::RichText::new("Fetching script...").color(DIM));
                                                        });
                                                    } else {
                                                        ui.label(egui::RichText::new("(no inline script body)").color(DIM));
                                                    }
                                                } else {
                                                    let font = egui::FontId::monospace(self.settings.editor_font_size - 1.5);
                                                    ui.add(
                                                        egui::Label::new(syntax::highlight(&s.script, &font, acc.base))
                                                            .wrap_mode(egui::TextWrapMode::Wrap),
                                                    );
                                                }
                                            });
                                    });

                                let copy_rect = egui::Rect::from_min_size(
                                    egui::pos2(frame.response.rect.right() - 32.0, frame.response.rect.top() + 6.0),
                                    egui::vec2(26.0, 26.0),
                                );
                                let copy_resp = ui.interact(copy_rect, ui.scope_id().with("disc_copy_btn"), egui::Sense::click());
                                let copy_bg = if copy_resp.hovered() { theme::RAISED } else { theme::SURFACE };
                                let copy_fg = if copied { theme::OK } else if copy_resp.hovered() { TEXT } else { DIM };
                                ui.painter().rect_filled(copy_rect, theme::radius(6), copy_bg);
                                ui.painter().rect_stroke(copy_rect, theme::radius(6), egui::Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
                                icons::paint(ui.painter(), copy_rect.shrink(6.0), Icon::Copy, copy_fg);
                                if copy_resp.on_hover_text(if copied { "Copied" } else { "Copy script" }).clicked() {
                                    ctx.copy_text(s.script.clone());
                                    self.lib.discover.copied_at = Some(Instant::now());
                                }
                            });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, Some(Icon::Play), "Execute", Style::Primary).clicked() {
                                if !s.script.is_empty() {
                                    self.execute_source(&s.script, &s.title);
                                }
                            }
                            if widgets::normal(ui, "Open in Editor").clicked() {
                                self.new_tab();
                                let t = &mut self.tabs[self.active];
                                t.title = format!("{}.luau", sanitize_name(&s.title));
                                t.source = s.script.clone();
                                self.page = crate::modern::Page::Editor;
                                close = true;
                            }
                            if widgets::normal(ui, "Save to Library").clicked() {
                                let name = sanitize_name(&s.title);
                                let root = self.lib.root().to_path_buf();
                                let target = scripts::unique_path(&root, &format!("{name}.luau"));
                                let _ = std::fs::create_dir_all(&root);
                                match std::fs::write(&target, &s.script) {
                                    Ok(()) => {
                                        self.lib.mark_dirty();
                                        self.set_status(Kind::Ok, format!("Saved {}", target.file_name().unwrap_or_default().to_string_lossy()));
                                    }
                                    Err(e) => self.set_status(Kind::Err, format!("Save failed: {e}")),
                                }
                            }
                        });
                    });
            });

        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.lib.discover.selected = None;
        }
    }
}

fn sanitize_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() { "script".into() } else { trimmed.chars().take(60).collect() }
}
