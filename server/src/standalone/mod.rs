//! Pieces only the standalone program uses (not the copy embedded in the app).

pub mod mcp;
pub mod peer;
pub mod update;
#[cfg(windows)]
pub mod windows;

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set when the updater installed a new version; the main loop restarts into it.
pub static UPDATED: AtomicBool = AtomicBool::new(false);

/// Wait until the owner asks for a restart (settings, restore) or an update
/// was installed. Checks once a second.
pub fn wait_for_restart() {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if tallystone_server::take_restart() || UPDATED.load(Ordering::SeqCst) {
            return;
        }
    }
}

/// Start this program again with the same arguments (the new version after an update).
pub fn reexec(args: &[String]) -> ! {
    let exe = std::env::current_exe().expect("own path");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = std::process::Command::new(&exe).args(args).exec();
        eprintln!("Couldn't restart: {e}");
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        match std::process::Command::new(&exe).args(args).spawn() {
            Ok(_) => std::process::exit(0),
            Err(e) => {
                eprintln!("Couldn't restart: {e}");
                std::process::exit(1);
            }
        }
    }
}

/// This network's public IP, asked from api.ipify.org over plain HTTP (it only
/// sees the address the request comes from). None if offline or blocked.
pub fn public_ip() -> Option<IpAddr> {
    let addr = ("api.ipify.org", 80).to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    s.write_all(b"GET / HTTP/1.1\r\nHost: api.ipify.org\r\nUser-Agent: tallystone-server\r\nConnection: close\r\n\r\n").ok()?;
    let mut buf = String::new();
    s.take(4096).read_to_string(&mut buf).ok()?;
    let (head, body) = buf.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    body.trim().parse().ok()
}

/// The ways people can reach this server.
#[derive(Clone, Default)]
pub struct Links {
    /// `tallystone://<id>`: works from anywhere, no port forwarding.
    pub peer: Option<String>,
    /// The configured public URL, or `http://<public ip>:<port>`.
    pub web: Option<String>,
    /// True when `web` came from the IP lookup (needs the port forwarded).
    pub web_needs_forwarding: bool,
    /// Always works on this computer.
    pub local: String,
}

impl Links {
    pub fn join(&self, code: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Some(p) = &self.peer {
            out.push(("From anywhere (no port forwarding needed)".to_string(), format!("{p}/join/{code}")));
        }
        // A looked-up `http://<public ip>` link sends invite codes and tokens in plain
        // text; when the encrypted peer link works, don't hand it out.
        let web = self.web.as_ref().filter(|_| !(self.web_needs_forwarding && self.peer.is_some()));
        if let Some(w) = web {
            let label = if self.web_needs_forwarding {
                "Web link (only works if the port is forwarded on your router)"
            } else {
                "Web link"
            };
            out.push((label.to_string(), format!("{w}/join/{code}")));
        }
        if out.is_empty() {
            out.push(("On this computer".to_string(), format!("{}/join/{code}", self.local)));
        }
        out
    }

    /// The link to hand out first: the peer link if there is one.
    #[cfg(windows)]
    pub fn best(&self, code: &str) -> String {
        self.join(code).into_iter().next().map(|(_, l)| l).unwrap_or_default()
    }
}

pub fn build_links(peer_id: Option<&str>, public_url: Option<&str>, port: u16, lookup_ip: bool) -> Links {
    let (web, web_needs_forwarding) = match public_url.map(|u| u.trim().trim_end_matches('/')).filter(|u| !u.is_empty()) {
        Some(u) => (Some(u.to_string()), false),
        None if lookup_ip => match public_ip() {
            Some(ip) if ip.is_ipv6() => (Some(format!("http://[{ip}]:{port}")), true),
            Some(ip) => (Some(format!("http://{ip}:{port}")), true),
            None => (None, false),
        },
        None => (None, false),
    };
    Links { peer: peer_id.map(|id| format!("tallystone://{id}")), web, web_needs_forwarding, local: format!("http://localhost:{port}") }
}
