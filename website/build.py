"""Build a self-contained Dusklink site from a verified Windows release."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "website"
WEB = ROOT / "server/src/web"
RELEASES = "https://github.com/Dusklink/dusklink/releases"


def build(packages: Path, output: Path, tag: str):
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Expected a stable release tag")
    # The last public release before the rename still has its original filenames.
    if tag == "v1.0.6":
        prefix = "4dm"
        setup = "4dm-Setup-x64-TLS-39.108.94.28.exe"
        address = "tls://39.108.94.28:47830"
        edition = "固定地址版"
    else:
        prefix = "Dusklink"
        setup = "Dusklink-Setup-x64-Public-Server.exe"
        address = "tls://dusklink.lnatpunblhna.org:47830"
        edition = "Public Server"
    installer = packages / setup
    size = installer.stat().st_size
    if not 0 < size <= 256 * 1024 * 1024:
        raise ValueError("Invalid installer size")
    with installer.open("rb") as src:
        digest = hashlib.file_digest(src, "sha256").hexdigest()
    checksums = (packages / "SHA256SUMS.txt").read_text(encoding="ascii").splitlines()
    if f"{digest}  {setup}" not in checksums:
        raise ValueError("Fixed installer does not match SHA256SUMS.txt")

    relative = f"downloads/{tag}/{setup}"
    target = output / relative
    target.parent.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(installer, target)
    shutil.copyfile(ROOT / "assets/dusklink.svg", output / "mark.svg")
    for asset in ("inter.woff2", "LICENSE-Inter.txt", "ridge.jpg"):
        shutil.copyfile(WEB / asset, output / asset)
    (output / "images").mkdir(exist_ok=True)
    for asset in ("style.css", "preview.css", "site.js", "images/members.webp"):
        shutil.copyfile(SITE / asset, output / asset)

    def release_link(suffix):
        name = prefix + suffix
        if any(line.endswith("  " + name) for line in checksums):
            return f"{RELEASES}/download/{tag}/{name}"
        return f"{RELEASES}/tag/{tag}"

    fields = {
        "tag": tag,
        "size": f"{size / 1_000_000:.1f} MB",
        "download": relative,
        "digest": digest,
        "setup": setup,
        "address": address,
        "edition": edition,
        "windows": release_link("-Setup-x64.exe"),
        "silicon": release_link("-macOS-arm64.dmg"),
        "intel": release_link("-macOS-x64.dmg"),
    }
    html = (SITE / "index.html").read_text(encoding="utf-8")
    for key, value in fields.items():
        html = html.replace("{{" + key + "}}", value)
    (output / "index.html").write_text(html, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--tag", default="v" + tomllib.loads(
        (ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"])
    args = parser.parse_args()
    build(args.packages, args.output, args.tag)
