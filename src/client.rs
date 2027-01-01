use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::{
    net::TcpStream,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Client {
    pub addr: String,
    pub token: String,
    #[cfg(test)]
    pub trust: Option<Arc<ClientConfig>>,
}
const MAX: usize = 12 * 1024 * 1024;
type Secure = StreamOwned<ClientConnection, TcpStream>;

// Retry only the connection setup. Once the RPC body is written, the server
// may already have processed a login or created an account.
fn retry_connection<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for delay in [200, 600] {
        match open() {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
                ) =>
            {
                std::thread::sleep(Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    open()
}

pub(crate) trait Tunnel: Read + Write + Send {
    fn socket(&self) -> &TcpStream;
}
impl Tunnel for Secure {
    fn socket(&self) -> &TcpStream {
        &self.sock
    }
}
impl Tunnel for TcpStream {
    fn socket(&self) -> &TcpStream {
        self
    }
}

fn tls_config() -> io::Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config.clone());
    }
    let config = make_config(std::env::var_os("DUSKLINK_CA_FILE").map(Into::into))?;
    Ok(CONFIG.get_or_init(|| config).clone())
}
pub(crate) fn make_config(extra: Option<std::path::PathBuf>) -> io::Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(path) = extra {
        let mut count = 0;
        for cert in CertificateDer::pem_file_iter(path).map_err(io::Error::other)? {
            roots
                .add(cert.map_err(io::Error::other)?)
                .map_err(io::Error::other)?;
            count += 1;
        }
        if count == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    #[allow(
        deprecated,
        reason = "Use the ring provider on MSVC builds without a CMake dependency"
    )]
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::new(config))
}
impl Client {
    pub fn secure(&self) -> bool {
        self.addr.starts_with("tls://")
    }
    fn tls(&self, action: u8) -> io::Result<Secure> {
        let addr = self
            .addr
            .strip_prefix("tls://")
            .ok_or(io::ErrorKind::InvalidInput)?;
        let (host, _) = addr.rsplit_once(':').ok_or(io::ErrorKind::InvalidInput)?;
        let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned())
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        #[cfg(test)]
        let config = match self.trust.clone() {
            Some(config) => config,
            None => tls_config()?,
        };
        #[cfg(not(test))]
        let config = tls_config()?;
        let conn = ClientConnection::new(config, name).map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(conn, crate::room::connect(addr)?);
        crate::room::header(&mut stream, action)?;
        Ok(stream)
    }
    pub(crate) fn stream(&self, action: u8) -> io::Result<Box<dyn Tunnel>> {
        if self.secure() {
            // Call relays already handle reconnection in the signaling loop.
            let stream = if action == dusklink_server::protocol::COMPONENT {
                retry_connection(|| self.tls(action))?
            } else {
                self.tls(action)?
            };
            Ok(Box::new(stream))
        } else {
            Ok(Box::new(crate::room::handshake(&self.addr, action)?))
        }
    }
    pub(crate) fn component(
        &self,
        id: u8,
        wait: Duration,
    ) -> Result<(u32, Box<dyn Tunnel>), String> {
        if self.addr.is_empty() {
            return Err("请先连接 Dusklink 服务器".into());
        }
        let mut stream = self
            .stream(dusklink_server::protocol::COMPONENT)
            .map_err(|e| self.connection_error(&e))?;
        stream
            .socket()
            .set_read_timeout(Some(wait))
            .map_err(|_| "无法设置下载超时")?;
        let mut header = [0; 4];
        stream
            .write_all(&[id])
            .and_then(|_| stream.flush())
            .and_then(|_| stream.read_exact(&mut header))
            .map_err(|e| match e.kind() {
                io::ErrorKind::UnexpectedEof
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::BrokenPipe => "服务器未响应下载请求，请确认已升级 Dusklink 服务端",
                _ => "服务器准备文件超时或连接中断，请重试",
            })?;
        stream
            .socket()
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|_| "无法设置下载超时")?;
        Ok((u32::from_be_bytes(header), stream))
    }
    pub fn tunnel(&self, action: u8, ticket: &str) -> io::Result<Box<dyn Tunnel>> {
        if ticket.len() != 32 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut stream = self.stream(action)?;
        stream.write_all(ticket.as_bytes())?;
        stream.flush()?;
        let mut ack = [0];
        stream.read_exact(&mut ack)?;
        if ack[0] != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        stream
            .socket()
            .set_read_timeout(Some(Duration::from_secs(12)))?;
        Ok(stream)
    }

    pub(crate) fn request(&self, req: Value) -> io::Result<Value> {
        self.timed_request(req).map(|(reply, _)| reply)
    }
    fn timed_request(&self, mut req: Value) -> io::Result<(Value, Duration)> {
        req["token"] = json!(self.token);
        let bytes = serde_json::to_vec(&req)?;
        if bytes.len() > MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let retry = req["op"] == "send" && req["nonce"].is_string();
        // Each desktop refresh opens several short-lived connections.
        let retry_setup = matches!(
            req["op"].as_str(),
            Some(
                "hello"
                    | "login"
                    | "register"
                    | "friends"
                    | "servers"
                    | "channels"
                    | "members"
                    | "messages"
                    | "avatars"
                    | "mark_read"
            )
        );
        // A stalled signaling request must leave time to retry before the
        // server expires this call. Keep the longer timeout for other RPCs.
        let timeout = match req["op"].as_str() {
            Some("rtc_poll" | "rtc_signal" | "rtc_leave") => crate::room::TIMEOUT,
            _ => Duration::from_secs(12),
        };
        drop(req);
        let result = self.transmit(&bytes, timeout, retry_setup);
        if retry
            && result.as_ref().is_err_and(|e| {
                matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                )
            })
        {
            return self.transmit(&bytes, timeout, retry_setup);
        }
        result
    }
    fn transmit(
        &self,
        bytes: &[u8],
        timeout: Duration,
        retry_setup: bool,
    ) -> io::Result<(Value, Duration)> {
        if self.secure() {
            let stream = if retry_setup {
                retry_connection(|| self.tls(3))?
            } else {
                self.tls(3)?
            };
            stream.sock.set_read_timeout(Some(timeout))?;
            Self::exchange(stream, bytes)
        } else {
            let stream = crate::room::handshake(&self.addr, 3)?;
            stream.set_read_timeout(Some(timeout))?;
            Self::exchange(stream, bytes)
        }
    }
    fn exchange(mut stream: impl Read + Write, bytes: &[u8]) -> io::Result<(Value, Duration)> {
        // Time a single request through the response header, excluding connection
        // setup, TLS negotiation, bulk downloads and JSON parsing.
        let started = Instant::now();
        stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
        stream.write_all(bytes)?;
        stream.flush()?;
        let mut header = [0; 4];
        stream.read_exact(&mut header)?;
        let latency = started.elapsed();
        let size = u32::from_be_bytes(header) as usize;
        if size == 0 || size > MAX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = vec![0; size];
        stream.read_exact(&mut data)?;
        Ok((serde_json::from_slice(&data)?, latency))
    }
    pub(crate) fn connection_error(&self, e: &io::Error) -> String {
        match e.kind() {
            io::ErrorKind::ConnectionReset => {
                format!("连接被重置，请稍后重试。若持续出现，请检查网络和服务端 ({e})")
            }
            _ if self.secure() => format!("TLS 连接失败，请检查地址、证书和服务端 ({e})"),
            io::ErrorKind::InvalidInput => "请使用 IP:端口 或 域名:端口 格式".to_owned(),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
                "服务端版本不兼容，请使用 Dusklink 1.0".to_owned()
            }
            _ => format!("连接失败，请检查服务端与网络 ({})", e.kind()),
        }
    }
    pub fn rpc(&self, req: Value) -> Result<Value, String> {
        self.timed_rpc(req).map(|(reply, _)| reply)
    }
    pub(crate) fn timed_rpc(&self, req: Value) -> Result<(Value, Duration), String> {
        let (reply, latency) = self
            .timed_request(req)
            .map_err(|e| self.connection_error(&e))?;
        if let Some(err) = reply["error"].as_str() {
            return Err(err.to_string());
        }
        Ok((reply, latency))
    }
}

