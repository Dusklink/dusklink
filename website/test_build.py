"""Check the static download page against small, local release fixtures."""
import hashlib
from pathlib import Path
import tempfile
import unittest

from website.build import build


class WebsiteBuildTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.packages = Path(directory.name)
        self.output = self.packages / "site"

    def release(self, prefix):
        name = ("4dm-Setup-x64-TLS-39.108.94.28.exe" if prefix == "4dm"
                else "Dusklink-Setup-x64-Public-Server.exe")
        (self.packages / name).write_bytes(b"example installer")
        digest = hashlib.sha256(b"example installer").hexdigest()
        (self.packages / "SHA256SUMS.txt").write_text(
            f"{digest}  {name}\n{digest}  {prefix}-Setup-x64.exe\n", encoding="ascii"
        )
        return name

    def test_release_uses_verified_local_download_and_versioned_external_links(self):
        for tag, prefix in (("v1.0.6", "4dm"), ("v1.0.7", "Dusklink")):
            with self.subTest(tag=tag):
                name = self.release(prefix)
                build(self.packages, self.output, tag)
                html = (self.output / "index.html").read_text(encoding="utf-8")
                download = f"downloads/{tag}/{name}"
                self.assertEqual((self.output / download).read_bytes(), b"example installer")
                self.assertIn(f'href="{download}" download', html)
                if prefix == "Dusklink":
                    self.assertIn("Public Server", html)
                    self.assertIn("tls://dusklink.lnatpunblhna.org:47830", html)
                    self.assertNotIn("39.108.94.28", html)
                else:
                    self.assertIn("tls://39.108.94.28:47830", html)
                    self.assertNotIn("Public Server", html)
                self.assertIn(f"releases/download/{tag}/{prefix}-Setup-x64.exe", html)
                self.assertIn(f'releases/tag/{tag}">Apple Silicon', html)
                self.assertNotIn("{{", html)

    def test_site_includes_shared_client_assets_and_local_demo(self):
        self.release("Dusklink")
        build(self.packages, self.output, "v1.0.7")
        for name in ("mark.svg", "inter.woff2", "LICENSE-Inter.txt", "ridge.jpg",
                     "images/members.webp", "style.css", "preview.css", "site.js"):
            with self.subTest(name=name):
                self.assertGreater((self.output / name).stat().st_size, 0)

    def test_modified_installer_is_rejected_before_publication(self):
        name = self.release("Dusklink")
        (self.packages / name).write_bytes(b"changed installer")
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            build(self.packages, self.output, "v1.0.7")
        self.assertFalse(self.output.exists())
