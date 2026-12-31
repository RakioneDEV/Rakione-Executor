// SPDX-License-Identifier: AGPL-3.0-or-later
use std::io;
use std::net::{SocketAddr, ToSocketAddrs};

const ALLOWED: &str = "setup.roblox.com";

pub const BLOCKED: &str = "Rakione blocks requests to Roblox addresses";
pub const REPLY: &str = "Nice try.";

pub fn told(error: &str) -> &str {
    if error.contains(BLOCKED) { REPLY } else { error }
}

pub fn blocked(host: &str) -> bool {
    let host = host.trim();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name != ALLOWED && (name == "roblox.com" || name.ends_with(".roblox.com"))
}

pub fn resolve(netloc: &str) -> io::Result<Vec<SocketAddr>> {
    if blocked(netloc) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, BLOCKED));
    }
    netloc.to_socket_addrs().map(Iterator::collect)
}

#[cfg(test)]
mod tests {
    use super::{blocked, resolve, told, REPLY};

    #[test]
    fn blocks_roblox() {
        for host in ["roblox.com", "economy.roblox.com:443", "ECONOMY.Roblox.com", "www.roblox.com.", "a.b.roblox.com.:80", "x.setup.roblox.com"] {
            assert!(blocked(host), "{host}");
        }
        let error = resolve("economy.roblox.com:443").unwrap_err().to_string();
        assert_eq!(told(&format!("Dns Failed: {error}")), REPLY);
        assert_eq!(told("timed out"), "timed out");
    }

    #[test]
    fn leaves_others_alone() {
        for host in ["setup.roblox.com:443", "notroblox.com", "roblox.com.example.org", "eu1-roblox-auth.luarmor.net:443", "127.0.0.1:80", "[::1]:80"] {
            assert!(!blocked(host), "{host}");
        }
        assert!(resolve("127.0.0.1:80").is_ok());
    }
}
