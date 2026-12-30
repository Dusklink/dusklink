//! Offline release tool. The signing key must stay outside all distribution directories.
use base64::{Engine, engine::general_purpose::STANDARD};
use dusklink_server::{protocol::INSTALLERS, updates::*};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::Path,
};

fn init(path: &Path) -> io::Result<()> {
    let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/update.pub");
    if public.exists() && !fs::read_to_string(&public)?.trim().is_empty() {
        return Err(io::Error::other(
            "Refusing to replace the existing update public key",
        ));
    }
    let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| io::Error::other("Cannot generate key"))?;
    let pair = Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes.as_ref())?;
    fs::write(public, format!("{}\n", STANDARD.encode(pair.public_key())))
}

fn sign(key: &Path, dir: &Path) -> io::Result<()> {
    if key.canonicalize()?.starts_with(dir.canonicalize()?) {
        return Err(io::Error::other(
            "Keep the key outside the package directory",
        ));
    }
    let pair =
        Ed25519KeyPair::from_pkcs8(&fs::read(key)?).map_err(|_| io::Error::other("Invalid key"))?;
    if STANDARD.encode(pair.public_key()) != PUBLIC_KEY.trim() {
        return Err(io::Error::other(
            "Key does not match the embedded release key",
        ));
    }
    let mut assets = Vec::new();
    for (_, name) in INSTALLERS {
        let path = dir.join(name);
        if !path.try_exists()? {
            continue;
        }
        let mut file = File::open(path)?;
        if !(4..=MAX_SIZE).contains(&file.metadata()?.len()) {
            return Err(io::Error::other("Invalid installer size"));
        }
        let mut hash = Sha256::new();
        let size = io::copy(&mut file, &mut hash)?;
        let digest = format!("sha256:{:x}", hash.finalize());
        println!("{name}  {size}  {digest}");
        assets.push(json!({"name":name,"state":"uploaded","size":size,"digest":digest}));
    }
    if assets.is_empty() {
        return Err(io::Error::other("No supported installers found"));
    }
    let version = env!("CARGO_PKG_VERSION");
    let payload =
        json!({"tag_name":format!("v{version}"),"draft":false,"prerelease":false,"assets":assets})
            .to_string();
    let signature = STANDARD.encode(pair.sign(payload.as_bytes()));
    let bytes = serde_json::to_vec(&json!({"payload":payload,"signature":signature}))?;
    authenticate(&bytes).map_err(io::Error::other)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&bytes)?;
    temp.persist(dir.join(MANIFEST))?;
    println!("Signed v{version} manifest {MANIFEST}");
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match &args[..] {
        [cmd, key] if cmd == "init" => init(Path::new(key)),
        [cmd, key, dir] if cmd == "sign" => sign(Path::new(key), Path::new(dir)),
        _ => Err(io::Error::other(
            "Usage: publish_updates init PRIVATE.key | sign PRIVATE.key PACKAGE_DIR",
        )),
    }
}
