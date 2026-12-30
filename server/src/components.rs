//! Fixed, public desktop packages. Clients cannot choose a path or upstream.
use super::{Pending, protocol::*, updates};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const PACKAGES: [Package; 3] = [FFMPEG_WINDOWS, FFMPEG_MAC_ARM, FFMPEG_MAC_INTEL];

pub(super) struct Cache {
    root: Option<PathBuf>,
    active: Arc<AtomicUsize>,
    updates: updates::Feed,
    // Serialize cold starts for the same package only. Never lock during delivery.
    retry_after: [Mutex<Option<Instant>>; PACKAGES.len()],
}

impl Cache {
    pub fn new(db: &Path) -> Self {
        Self {
            root: (db != Path::new(":memory:")).then(|| db.with_file_name("dusklink-components")),
            active: Default::default(),
            updates: Default::default(),
            retry_after: Default::default(),
        }
    }

    pub fn send(&self, stream: &mut (impl Read + Write)) -> io::Result<()> {
        let mut id = [0];
        stream.read_exact(&mut id)?;
        let _active = Pending(self.active.clone());
        if self.active.fetch_add(1, Ordering::Relaxed) >= 8 {
            return stream.write_all(&COMPONENT_BUSY.to_be_bytes());
        }
        if id[0] == UPDATE_MANIFEST || INSTALLERS.iter().any(|(n, _)| *n == id[0]) {
            return self.updates.send(self.root.as_deref(), id[0], stream);
        }
        let Some(index) = PACKAGES.iter().position(|pkg| pkg.id == id[0]) else {
            return stream.write_all(&COMPONENT_UNKNOWN.to_be_bytes());
        };
        let pkg = PACKAGES[index];
        let Some(file) = self.open(index, pkg) else {
            return stream.write_all(&COMPONENT_UNAVAILABLE.to_be_bytes());
        };
        stream.write_all(&(pkg.size as u32).to_be_bytes())?;
        io::copy(&mut file.take(pkg.size as u64), stream)?;
        stream.flush()
    }

    fn open(&self, index: usize, pkg: Package) -> Option<File> {
        let root = self.root.as_ref()?;
        let path = root.join(pkg.file);
        let mut retry = self.retry_after[index].lock().ok()?;
        if let Ok(file) = verified(&path, pkg) {
            return Some(file);
        }
        if retry.is_some_and(|t| t > Instant::now()) {
            return None;
        }
        match populate(root, pkg) {
            Ok(file) => Some(file),
            Err(e) => {
                eprintln!("Cannot prepare {}: {e}", pkg.file);
                *retry = Some(Instant::now() + Duration::from_secs(30));
                None
            }
        }
    }
}

fn verified(path: &Path, pkg: Package) -> io::Result<File> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != pkg.size as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    if format!("{:x}", hash.finalize()) != pkg.sha256 {
        return Err(io::Error::other("FFmpeg SHA-256 mismatch"));
    }
    file.rewind()?;
    Ok(file)
}

fn populate(root: &Path, pkg: Package) -> io::Result<File> {
    let urls: &[&str] = match pkg.id {
        id if id == FFMPEG_WINDOWS.id => &[
            "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.7z",
            "https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.7z",
        ],
        id if id == FFMPEG_MAC_ARM.id => &[
            "https://github.com/shaka-project/static-ffmpeg-binaries/releases/download/n8.1.2-2/ffmpeg-osx-arm64",
        ],
        id if id == FFMPEG_MAC_INTEL.id => &[
            "https://github.com/shaka-project/static-ffmpeg-binaries/releases/download/n8.1.2-2/ffmpeg-osx-x64",
        ],
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    fs::create_dir_all(root)?;
    let client = reqwest::blocking::Client::builder()
        .user_agent("dusklink-server-components")
        .https_only(true)
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(io::Error::other)?;
    let mut last = io::Error::other("Package unavailable");
    for url in urls {
        let result = (|| {
            let response = client
                .get(*url)
                .send()
                .and_then(|r| r.error_for_status())
                .map_err(|e| io::Error::other(e.without_url()))?;
            store(root, pkg, response)
        })();
        match result {
            Ok(file) => return Ok(file),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn store(root: &Path, pkg: Package, input: impl Read) -> io::Result<File> {
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    io::copy(&mut input.take(pkg.size as u64 + 1), &mut temp)?;
    temp.flush()?;
    verified(temp.path(), pkg)?;
    let mut file = temp.persist(root.join(pkg.file)).map_err(|e| e.error)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_publish_complete_verified_packages() {
        let root = tempfile::tempdir().unwrap();
        let pkg = Package {
            id: 1,
            file: "test",
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let path = root.path().join(pkg.file);
        fs::write(&path, b"old").unwrap();
        for input in ["ab", "bad", "abcd"] {
            assert!(store(root.path(), pkg, input.as_bytes()).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"old");
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        }
        let file = store(root.path(), pkg, &b"abc"[..]).unwrap();
        assert_eq!(io::read_to_string(file).unwrap(), "abc");
        assert_eq!(
            io::read_to_string(verified(&path, pkg).unwrap()).unwrap(),
            "abc"
        );
    }
}
