//! Required for sending and viewing desktop screen shares. No executable search on PATH, and no
//! server-provided URLs, archive members or checksums.
use crate::client::Client;
use dusklink_server::protocol::{self, Package};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[cfg(windows)]
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
#[cfg(any(windows, test))]
use std::process::Command;

#[cfg(windows)]
mod package {
    use super::*;
    pub const NAME: &str = "FFmpeg 9.1";
    pub const PACKAGE: Package = protocol::FFMPEG_WINDOWS;
    pub const EXE_SHA: &str = "ed8f66cb877087a96f5bbb40a2944f0e764f2ad8870d5cb647360d912e62bc07";
    pub const MEMBER: &str = "ffmpeg-9.1-essentials_build/bin/ffmpeg.exe";
    pub fn destination() -> Result<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("Dusklink/components/ffmpeg-9.1/ffmpeg.exe"))
            .ok_or_else(|| "无法定位本地应用目录".into())
    }
}

#[cfg(target_os = "macos")]
mod package {
    use super::*;
    pub const NAME: &str = "FFmpeg 8.1.2";
    #[cfg(target_arch = "aarch64")]
    pub const PACKAGE: Package = protocol::FFMPEG_MAC_ARM;
    #[cfg(target_arch = "x86_64")]
    pub const PACKAGE: Package = protocol::FFMPEG_MAC_INTEL;
    pub const EXE_SHA: &str = PACKAGE.sha256;
    pub fn destination() -> Result<PathBuf> {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|home| {
                home.join("Library/Application Support/Dusklink/components")
                    .join(format!("ffmpeg-8.1.2-{}", std::env::consts::ARCH))
                    .join("ffmpeg")
            })
            .ok_or_else(|| "无法定位本地应用目录".into())
    }
}

pub use package::NAME;
use package::*;
type Result<T> = std::result::Result<T, String>;

// On Windows keep a read-only handle without write/delete sharing for the process lifetime.
static VERIFIED: OnceLock<(PathBuf, File)> = OnceLock::new();

fn verify(path: &Path, digest: &str) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    options.share_mode(1);
    let mut file = options.open(path).map_err(|_| "无法读取屏幕共享组件")?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|_| "无法校验组件")?;
    if format!("{:x}", hash.finalize()) != digest {
        return Err("FFmpeg 校验失败，请重试下载".into());
    }
    Ok(file)
}

fn activate(path: PathBuf) -> Result<()> {
    let file = verify(&path, EXE_SHA)?;
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        if file
            .metadata()
            .map_err(|_| "无法读取插件权限")?
            .permissions()
            .mode()
            & 0o100
            == 0
        {
            return Err("插件缺少执行权限，请重新下载".into());
        }
    }
    let _ = VERIFIED.set((path, file));
    Ok(())
}

fn executable() -> Option<PathBuf> {
    let (path, _held) = VERIFIED.get()?;
    #[cfg(target_os = "macos")]
    {
        // macOS permits replacing an open file. Verify again before spawning.
        verify(path, EXE_SHA).ok()?;
    }
    Some(path.clone())
}

pub fn init() {
    dusklink_screen::set_binary_resolver(executable);
    if let Ok(path) = destination()
        && path.is_file()
    {
        let _ = activate(path);
    }
}

pub fn ready() -> bool {
    VERIFIED.get().is_some()
}

#[derive(Default)]
pub struct Download {
    pub progress: Option<std::sync::Arc<AtomicUsize>>,
    pub error: Option<String>,
}

impl Download {
    pub fn label(&self) -> String {
        match &self.progress {
            Some(p) => match p.load(Ordering::Relaxed) {
                0 => "正在等待服务器准备插件…".into(),
                100 => "正在校验并安装…".into(),
                n => format!("正在从服务器下载  {n}%"),
            },
            None if self.error.is_some() => "重新下载".into(),
            None => format!(
                "下载并安装 FFmpeg  ·  {} MiB",
                PACKAGE.size.div_ceil(1024 * 1024)
            ),
        }
    }
}

