// SPDX-License-Identifier: AGPL-3.0-or-later
use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use tungstenite::client::IntoClientRequest;
use tungstenite::http::Uri;
use tungstenite::{client_tls_with_config, Connector, Error, HandshakeError, Message};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);
const MAX_REDIRECTS: usize = 5;

type Socket = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

enum Handshake {
    Open(Socket),
    Redirect(String),
}

fn redirect_target(from: &Uri, location: &str) -> Result<String, String> {
    let secure = from.scheme_str() == Some("wss");
    let scheme = if secure { "wss" } else { "ws" };
    let location = location.split('#').next().unwrap_or_default();
    let refused = || format!("refused redirect to '{location}'");
    let target = if location.starts_with("//") {
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        let authority = from.authority().ok_or_else(refused)?;
        format!("{scheme}://{authority}{location}")
    } else {
        let (to, rest) = location.split_once("://").ok_or_else(refused)?;
        match to.to_ascii_lowercase().as_str() {
            "ws" | "http" => format!("ws://{rest}"),
            "wss" | "https" => format!("wss://{rest}"),
            _ => return Err(refused()),
        }
    };
    if secure && target.starts_with("ws://") {
        return Err(refused());
    }
    Ok(target)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Text(String),
    Binary(Vec<u8>),
    Closed,
}

enum Command {
    Send(Message),
    Close,
}

pub struct WsClient {
    cmd: Sender<Command>,
    events: Receiver<Event>,
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

impl WsClient {
    pub fn connect(url: &str) -> Result<Self, String> {
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            match Self::handshake(&url)? {
                Handshake::Open(ws) => return Self::start(ws),
                Handshake::Redirect(next) => url = next,
            }
        }
        Err(format!("handshake: more than {MAX_REDIRECTS} redirects"))
    }

    fn handshake(url: &str) -> Result<Handshake, String> {
        let request = url.into_client_request().map_err(|e| format!("bad url: {e}"))?;
        let uri = request.uri().clone();
        let secure = match uri.scheme_str() {
            Some("ws") => false,
            Some("wss") => true,
            _ => return Err("url must start with ws:// or wss://".into()),
        };
        let host = uri.host().ok_or("url has no host")?;
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });

        let addr = crate::functions::security::roblox_hosts::resolve(&format!("{host}:{port}"))
            .map_err(|e| format!("resolve {host}: {e}"))?
            .into_iter()
            .next()
            .ok_or_else(|| format!("resolve {host}: no address"))?;
        let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
            .map_err(|e| format!("connect {host}:{port}: {e}"))?;
        tcp.set_nodelay(true).ok();
        tcp.set_read_timeout(Some(CONNECT_TIMEOUT)).map_err(|e| e.to_string())?;

        let connector = if secure { Some(Connector::Rustls(tls_config()?)) } else { None };
        match client_tls_with_config(request, tcp, None, connector) {
            Ok((ws, _resp)) => Ok(Handshake::Open(ws)),
            Err(HandshakeError::Failure(Error::Http(resp))) if resp.status().is_redirection() => {
                let location = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| format!("handshake: HTTP {} without a location", resp.status()))?;
                redirect_target(&uri, location).map(Handshake::Redirect)
            }
            Err(e) => Err(format!("handshake: {e}")),
        }
    }

    fn start(mut ws: Socket) -> Result<Self, String> {
        ws.get_mut()
            .get_ref_tcp()
            .set_read_timeout(Some(POLL))
            .map_err(|e| e.to_string())?;

        let (cmd, cmd_rx) = mpsc::channel();
        let (ev_tx, events) = mpsc::channel();
        std::thread::spawn(move || {
            run(ws, cmd_rx, &ev_tx);
            let _ = ev_tx.send(Event::Closed);
        });
        Ok(Self { cmd, events })
    }

    pub fn send_text(&self, text: &str) -> Result<(), String> {
        self.send(Message::text(text))
    }

    pub fn send_binary(&self, data: &[u8]) -> Result<(), String> {
        self.send(Message::binary(data.to_vec()))
    }

    fn send(&self, m: Message) -> Result<(), String> {
        self.cmd.send(Command::Send(m)).map_err(|_| "connection closed".to_string())
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    pub fn close(&self) {
        let _ = self.cmd.send(Command::Close);
    }
}

impl Drop for WsClient {
    fn drop(&mut self) {
        self.close();
    }
}

trait TcpAccess {
    fn get_ref_tcp(&self) -> &TcpStream;
}

impl TcpAccess for tungstenite::stream::MaybeTlsStream<TcpStream> {
    fn get_ref_tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            Self::Rustls(s) => &s.sock,
            #[allow(unreachable_patterns)]
            _ => unreachable!("unsupported stream flavour"),
        }
    }
}

fn run(
    mut ws: tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    cmds: Receiver<Command>,
    events: &Sender<Event>,
) {
    loop {
        loop {
            match cmds.try_recv() {
                Ok(Command::Send(m)) => {
                    if ws.send(m).is_err() {
                        return;
                    }
                }
                Ok(Command::Close) | Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    while ws.read().is_ok() {}
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                if events.send(Event::Text(t.to_string())).is_err() {
                    return;
                }
            }
            Ok(Message::Binary(b)) => {
                if events.send(Event::Binary(b.to_vec())).is_err() {
                    return;
                }
            }
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn echo_roundtrip_and_close() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            while let Ok(m) = ws.read() {
                if m.is_close() {
                    break;
                }
                if m.is_text() || m.is_binary() {
                    ws.send(m).unwrap();
                }
            }
        });

        let c = WsClient::connect(&format!("ws://127.0.0.1:{port}")).unwrap();
        c.send_text("hello").unwrap();
        c.send_binary(&[1, 2, 3]).unwrap();
        let t = Duration::from_secs(5);
        assert_eq!(c.recv_timeout(t), Some(Event::Text("hello".into())));
        assert_eq!(c.recv_timeout(t), Some(Event::Binary(vec![1, 2, 3])));
        c.close();
        assert_eq!(c.recv_timeout(t), Some(Event::Closed));
        server.join().unwrap();
    }

    #[test]
    fn follows_redirect() {
        use std::io::{Read, Write};
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let front = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = target.local_addr().unwrap().port();
        let port = front.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = front.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            write!(s, "HTTP/1.1 301 Moved Permanently\r\nLocation: http://127.0.0.1:{to}/raw\r\nContent-Length: 0\r\n\r\n").unwrap();
            let (s, _) = target.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            ws.send(Message::text("hi")).unwrap();
        });
        let c = WsClient::connect(&format!("ws://127.0.0.1:{port}/raw")).unwrap();
        assert_eq!(c.recv_timeout(Duration::from_secs(5)), Some(Event::Text("hi".into())));
        server.join().unwrap();
    }

    #[test]
    fn validates_redirect_target() {
        let ws: Uri = "ws://a.example/x".parse().unwrap();
        let wss: Uri = "wss://a.example/x".parse().unwrap();
        assert_eq!(redirect_target(&ws, "https://b.example/raw").unwrap(), "wss://b.example/raw");
        assert_eq!(redirect_target(&wss, "/y").unwrap(), "wss://a.example/y");
        assert!(redirect_target(&wss, "http://b.example/").is_err());
        assert!(redirect_target(&ws, "ftp://b.example/").is_err());
    }

    #[test]
    fn rejects_bad_scheme() {
        assert!(WsClient::connect("http://example.com").is_err());
    }
}
