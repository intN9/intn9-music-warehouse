"""Offline, synthetic-file tests for the publication gate; never use real library data."""
import contextlib
import gzip
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

import check_frontend
import pack_hotupdate


class HotupdateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="hotupdate-test-")
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.version = "20270101.163"
        self.html = (
            f'<title>私人音乐库</title><script>window.APP_VERSION="{self.version}";'
            f'window.PATCH_ID="{self.version}";</script>/api/ann<!--'
            + "x" * 200_000 + "-->\n"
        ).encode("utf-8")
        (self.root / "app-index.html").write_bytes(self.html)
        (self.root / "index.html").write_bytes(b"<title>site</title>\n")
        self.original_manifest = {
            "version": self.version, "patch_id": self.version,
            "min_app_version": "20261231.118", "base_version": "20261231.118",
            "max_app_version": "20991231.999", "notes": "synthetic",
        }
        self.manifest(self.original_manifest)

    def manifest(self, value):
        (self.root / "version.json").write_text(json.dumps(value), encoding="utf-8")

    def check(self, **kwargs):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return check_frontend.check_hotupdate(self.root, **kwargs)

    def pack(self):
        return pack_hotupdate.make_candidate(self.root)

    def test_payload_and_manifest_are_bound_and_manifest_written_last(self):
        order = []
        real_write = pack_hotupdate.atomic_write

        def record(path, data):
            order.append(path.name)
            real_write(path, data)

        with patch.object(pack_hotupdate, "atomic_write", side_effect=record):
            manifest, *_ = self.pack()
        self.assertEqual(order, ["app-index.html.gz", "index-update.zip", "index.html.gz", "version.json"])
        self.assertEqual(manifest, {**self.original_manifest, "sha256": hashlib.sha256(self.html).hexdigest()})
        self.assertTrue(self.check(require_raw_lf=True))

    def test_gzip_reproducible_on_same_runtime_with_neutral_os_header(self):
        self.pack()
        names = ("version.json", "app-index.html.gz", "index-update.zip", "index.html.gz")
        first = {name: (self.root / name).read_bytes() for name in names}
        self.pack()
        self.assertEqual(first, {name: (self.root / name).read_bytes() for name in names})
        self.assertEqual(first["app-index.html.gz"][4:8], b"\0" * 4)
        self.assertEqual(first["app-index.html.gz"][9], 255)
        self.assertEqual(gzip.decompress(first["app-index.html.gz"]), self.html)

    def test_reject_absent_or_mismatching_hash(self):
        manifest, *_ = self.pack()
        self.manifest(self.original_manifest)
        self.assertFalse(self.check())
        self.manifest({**manifest, "sha256": "0" * 64})
        self.assertFalse(self.check())

    def test_reject_old_or_inconsistent_version_before_any_write(self):
        self.manifest({**self.original_manifest, "version": "20270101.164", "patch_id": "20270101.164"})
        with patch.object(pack_hotupdate, "atomic_write") as write:
            with self.assertRaisesRegex(ValueError, "APP_VERSION"):
                self.pack()
            write.assert_not_called()

    def test_reject_stale_gzip_zip_and_website(self):
        self.pack()
        gz = self.root / "app-index.html.gz"
        gz.write_bytes(gzip.compress(self.html + b"stale"))
        self.assertFalse(self.check())
        self.pack()
        with zipfile.ZipFile(self.root / "index-update.zip", "w") as z:
            z.writestr("version.json", b"{}")
            z.writestr("app-index.html", self.html)
            z.writestr("app-index.html.gz", gz.read_bytes())
        self.assertFalse(self.check())
        self.pack()
        (self.root / "index.html.gz").write_bytes(gzip.compress(b"stale site"))
        self.assertFalse(self.check())

    def test_reject_duplicate_zip_entries(self):
        self.pack()
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(self.root / "index-update.zip", "a") as z:
                z.writestr("version.json", (self.root / "version.json").read_bytes())
        self.assertFalse(self.check())

    def test_windows_checkout_normalization_and_raw_publish_guard(self):
        (self.root / "app-index.html").write_bytes(self.html.replace(b"\n", b"\r\n"))
        manifest, *_ = self.pack()
        self.assertEqual(manifest["sha256"], hashlib.sha256(self.html).hexdigest())
        self.assertTrue(self.check())
        self.assertFalse(self.check(require_raw_lf=True))

    def test_changed_payload_must_bump_version_vs_base(self):
        self.pack()
        with patch.object(check_frontend.subprocess, "check_output", side_effect=[
            self.html + b"old", json.dumps(self.original_manifest).encode(),
        ]):
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertFalse(check_frontend.check_version_advance(self.root, "base"))
        with patch.object(check_frontend.subprocess, "check_output", side_effect=[
            self.html + b"old", json.dumps({**self.original_manifest, "version": "20270101.162"}).encode(),
        ]):
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertTrue(check_frontend.check_version_advance(self.root, "base"))


if __name__ == "__main__":
    unittest.main()
