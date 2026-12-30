//! Release metadata is signed off-server. Both endpoints verify the exact payload.
use crate::protocol::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const MANIFEST: &str = "dusklink-updates.json";
pub const MAX_MANIFEST: u64 = 64 * 1024;
pub const MAX_SIZE: u64 = 256 * 1024 * 1024;
pub const PUBLIC_KEY: &str = include_str!("update.pub");
type Result<T> = std::result::Result<T, String>;

pub fn authenticate(bytes: &[u8]) -> Result<Value> {
    authenticate_with(bytes, PUBLIC_KEY.trim())
}

fn authenticate_with(bytes: &[u8], key: &str) -> Result<Value> {
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err("更新清单过大".into());
    }
    let envelope: Value = serde_json::from_slice(bytes).map_err(|_| "更新清单无效")?;
    let payload = envelope["payload"].as_str().ok_or("缺少更新清单")?;
    let signature = envelope["signature"]
        .as_str()
        .and_then(|s| STANDARD.decode(s).ok())
        .ok_or("缺少更新签名")?;
    let key = STANDARD.decode(key).map_err(|_| "更新公钥无效")?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(payload.as_bytes(), &signature)
        .map_err(|_| "更新签名校验失败，已停止更新")?;
    serde_json::from_str(payload).map_err(|_| "发行信息无效".into())
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    pub digest: String,
}
impl Release {
    pub fn parse(data: &Value, current: &Version, setup: &str) -> Result<Option<Self>> {
        if data["draft"] != false || data["prerelease"] != false {
            return Err("不是正式发行版".into());
        }
        let tag = data["tag_name"]
            .as_str()
            .and_then(|t| t.strip_prefix('v'))
            .ok_or("缺少版本号")?;
        let version = Version::parse(tag).map_err(|_| "无效版本号")?;
        if !version.pre.is_empty() || !version.build.is_empty() || &version <= current {
            return Ok(None);
        }
        let asset = data["assets"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|i| i["name"] == setup && i["state"] == "uploaded")
            })
            .ok_or("新版尚未上传当前平台的安装包")?;
        let size = asset["size"]
            .as_u64()
            .filter(|n| (4..=MAX_SIZE).contains(n))
            .ok_or("安装包大小异常")?;
        let digest = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or("缺少有效 SHA-256 校验值")?
            .to_ascii_lowercase();
        Ok(Some(Self {
            version,
            size,
            digest,
        }))
    }
    pub fn verify(&self, mut input: impl Read, mut output: impl Write) -> Result<()> {
        let mut buf = [0u8; 65536];
        let mut count = 0;
        let mut hash = Sha256::new();
        loop {
            let n = input.read(&mut buf).map_err(|_| "读取安装包失败")?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > self.size {
                return Err("安装包超出声明大小".into());
            }
            hash.update(&buf[..n]);
            output.write_all(&buf[..n]).map_err(|_| "写入安装包失败")?;
        }
        if count != self.size || format!("{:x}", hash.finalize()) != self.digest {
            return Err("安装包校验失败，已停止更新".into());
        }
        Ok(())
    }
}

const RELEASES: &str = "https://github.com/Dusklink/dusklink/releases";
const TTL: Duration = Duration::from_secs(900);

#[derive(Default)]
pub(crate) struct Feed {
    // None means no signed release was published. Network failures retry sooner.
    latest: Mutex<Latest>,
    downloads: [Mutex<Option<Instant>>; INSTALLERS.len()],
}

#[derive(Default)]
struct Latest {
    retry: Option<Instant>,
    bytes: Option<Vec<u8>>,
    failed: bool,
}

fn fetch(url: String, seconds: u64) -> io::Result<reqwest::blocking::Response> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 5
                && attempt.url().scheme() == "https"
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.error("unsupported update redirect")
            }
        }))
        .https_only(true)
        .user_agent("dusklink-server-updates")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(seconds))
        .build()
        .and_then(|client| client.get(url).send())
        .map_err(|e| io::Error::other(e.without_url()))
}