#[test]
fn lost_send_ack_reuses_the_same_payload_and_nonce() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = Client {
        addr: listener.local_addr().unwrap().to_string(),
        ..Client::default()
    };
    let worker = std::thread::spawn(move || {
        let mut previous = Vec::new();
        for attempt in 0..2 {
            let (mut socket, _) = listener.accept().unwrap();
            let mut header = [0; 5];
            socket.read_exact(&mut header).unwrap();
            assert_eq!(&header, b"DUSK\x03");
            socket.write_all(b"DUSK").unwrap();
            let mut len = [0; 4];
            socket.read_exact(&mut len).unwrap();
            let mut bytes = vec![0; u32::from_be_bytes(len) as usize];
            socket.read_exact(&mut bytes).unwrap();
            if attempt == 0 {
                previous = bytes;
                continue;
            }
            assert_eq!(bytes, previous);
            let reply = br#"{"id":7,"duplicate":true}"#;
            socket
                .write_all(&(reply.len() as u32).to_be_bytes())
                .unwrap();
            socket.write_all(reply).unwrap();
        }
    });
    let result=client.rpc(json!({"op":"send","nonce":uuid::Uuid::new_v4().to_string(),"text":"retry","channel":1})).unwrap();
    assert_eq!(result["id"], 7);
    worker.join().unwrap();
}