fn fetch(client: &Client, path: &Path, progress: &AtomicUsize) -> Result<()> {
    progress.store(0, Ordering::Relaxed);
    // The server may populate its cache from either of two mirrors.
    let (length, stream) = client.component(PACKAGE.id, Duration::from_secs(270))?;
    match length {
        protocol::COMPONENT_UNKNOWN => return Err("服务器不支持此版本的插件，请升级服务端".into()),
        protocol::COMPONENT_UNAVAILABLE => {
            return Err("服务器暂时无法提供插件，请稍后重试或联系管理员".into());
        }
        protocol::COMPONENT_BUSY => return Err("服务器下载人数较多，请稍后重试".into()),
        n if n as usize == PACKAGE.size => {}
        _ => return Err("服务器返回的 FFmpeg 文件大小异常".into()),
    }
    let mut file = File::create(path).map_err(|_| "无法创建临时文件")?;
    let mut response = stream.take(PACKAGE.size as u64);
    let mut buf = [0u8; 65536];
    let mut size = 0;
    while size < PACKAGE.size {
        let n = response.read(&mut buf).map_err(|_| "下载中断，请重试")?;
        if n == 0 {
            return Err("下载不完整，请重试".into());
        }
        file.write_all(&buf[..n])
            .map_err(|_| "无法写入下载文件，请检查磁盘空间")?;
        size += n;
        progress.store((size * 100 / PACKAGE.size).max(1), Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn unpack(archive: &Path, dest: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let exe = verify(archive, EXE_SHA)?;
    exe.set_permissions(fs::Permissions::from_mode(0o755))
        .map_err(|_| "无法设置插件执行权限")?;
    fs::rename(archive, dest).map_err(|_| "安装失败，请检查磁盘空间和目录权限".into())
}

#[cfg(windows)]
fn unpack(archive: &Path, dest: &Path) -> Result<()> {
    let _archive = verify(archive, PACKAGE.sha256)?;
    let root = dest.parent().ok_or("无效的组件路径")?;
    let stage = tempfile::tempdir_in(root).map_err(|_| "无法创建解压目录")?;
    let tar = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or("未找到 Windows 系统目录")?
        .join("System32/tar.exe");
    let status = Command::new(tar)
        .creation_flags(0x0800_0000)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(stage.path())
        .args(["--strip-components", "2", MEMBER])
        .status()
        .map_err(|_| "无法启动 Windows tar 解压组件")?;
    if !status.success() {
        return Err("无法解压 FFmpeg，请更新 Windows 的 tar 工具后重试".into());
    }
    let exe = stage.path().join("ffmpeg.exe");
    verify(&exe, EXE_SHA)?;
    fs::rename(&exe, dest).map_err(|_| "安装失败，请检查磁盘空间、目录权限或文件占用".to_string())
}

fn install_at(client: &Client, dest: &Path, progress: &AtomicUsize) -> Result<()> {
    let root = dest.parent().ok_or("无效的组件路径")?;
    fs::create_dir_all(root).map_err(|_| "无法创建屏幕共享组件目录")?;
    let tmp = tempfile::tempdir_in(root).map_err(|_| "无法创建下载目录")?;
    let archive = tmp.path().join("ffmpeg.download");
    fetch(client, &archive, progress)?;
    unpack(&archive, dest)
}

pub fn install(client: &Client, progress: &AtomicUsize) -> Result<()> {
    if ready() {
        return Ok(());
    }
    let dest = destination()?;
    if activate(dest.clone()).is_err() {
        install_at(client, &dest, progress)?;
        activate(dest)?;
    }
    Ok(())
}

#[cfg(test)]
pub fn screen_fixture(color: &str) -> Vec<u8> {
    let mut cmd = Command::new(executable().unwrap());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let output = cmd
        .args([
            "-f",
            "lavfi",
            "-i",
            &format!("color=c={color}:s=160x90"),
            "-frames:v",
            "1",
            "-c:v",
            "libx264",
            "-tune",
            "zerolatency",
            "-f",
            "h264",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success() && dusklink_screen::is_h264(&output.stdout));
    output.stdout
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    use crate::client::local_server;

    #[test]
    fn missing_plugin_has_no_direct_download_fallback() {
        for tls in [false, true] {
            let client = local_server(dusklink_server::Server::default(), tls);
            let dir = tempfile::tempdir().unwrap();
            let dest = dir.path().join("ffmpeg");
            let error = install_at(&client, &dest, &AtomicUsize::new(0)).unwrap_err();
            assert!(error.contains("服务器暂时无法提供插件"), "{error}");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn legacy_server_and_bad_transfers_leave_old_install_intact() {
        for (reply, reason) in [
            (vec![], "升级"),
            (protocol::COMPONENT_UNKNOWN.to_be_bytes().to_vec(), "升级"),
            (protocol::COMPONENT_BUSY.to_be_bytes().to_vec(), "人数"),
            (u32::MAX.to_be_bytes().to_vec(), "大小异常"),
            ((PACKAGE.size as u32).to_be_bytes().to_vec(), "不完整"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let client = Client {
                addr: listener.local_addr().unwrap().to_string(),
                ..Default::default()
            };
            let worker = thread::spawn(move || {
                let mut stream = listener.accept().unwrap().0;
                let mut header = [0; 5];
                stream.read_exact(&mut header).unwrap();
                assert_eq!(&header[..4], protocol::MAGIC);
                assert_eq!(header[4], protocol::COMPONENT);
                stream.write_all(protocol::MAGIC).unwrap();
                let mut request = [0];
                stream.read_exact(&mut request).unwrap();
                assert_eq!(request[0], PACKAGE.id);
                stream.write_all(&reply).unwrap();
            });
            let dir = tempfile::tempdir().unwrap();
            let dest = dir.path().join("ffmpeg");
            fs::write(&dest, b"old").unwrap();
            let error = install_at(&client, &dest, &AtomicUsize::new(0)).unwrap_err();
            worker.join().unwrap();
            assert!(error.contains(reason), "{error}");
            assert_eq!(fs::read(dest).unwrap(), b"old");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn bad_download_never_replaces_existing_component() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("bad.7z");
        let dest = dir.path().join("ffmpeg.exe");
        fs::write(&archive, b"invalid").unwrap();
        fs::write(&dest, b"keep").unwrap();
        assert!(unpack(&archive, &dest).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"keep");
    }
    #[test]
    #[ignore = "downloads the pinned FFmpeg build through the local Dusklink server"]
    fn download_and_install() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("ffmpeg.exe");
        let progress = AtomicUsize::new(0);
        let db = tempfile::tempdir().unwrap();
        let server = dusklink_server::Server::open(&db.path().join("test.sqlite3")).unwrap();
        let client = local_server(server.clone(), false);
        install_at(&client, &dest, &progress).unwrap();
        let cached = db.path().join("dusklink-components").join(PACKAGE.file);
        verify(&cached, PACKAGE.sha256).unwrap();
        let modified = cached.metadata().unwrap().modified().unwrap();
        let second = db.path().join("second");
        let secure = local_server(server, true);
        fetch(&secure, &second, &progress).unwrap();
        verify(&second, PACKAGE.sha256).unwrap();
        assert_eq!(modified, cached.metadata().unwrap().modified().unwrap());
        assert_eq!(progress.load(Ordering::Relaxed), 100);
        let _held = verify(&dest, EXE_SHA).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(
            Command::new(dest)
                .args(["-h", "decoder=h264"])
                .output()
                .unwrap()
                .stdout
                .starts_with(b"Decoder h264 ")
        );
    }
}