fn read_manifest(source: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source.take(MAX_MANIFEST + 1).read_to_end(&mut bytes)?;
    authenticate(&bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

fn remote_manifest() -> io::Result<Option<Vec<u8>>> {
    let response = fetch(format!("{RELEASES}/latest/download/{MANIFEST}"), 18)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    read_manifest(
        response
            .error_for_status()
            .map_err(|e| io::Error::other(e.without_url()))?,
    )
    .map(Some)
}

impl Feed {
    fn latest(&self) -> io::Result<Option<Vec<u8>>> {
        let mut state = self
            .latest
            .lock()
            .map_err(|_| io::Error::other("feed unavailable"))?;
        if state.retry.is_none_or(|t| t <= Instant::now()) {
            match remote_manifest() {
                Ok(bytes) => {
                    state.bytes = bytes;
                    state.failed = false;
                    state.retry = Some(Instant::now() + TTL);
                }
                Err(e) => {
                    eprintln!("Cannot refresh updates: {e}");
                    state.failed = true;
                    state.retry = Some(Instant::now() + Duration::from_secs(30));
                }
            }
        }
        if state.failed && state.bytes.is_none() {
            return Err(io::Error::other("feed unavailable"));
        }
        Ok(state.bytes.clone())
    }

    pub(crate) fn send(
        &self,
        root: Option<&Path>,
        id: u8,
        stream: &mut impl Write,
    ) -> io::Result<()> {
        let error = |stream: &mut _, code: u32| Write::write_all(stream, &code.to_be_bytes());
        let Some(root) = root else {
            return error(stream, COMPONENT_UNAVAILABLE);
        };
        let local = root.with_file_name("dusklink-updates");
        // An explicit local feed is authoritative, including on verification failure.
        let (manifest, online) = match File::open(local.join(MANIFEST)) {
            Ok(file) => (read_manifest(file).map(Some), false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (self.latest(), true),
            Err(e) => (Err(e), false),
        };
        let bytes = match manifest {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return error(stream, UPDATE_EMPTY),
            Err(_) => return error(stream, COMPONENT_UNAVAILABLE),
        };
        if id == UPDATE_MANIFEST {
            stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
            return stream.write_all(&bytes);
        }
        let Some(index) = INSTALLERS.iter().position(|(n, _)| *n == id) else {
            return error(stream, COMPONENT_UNKNOWN);
        };
        let name = INSTALLERS[index].1;
        let data = authenticate(&bytes).map_err(io::Error::other)?;
        let Ok(Some(release)) = Release::parse(&data, &Version::new(0, 0, 0), name) else {
            return error(stream, COMPONENT_UNAVAILABLE);
        };
        let file = if online {
            self.cached(root, index, &release)
        } else {
            verified(&local.join(name), &release)
        };
        let Ok(file) = file else {
            return error(stream, COMPONENT_UNAVAILABLE);
        };
        stream.write_all(&(release.size as u32).to_be_bytes())?;
        io::copy(&mut file.take(release.size), stream)?;
        stream.flush()
    }

    fn cached(&self, root: &Path, index: usize, release: &Release) -> io::Result<File> {
        let name = INSTALLERS[index].1;
        let path = root.join(name);
        let mut retry = self.downloads[index]
            .lock()
            .map_err(|_| io::Error::other("cache unavailable"))?;
        if let Ok(file) = verified(&path, release) {
            return Ok(file);
        }
        if retry.is_some_and(|t| t > Instant::now()) {
            return Err(io::Error::other("retry later"));
        }
        let result = (|| {
            fs::create_dir_all(root)?;
            let response = fetch(
                format!("{RELEASES}/download/v{}/{name}", release.version),
                300,
            )?
            .error_for_status()
            .map_err(|e| io::Error::other(e.without_url()))?;
            let mut temp = tempfile::NamedTempFile::new_in(root)?;
            release
                .verify(response, &mut temp)
                .map_err(io::Error::other)?;
            temp.flush()?;
            temp.rewind()?;
            temp.persist(&path).map_err(|e| e.error)
        })();
        if let Err(e) = &result {
            eprintln!("Cannot cache {name}: {e}");
            *retry = Some(Instant::now() + Duration::from_secs(30));
        }
        result
    }
}

fn verified(path: &Path, release: &Release) -> io::Result<File> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != release.size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    release
        .verify(&mut file, io::sink())
        .map_err(io::Error::other)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use serde_json::json;

    #[test]
    fn signatures_bind_the_entire_manifest() {
        let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap();
        let public = STANDARD.encode(key.public_key());
        let data = json!({"tag_name":"v2.0.0"});
        let payload = data.to_string();
        let signature = STANDARD.encode(key.sign(payload.as_bytes()));
        let mut envelope = json!({"payload":payload,"signature":signature});
        let bytes = serde_json::to_vec(&envelope).unwrap();
        assert_eq!(authenticate_with(&bytes, &public).unwrap(), data);
        assert!(authenticate(&bytes).is_err());
        envelope["payload"] = json!(payload.replace("2.0.0", "2.0.1"));
        assert!(authenticate_with(&serde_json::to_vec(&envelope).unwrap(), &public).is_err());
        assert!(authenticate_with(&vec![0; MAX_MANIFEST as usize + 1], &public).is_err());
    }
}
