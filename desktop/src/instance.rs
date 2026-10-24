//! Single instance: the running UI server records its port and session token
//! in the data folder, so starting Couchlab again reopens the browser on the
//! running instance instead of starting a second server.
//!
//! The file is only as private as the data folder itself, which already holds
//! the change journals; anyone who can read it can already use adb directly.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FILE: &str = "instance.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

impl Instance {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/#token={}", self.port, self.token)
    }
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

pub fn record(data_dir: &Path, port: u16, token: &str) -> std::io::Result<()> {
    let inst = Instance { port, token: token.to_string(), pid: std::process::id() };
    let p = path(data_dir);
    crate::store::write_json_atomic(&p, &inst)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Removes the record if it still belongs to this process.
pub fn clear(data_dir: &Path) {
    let p = path(data_dir);
    if read(data_dir).is_some_and(|i| i.pid == std::process::id()) {
        let _ = std::fs::remove_file(p);
    }
}

fn read(data_dir: &Path) -> Option<Instance> {
    serde_json::from_slice(&std::fs::read(path(data_dir)).ok()?).ok()
}

/// The recorded instance, if it is alive and answers with its token.
/// A stale record (crash, reboot) is ignored and later overwritten.
pub fn running(data_dir: &Path) -> Option<Instance> {
    let inst = read(data_dir)?;
    if inst.token.is_empty() || !inst.token.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    probe(&inst).then_some(inst)
}

fn probe(inst: &Instance) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], inst.port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(800)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let req = format!(
        "GET /api/ping HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Couchlab-Token: {}\r\nConnection: close\r\n\r\n",
        inst.port, inst.token
    );
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 512];
    let mut got = Vec::new();
    while let Ok(n) = s.read(&mut buf) {
        if n == 0 || got.len() > 4096 {
            break;
        }
        got.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&got);
    text.starts_with("HTTP/1.1 200") && text.contains("couchlab")
}
