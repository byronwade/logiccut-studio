//! Private length-delimited bridge between our stdio worker and the open editor.
//! The MCP transport is stdio. This socket has no HTTP, browser or remote API.
//! A random capability is protected at rest and never appears in MCP messages.
use super::*;
use ring::hmac;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const MAX_REQUEST: usize = 64 * 1024;
pub(super) const MAX_REPLY: usize = 192 * 1024;
pub(super) const OFFLINE: &str =
    "Open Connected apps in the same desktop installation and start a session.";
const FAILED: &str = "The local connection ended. Check Connected apps before trying again.";
const UNAVAILABLE: &str =
    "Studio could not prepare a private connection. Check the local project folder.";
const TIMEOUT: Duration = Duration::from_secs(3);
pub(super) type LinkResult<T> = std::result::Result<T, &'static str>;
const FILE: &str = ".connected-apps";

#[derive(Serialize, Deserialize)]
struct Locator {
    port: u16,
    key: [u8; 32],
}
impl Locator {
    fn address(&self) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port))
    }
    fn read(path: &Path) -> LinkResult<Self> {
        let meta = fs::symlink_metadata(path).map_err(|_| OFFLINE)?;
        if !meta.is_file() || meta.len() > 4096 {
            return Err(OFFLINE);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(OFFLINE);
            }
        }
        let protected = fs::read_to_string(path).map_err(|_| OFFLINE)?;
        #[cfg(windows)]
        let protected = crate::phase6::unprotect(&protected).map_err(|_| OFFLINE)?;
        serde_json::from_str(&protected).map_err(|_| OFFLINE)
    }
    fn publish(&self, path: &Path) -> LinkResult<()> {
        let data = serde_json::to_string(self).map_err(|_| UNAVAILABLE)?;
        #[cfg(windows)]
        let data = crate::phase6::protect(&data).map_err(|_| UNAVAILABLE)?;
        let mut opts = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let mut out = opts
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| UNAVAILABLE)?;
        let result = out.write_all(data.as_bytes()).and_then(|_| out.sync_all());
        drop(out);
        if result.and_then(|_| fs::rename(&tmp, path)).is_err() {
            let _ = fs::remove_file(tmp);
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

pub(super) struct Endpoint {
    listener: TcpListener,
    locator: Locator,
    path: PathBuf,
}
impl Endpoint {
    pub(super) fn create(dir: &Path) -> LinkResult<Self> {
        fs::create_dir_all(dir).map_err(|_| UNAVAILABLE)?;
        let path = dir.join(FILE);
        if let Ok(prior) = Locator::read(&path) {
            if TcpStream::connect_timeout(&prior.address(), Duration::from_millis(90)).is_ok() {
                return Err(
                    "Another Studio window is already offering a connection. Disconnect it first.",
                );
            }
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| UNAVAILABLE)?;
        listener.set_nonblocking(true).map_err(|_| UNAVAILABLE)?;
        let port = listener.local_addr().map_err(|_| UNAVAILABLE)?.port();
        let mut key = [0_u8; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut key)
            .map_err(|_| UNAVAILABLE)?;
        let locator = Locator { port, key };
        locator.publish(&path)?;
        Ok(Self {
            path,
            listener,
            locator,
        })
    }
    pub(super) fn accept(&self) -> Option<TcpStream> {
        let (mut stream, addr) = self.listener.accept().ok()?;
        if !addr.ip().is_loopback() {
            return None;
        }
        configure(&stream).ok()?;
        // Mutual proof first. A stale rendezvous file cannot cause an honest
        // client to send project edits to a different listener on a reused port.
        let challenge = Uuid::new_v4();
        stream.write_all(challenge.as_bytes()).ok()?;
        let mut response = [0u8; 48];
        stream.read_exact(&mut response).ok()?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.locator.key);
        let body = [challenge.as_bytes().as_slice(), &response[..16]].concat();
        hmac::verify(
            &key,
            &[b"client:".as_slice(), &body].concat(),
            &response[16..],
        )
        .ok()?;
        stream
            .write_all(hmac::sign(&key, &[b"studio:".as_slice(), &body].concat()).as_ref())
            .ok()?;
        Some(stream)
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        if Locator::read(&self.path)
            .is_ok_and(|v| v.port == self.locator.port && v.key == self.locator.key)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn configure(s: &TcpStream) -> LinkResult<()> {
    s.set_nonblocking(false).map_err(|_| FAILED)?;
    s.set_nodelay(true).map_err(|_| FAILED)?;
    s.set_write_timeout(Some(TIMEOUT)).map_err(|_| FAILED)?;
    s.set_read_timeout(Some(TIMEOUT)).map_err(|_| FAILED)?;
    Ok(())
}
pub(super) fn connect(dir: &Path) -> LinkResult<TcpStream> {
    let loc = Locator::read(&dir.join(FILE))?;
    let mut stream = TcpStream::connect_timeout(&loc.address(), Duration::from_millis(350))
        .map_err(|_| OFFLINE)?;
    configure(&stream)?;
    let mut challenge = [0u8; 16];
    stream.read_exact(&mut challenge).map_err(|_| OFFLINE)?;
    let nonce = Uuid::new_v4();
    let body = [challenge.as_slice(), nonce.as_bytes()].concat();
    let key = hmac::Key::new(hmac::HMAC_SHA256, &loc.key);
    let response = hmac::sign(&key, &[b"client:".as_slice(), &body].concat());
    stream
        .write_all(&[nonce.as_bytes().as_slice(), response.as_ref()].concat())
        .map_err(|_| OFFLINE)?;
    let mut proof = [0u8; 32];
    stream.read_exact(&mut proof).map_err(|_| OFFLINE)?;
    hmac::verify(&key, &[b"studio:".as_slice(), &body].concat(), &proof).map_err(|_| OFFLINE)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(65)))
        .map_err(|_| FAILED)?;
    Ok(stream)
}
pub(super) fn send(s: &mut TcpStream, v: &Value, limit: usize) -> LinkResult<()> {
    let payload = serde_json::to_vec(v).map_err(|_| FAILED)?;
    if payload.len() > limit {
        return Err("The request is too large. Split it into smaller changes.");
    }
    let len = (payload.len() as u32).to_be_bytes();
    s.write_all(&len)
        .and_then(|_| s.write_all(&payload))
        .map_err(|_| FAILED)
}
pub(super) fn read(s: &mut TcpStream, limit: usize) -> LinkResult<Value> {
    let mut len = [0_u8; 4];
    s.read_exact(&mut len).map_err(|_| FAILED)?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > limit {
        return Err(FAILED);
    }
    let mut bytes = vec![0; len];
    s.read_exact(&mut bytes).map_err(|_| FAILED)?;
    serde_json::from_slice(&bytes).map_err(|_| FAILED)
}
pub(super) fn readable(s: &TcpStream, delay: Duration) -> LinkResult<bool> {
    s.set_read_timeout(Some(delay)).map_err(|_| FAILED)?;
    let peek = s.peek(&mut [0]);
    s.set_read_timeout(Some(TIMEOUT)).map_err(|_| FAILED)?;
    match peek {
        Ok(0) => Err(FAILED),
        Ok(_) => Ok(true),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            Ok(false)
        }
        Err(_) => Err(FAILED),
    }
}
