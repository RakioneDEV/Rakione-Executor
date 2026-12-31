// SPDX-License-Identifier: AGPL-3.0-or-later
const WORDS: &[&str] = &[
    "and", "break", "continue", "do", "else", "elseif", "end", "false", "for", "function", "if",
    "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    "assert", "error", "getmetatable", "ipairs", "next", "pairs", "pcall", "print", "rawequal",
    "rawget", "rawset", "require", "select", "setmetatable", "tonumber", "tostring", "type",
    "typeof", "unpack", "warn", "xpcall", "coroutine", "string", "table", "math", "os", "buffer",
    "bit32", "utf8", "task", "wait", "spawn", "delay", "tick", "time",
    "game", "workspace", "script", "Instance", "Vector3", "Vector2", "CFrame", "Color3", "UDim2",
    "UDim", "Enum", "Ray", "TweenInfo", "BrickColor", "Players", "ReplicatedStorage",
    "ServerStorage", "ServerScriptService", "StarterGui", "StarterPack", "StarterPlayer",
    "Lighting", "RunService", "UserInputService", "TweenService", "HttpService", "CoreGui",
    "TeleportService", "MarketplaceService", "SoundService", "Debris", "CollectionService",
    "ContextActionService", "GuiService", "TextService", "LocalPlayer", "Character", "Humanoid",
    "HumanoidRootPart", "GetService", "FindFirstChild", "FindFirstChildOfClass",
    "FindFirstChildWhichIsA", "WaitForChild", "GetChildren", "GetDescendants", "IsA", "Clone",
    "Destroy", "Connect", "Once", "Disconnect", "FireServer", "InvokeServer", "OnClientEvent",
    "Heartbeat", "RenderStepped", "Stepped", "CurrentCamera", "Position", "Orientation",
    "Parent", "Name", "ClassName", "Humanoid", "WalkSpeed", "JumpPower", "Health", "MoveTo",
];

const MAX_ITEMS: usize = 8;

pub fn word_before(text: &str, caret: usize) -> (usize, String) {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }
    (start, chars[start..caret].iter().collect())
}

pub fn candidates(prefix: &str, document: &str) -> Vec<String> {
    if prefix.is_empty() || prefix.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    let lower = prefix.to_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(u8, usize, String)> = Vec::new();
    let mut consider = |w: &str, rank: u8| {
        if w == prefix || !w.to_lowercase().starts_with(&lower) || !seen.insert(w.to_string()) {
            return;
        }
        let exact_case = if w.starts_with(prefix) { 0 } else { 1 };
        out.push((rank * 2 + exact_case, w.len(), w.to_string()));
    };
    for w in WORDS {
        consider(w, 0);
    }
    let mut cur = String::new();
    for ch in document.chars().chain(std::iter::once(' ')) {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur.len() >= 4 && !cur.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                consider(&cur, 1);
            }
            cur.clear();
        }
    }
    out.sort();
    out.into_iter().take(MAX_ITEMS).map(|(_, _, w)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_before_finds_prefix() {
        assert_eq!(word_before("local fooBar", 12), (6, "fooBar".to_string()));
        assert_eq!(word_before("a.b", 2), (2, String::new()));
        assert_eq!(word_before("abc", 99), (0, "abc".to_string()));
    }

    #[test]
    fn candidates_include_services_and_document_words() {
        let c = candidates("Run", "local RunnerState = 1");
        assert_eq!(c[0], "RunService");
        assert!(c.contains(&"RunnerState".to_string()));
    }

    #[test]
    fn candidates_exclude_exact_and_numbers() {
        assert!(!candidates("print", "").contains(&"print".to_string()));
        assert!(candidates("1a", "").is_empty());
        assert!(candidates("", "abc").is_empty());
    }

    #[test]
    fn candidates_are_capped_and_case_insensitive() {
        assert!(candidates("g", "").len() <= MAX_ITEMS);
        assert!(candidates("hum", "").contains(&"Humanoid".to_string()));
    }
}
