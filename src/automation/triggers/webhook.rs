//! A local wake-up signal. The workflow cannot see request headers or body.
//! No socket operation waits, no per-client threads, no unbounded read buffers.
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const MAX_CLIENTS: usize = 4;
const HEADER_BYTES: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(5);
const COOLDOWN: Duration = Duration::from_secs(2);

pub(super) struct Server {
    socket: TcpListener,
    host: String,
    digest: [u8; 32],
    clients: Vec<Client>,
    next: Instant,
}

struct Client {
    socket: TcpStream,
    deadline: Instant,
    header: Zeroizing<[u8; HEADER_BYTES]>,
    used: usize,
}

impl Server {
    pub(super) fn bind(port: u16, secret: &str) -> Result<Self> {
        ensure!(
            (16..=256).contains(&secret.len()) && secret.bytes().all(|b| b.is_ascii_graphic()),
            "Use a dedicated 16–256 character webhook token without spaces or non-ASCII characters."
        );
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .context("Could not bind loopback webhook. Check the port is free.")?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            host: socket.local_addr()?.to_string(),
            socket,
            digest: Sha256::digest(secret).into(),
            clients: Vec::with_capacity(MAX_CLIENTS),
            next: Instant::now(),
        })
    }

    pub(super) fn poll(&mut self, accept: bool) -> Result<bool> {
        let now = Instant::now();
        for _ in self.clients.len()..MAX_CLIENTS {
            match self.socket.accept() {
                Ok((socket, peer)) if peer.ip().is_loopback() => {
                    socket.set_nonblocking(true)?;
                    self.clients.push(Client {
                        socket,
                        deadline: now + DEADLINE,
                        header: Zeroizing::new([0; HEADER_BYTES]),
                        used: 0,
                    });
                }
                Ok(_) => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::ConnectionAborted | ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
        }
        let mut fire = false;
        self.clients.retain_mut(|client| {
            if now >= client.deadline {
                return false;
            }
            match client.socket.read(&mut client.header[client.used..]) {
                Ok(0) => return false,
                Ok(n) => client.used += n,
                Err(error) => return error.kind() == ErrorKind::WouldBlock,
            }
            let bytes = &client.header[..client.used];
            if bytes.len() < HEADER_BYTES && !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                return true;
            }
            let status = if !authorized(bytes, &self.host, &self.digest) {
                "403 Forbidden"
            } else if !accept || now < self.next {
                "429 Too Many Requests"
            } else {
                fire = true;
                self.next = now + COOLDOWN;
                "202 Accepted"
            };
            let _ = client.socket.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            );
            false
        });
        Ok(fire)
    }
}

fn authorized(bytes: &[u8], host: &str, digest: &[u8; 32]) -> bool {
    let Some(header) = std::str::from_utf8(bytes)
        .ok()
        .and_then(|h| h.strip_suffix("\r\n\r\n"))
    else {
        return false;
    };
    let mut lines = header.split("\r\n");
    // Keep existing local integrations working under the same authorization.
    if !matches!(
        lines.next(),
        Some("POST /looseleaf HTTP/1.1" | "POST /aero HTTP/1.1")
    ) {
        return false;
    }
    let (mut has_host, mut has_length, mut token) = (false, false, None);
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            return false;
        };
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !value.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        {
            return false;
        }
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "host" if !has_host && value == host => has_host = true,
            "content-length" if !has_length && value == "0" => has_length = true,
            "authorization" if token.is_none() => {
                let Some(secret) = value.strip_prefix("Bearer ") else {
                    return false;
                };
                token = Some(secret);
            }
            "authorization" | "host" | "content-length" | "transfer-encoding" | "origin"
            | "expect" => return false,
            _ => {}
        }
    }
    has_host && token.is_some_and(|s| bool::from(Sha256::digest(s).as_slice().ct_eq(digest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "fixture-use-only-123";

    fn request(host: &str) -> String {
        format!(
            "POST /looseleaf HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: 0\r\n\r\n"
        )
    }

    #[test]
    fn only_exact_authenticated_signals_are_accepted() {
        let host = "127.0.0.1:9110";
        let digest = Sha256::digest(TOKEN).into();
        let good = request(host);
        assert!(authorized(good.as_bytes(), host, &digest));
        let legacy = good.replace("/looseleaf", "/aero");
        assert!(authorized(legacy.as_bytes(), host, &digest));
        for bad in [
            legacy.replace(TOKEN, "invalid"),
            legacy.replace("/aero", "/aero?secret=foo"),
            good.replace(TOKEN, "invalid"),
            good.replace(host, "attacker"),
            good.replace("POST", "GET"),
            good.replace("/looseleaf", "/looseleaf?secret=foo"),
            good.replace("Length: 0", "Length: 1"),
            good.replace("Host:", "Origin: http://example.test\r\nHost:"),
            good.replace("Host:", "Transfer-Encoding: chunked\r\nHost:"),
            good.replace("Host:", "Authorization: Bearer wrong\r\nHost:"),
            format!("{good}payload"),
            format!("{good}{good}"),
        ] {
            assert!(!authorized(bad.as_bytes(), host, &digest));
        }
    }

    #[test]
    fn loopback_discards_partial_clients_and_limits_replays() {
        let mut server = Server::bind(0, TOKEN).unwrap();
        let address = server.socket.local_addr().unwrap();
        assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
        let mut partial = TcpStream::connect(address).unwrap();
        partial.write_all(b"POST").unwrap();
        assert!(!server.poll(true).unwrap());
        assert_eq!(server.clients.len(), 1);
        server.clients[0].deadline = Instant::now();
        assert!(!server.poll(true).unwrap());
        assert!(server.clients.is_empty());

        let good = request(&server.host);
        for (msg, accept, code) in [
            (good.replace(TOKEN, "incorrect"), true, 403),
            (good.clone(), false, 429),
            (good.clone(), true, 202),
            (good, true, 429),
        ] {
            let mut socket = TcpStream::connect(address).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket.write_all(msg.as_bytes()).unwrap();
            assert_eq!(server.poll(accept).unwrap(), code == 202);
            let mut response = String::new();
            socket.read_to_string(&mut response).unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {code} ")));
            assert!(!response.contains(TOKEN));
        }
        drop(server);
        assert!(TcpStream::connect(address).is_err());
    }
}