#[cfg(test)]
pub(crate) fn local_server(server: dusklink_server::Server, tls: bool) -> Client {
    local_server_with_interruption(server, tls, false)
}

#[cfg(test)]
fn local_server_with_interruption(
    mut server: dusklink_server::Server,
    tls: bool,
    interrupt: bool,
) -> Client {
    use std::{fs, net::TcpListener, thread};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = Client {
        addr: listener.local_addr().unwrap().to_string(),
        ..Default::default()
    };
    if tls {
        let dir = tempfile::tempdir().unwrap();
        let chain = dir.path().join("cert.pem");
        let key = dir.path().join("key.pem");
        let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        fs::write(&chain, cert.cert.pem()).unwrap();
        fs::write(&key, cert.signing_key.serialize_pem()).unwrap();
        server = server.with_tls(&chain, &key).unwrap();
        client.trust = Some(crate::client::make_config(Some(chain)).unwrap());
        client.addr = format!("tls://{}", client.addr);
    }
    thread::spawn(move || {
        if interrupt {
            let (mut socket, _) = listener.accept().unwrap();
            socket.read_exact(&mut [0; 1]).unwrap();
            drop(socket);
        }
        server.accept(listener.accept().unwrap().0)
    });
    client
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_a_reset_before_sending_the_request() {
        let mut attempts = 0;
        let socket = retry_connection(|| {
            attempts += 1;
            if attempts == 1 {
                Err(io::ErrorKind::ConnectionReset.into())
            } else {
                Ok("connected")
            }
        });
        assert_eq!(socket.unwrap(), "connected");
        assert_eq!(attempts, 2);
    }

    #[test]
    fn limits_retries_and_stops_on_certificate_errors() {
        for (kind, expected) in [
            (io::ErrorKind::ConnectionReset, 3),
            (io::ErrorKind::InvalidData, 1),
        ] {
            let mut attempts = 0;
            let result: io::Result<()> = retry_connection(|| {
                attempts += 1;
                Err(kind.into())
            });
            assert_eq!(result.unwrap_err().kind(), kind);
            assert_eq!(attempts, expected);
        }
    }

    #[test]
    fn sync_and_update_check_recover_from_interrupted_tls_handshakes() {
        use dusklink_server::protocol::{COMPONENT_UNAVAILABLE, UPDATE_MANIFEST};
        for op in [
            "login",
            "servers",
            "channels",
            "friends",
            "members",
            "messages",
            "avatars",
            "mark_read",
        ] {
            let client = local_server_with_interruption(Default::default(), true, true);
            // No credentials. An application error proves the RPC reached the server.
            let reply = client.request(json!({"op":op})).unwrap();
            assert!(reply["error"].is_string(), "{op}");
        }
        let client = local_server_with_interruption(Default::default(), true, true);
        let (code, _) = client
            .component(UPDATE_MANIFEST, crate::room::TIMEOUT)
            .unwrap();
        assert_eq!(code, COMPONENT_UNAVAILABLE);
    }

    #[test]
    fn timed_rpc_returns_a_sample_on_plain_and_tls_connections() {
        for tls in [false, true] {
            let client = local_server(dusklink_server::Server::default(), tls);
            let (reply, latency) = client.timed_rpc(json!({"op":"hello"})).unwrap();
            assert!(reply["version"].is_string());
            assert!(!latency.is_zero());
        }
    }
}
