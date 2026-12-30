//! The chat endpoint transports signed metadata and installer bytes only.
use crate::client::Client;
pub use dusklink_server::updates::Release;
use dusklink_server::{
    protocol::*,
    updates::{MAX_MANIFEST, authenticate},
};
use semver::Version;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(target_os = "macos")]
const SETUP: &str = if cfg!(target_arch = "aarch64") {
    "Dusklink-macOS-arm64.dmg"
} else {
    "Dusklink-macOS-x64.dmg"
};
#[cfg(windows)]
const SETUP: &str = match crate::settings::FIXED_SETUP {
    Some(name) => name,
    None => "Dusklink-Setup-x64.exe",
};
type Result<T> = std::result::Result<T, String>;

fn response_error(code: u32) -> String {
    match code {
        COMPONENT_UNKNOWN => "服务器不支持客户端更新，请升级 Dusklink 服务端",
        COMPONENT_UNAVAILABLE => "服务器暂时无法提供更新，请稍后重试或联系管理员",
        COMPONENT_BUSY => "服务器下载人数较多，请稍后重试",
        _ => "更新内容已变化或大小异常，请重新检查更新",
    }
    .into()
}
fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
}
pub fn check(client: &Client) -> Result<Option<Release>> {
    check_from(client, &current())
}
fn check_from(client: &Client, current: &Version) -> Result<Option<Release>> {
    let (length, mut stream) = client.component(UPDATE_MANIFEST, Duration::from_secs(30))?;
    if length == UPDATE_EMPTY {
        return Ok(None);
    }
    if !(4..=MAX_MANIFEST).contains(&u64::from(length)) {
        return Err(response_error(length));
    }
    let mut bytes = vec![0; length as usize];
    stream
        .read_exact(&mut bytes)
        .map_err(|_| "更新清单下载不完整")?;
    Release::parse(&authenticate(&bytes)?, current, SETUP)
}
fn local() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    return env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Caches"))
        .ok_or_else(|| "无法定位用户目录".into());
    #[cfg(windows)]
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "无法定位用户目录".into())
}
pub fn installed() -> bool {
    env::current_exe().is_ok_and(|exe| {
        exe.ends_with("dusklink.exe") && exe.with_file_name("Uninstall.exe").is_file()
    })
}
fn directory() -> Result<PathBuf> {
    Ok(local()?.join("Dusklink/updates"))
}
fn path(release: &Release) -> Result<PathBuf> {
    Ok(directory()?.join(format!("{}-{SETUP}", release.version)))
}
fn verified(release: &Release, file: &Path) -> bool {
    fs::File::open(file).is_ok_and(|input| release.verify(input, std::io::sink()).is_ok())
}
pub fn download(client: &Client, release: &Release) -> Result<()> {
    download_to(client, release, &path(release)?)
}
fn download_to(client: &Client, release: &Release, dest: &Path) -> Result<()> {
    if verified(release, dest) {
        return Ok(());
    }
    let &(id, _) = INSTALLERS
        .iter()
        .find(|(_, name)| *name == SETUP)
        .ok_or("当前安装包没有对应的服务器更新通道")?;
    let (length, stream) = client.component(id, Duration::from_secs(340))?;
    if u64::from(length) != release.size {
        return Err(response_error(length));
    }
    let dir = dest.parent().ok_or("无效的更新目录")?;
    fs::create_dir_all(dir).map_err(|_| "创建更新目录失败")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "创建临时文件失败")?;
    release.verify(stream.take(release.size), &mut tmp)?;
    tmp.persist(dest).map_err(|_| "保存安装包失败")?;
    Ok(())
}
pub fn launch(release: &Release) -> Result<()> {
    let file = path(release)?;
    if !verified(release, &file) {
        return Err("安装包已变化，请重新检查更新".into());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg(&file);
        open
    };
    #[cfg(windows)]
    let mut cmd = std::process::Command::new(&file);
    cmd.current_dir(directory()?);
    #[cfg(windows)]
    if installed() {
        use std::os::windows::process::CommandExt;
        let exe = env::current_exe().map_err(|_| "无法定位安装目录")?;
        let dir = exe.parent().ok_or("无法定位安装目录")?;
        // NSIS requires /D= last, without quotes even for paths containing spaces.
        cmd.args(["/S", "/UPDATE"])
            .raw_arg("/D=".to_owned() + &dir.to_string_lossy());
    }
    cmd.spawn().map_err(|_| "启动安装程序失败")?;
    Ok(())
}
pub fn cleanup() {
    if let Ok(dir) = directory() {
        let _ = fs::remove_file(dir.join(format!("{}-{SETUP}", current())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dusklink_server::updates::{MANIFEST, MAX_SIZE};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::io::Write;
    fn sample() -> Value {
        json!({"tag_name":"v0.9.0","draft":false,"prerelease":false,"assets":[
            {"name":SETUP,"state":"uploaded","size":4,"digest":format!("sha256:{:x}",Sha256::digest(b"abcd"))}
        ]})
    }
    #[test]
    fn require_new_stable_tag_and_digest() {
        let version = Version::new(0, 8, 0);
        let mut r = sample();
        assert!(
            Release::parse(&r, &Version::new(0, 9, 0), SETUP)
                .unwrap()
                .is_none()
        );
        for tag in ["v0.7.9", "v0.9.0-rc.1", "v1.0.0+custom"] {
            r["tag_name"] = json!(tag);
            assert!(Release::parse(&r, &version, SETUP).unwrap().is_none());
        }
        for (key, value) in [
            ("size", json!(MAX_SIZE + 1)),
            ("digest", json!(null)),
            ("name", json!("other.exe")),
        ] {
            let mut r = sample();
            r["assets"][0][key] = value;
            assert!(Release::parse(&r, &version, SETUP).is_err());
        }
    }
    #[test]
    fn checks_size_and_digest_before_install() {
        let r = Release::parse(&sample(), &Version::new(0, 8, 0), SETUP)
            .unwrap()
            .unwrap();
        for bytes in [b"abce".as_slice(), b"ab", b"abcde"] {
            assert!(r.verify(bytes, std::io::sink()).is_err());
        }
        let mut file = tempfile::NamedTempFile::new().unwrap();
        r.verify(b"abcd".as_slice(), &mut file).unwrap();
        assert!(verified(&r, file.path()));
        file.write_all(b"x").unwrap();
        assert!(!verified(&r, file.path()));
    }

    #[test]
    fn no_external_fallback_for_missing_or_unsigned_updates() {
        for tls in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("dusklink-updates");
            fs::create_dir(&root).unwrap();
            fs::write(root.join(MANIFEST), sample().to_string()).unwrap();
            let server = dusklink_server::Server::open(&dir.path().join("test.sqlite3")).unwrap();
            let client = crate::client::local_server(server, tls);
            assert!(check(&client).unwrap_err().contains("暂时无法提供更新"));
        }
    }

    #[test]
    fn client_rejects_unsigned_manifest_and_incomplete_installers() {
        fn response(id: u8, length: u32, data: Vec<u8>) -> Client {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap().to_string();
            std::thread::spawn(move || {
                let mut stream = listener.accept().unwrap().0;
                let mut header = [0; 5];
                stream.read_exact(&mut header).unwrap();
                assert_eq!(&header[..4], MAGIC);
                assert_eq!(header[4], COMPONENT);
                stream.write_all(MAGIC).unwrap();
                let mut request = [0];
                stream.read_exact(&mut request).unwrap();
                assert_eq!(request[0], id);
                stream.write_all(&length.to_be_bytes()).unwrap();
                stream.write_all(&data).unwrap();
            });
            Client {
                addr,
                ..Default::default()
            }
        }
        let bytes = serde_json::to_vec(&sample()).unwrap();
        assert!(check(&response(UPDATE_MANIFEST, bytes.len() as u32, bytes)).is_err());
        assert!(
            check(&response(UPDATE_MANIFEST, UPDATE_EMPTY, vec![]))
                .unwrap()
                .is_none()
        );
        for code in [COMPONENT_UNKNOWN, COMPONENT_BUSY, u32::MAX] {
            assert!(check(&response(UPDATE_MANIFEST, code, vec![])).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(SETUP);
        fs::write(&dest, b"old").unwrap();
        let release = Release::parse(&sample(), &Version::new(0, 8, 0), SETUP)
            .unwrap()
            .unwrap();
        let id = INSTALLERS
            .iter()
            .find(|(_, name)| *name == SETUP)
            .unwrap()
            .0;
        for (length, data) in [(4, b"abc".as_slice()), (4, b"abce"), (5, b"")] {
            assert!(download_to(&response(id, length, data.to_vec()), &release, &dest).is_err());
            assert_eq!(fs::read(&dest).unwrap(), b"old");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        download_to(&response(id, 4, b"abcd".to_vec()), &release, &dest).unwrap();
        assert!(verified(&release, &dest));
    }

    #[test]
    #[ignore = "requires DUSKLINK_TEST_UPDATES with a signed manifest and matching installer"]
    fn signed_update_over_tcp_and_tls() {
        let source = PathBuf::from(env::var_os("DUSKLINK_TEST_UPDATES").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("dusklink-updates");
        fs::create_dir(&root).unwrap();
        for file in [MANIFEST, SETUP] {
            fs::copy(source.join(file), root.join(file)).unwrap();
        }
        let server = dusklink_server::Server::open(&dir.path().join("test.sqlite3")).unwrap();
        for tls in [false, true] {
            let client = || crate::client::local_server(server.clone(), tls);
            let release = check_from(&client(), &Version::new(0, 0, 0))
                .unwrap()
                .unwrap();
            assert!(check_from(&client(), &release.version).unwrap().is_none());
            let dest = dir.path().join(format!("{tls}-{SETUP}"));
            download_to(&client(), &release, &dest).unwrap();
            assert!(verified(&release, &dest));
            download_to(&Client::default(), &release, &dest).unwrap();
        }
        fs::write(root.join(SETUP), b"corrupt").unwrap();
        let client = crate::client::local_server(server.clone(), false);
        let release = check_from(&client, &Version::new(0, 0, 0))
            .unwrap()
            .unwrap();
        let client = crate::client::local_server(server, false);
        assert!(download_to(&client, &release, &dir.path().join("broken")).is_err());
    }
}
