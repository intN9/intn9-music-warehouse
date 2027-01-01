#!/usr/bin/env python3
"""Rebuild the public hot-update candidate from app-index.html/version.json.

This is a local staging tool, not a publisher. Validate APP_VERSION/PATCH_ID
against the manifest; bind sha256 to normalized, decompressed HTML bytes; prepare
all payloads first; replace the manifest last. Commit every output together in
one reviewed PR so changing main's ref exposes one coherent Git tree.
"""
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
APP_VERSION_RE = re.compile(r"""window\.APP_VERSION\s*=\s*["']([^"']+)["']""")
PATCH_ID_RE = re.compile(r"""window\.PATCH_ID\s*=\s*["']([^"']+)["']""")


def lf(data: bytes) -> bytes:
    return data.replace(b"\r\n", b"\n")


def validate_version_binding(html: bytes, version: str, patch_id: str):
    if not isinstance(version, str) or re.fullmatch(r"[0-9][0-9A-Za-z._-]*", version) is None or version != patch_id:
        raise ValueError(f"version / patch_id 不一致或为空：{version!r} / {patch_id!r}")
    # Match the host's acceptance range and required markers before packaging.
    if not 200_000 <= len(html) < 2_000_000:
        raise ValueError(f"app-index.html 文件大小 {len(html)} 不在 host 接受区间")
    text = html.decode("utf-8", errors="strict")
    for marker in ("私人音乐库", "/api/ann", "APP_VERSION"):
        if marker not in text:
            raise ValueError(f"app-index.html 缺少 host 标记 {marker!r}")
    for label, pattern, expected in (
        ("window.APP_VERSION", APP_VERSION_RE, version),
        ("window.PATCH_ID", PATCH_ID_RE, patch_id),
    ):
        found = pattern.findall(text)
        if not found or set(found) != {expected}:
            raise ValueError(f"{label}={found} 与 version.json {expected!r} 不一致")


def canonical_gzip(data: bytes) -> bytes:
    buf = io.BytesIO()
    # GzipFile explicitly fixes filename, mtime and OS header (255). Unlike
    # gzip.compress(..., mtime=0) on Python 3.11/3.12, it won't vary by OS.
    # Different zlib releases can still produce different valid streams.
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=9, mtime=0) as gz:
        gz.write(data)
    return buf.getvalue()


def atomic_write(path: Path, data: bytes):
    # Close before replace on Windows; only the candidate worktree is touched.
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(dir=path.parent, prefix=f".{path.name}.", delete=False) as out:
            tmp = Path(out.name)
            out.write(data)
        os.replace(tmp, path)
    finally:
        if tmp is not None:
            tmp.unlink(missing_ok=True)


def make_candidate(root=ROOT):
    root = Path(root)
    manifest_path = root / "version.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    html = lf((root / "app-index.html").read_bytes())
    validate_version_binding(html, manifest.get("version"), manifest.get("patch_id"))

    manifest["sha256"] = hashlib.sha256(html).hexdigest()
    # Preserve every existing compatibility/notes field, changing only sha256.
    manifest_raw = (json.dumps(manifest, ensure_ascii=False, indent=1) + "\n").encode("utf-8")
    compressed = canonical_gzip(html)
    site = canonical_gzip(lf((root / "index.html").read_bytes()))

    # Generate the complete candidate before replacing any public files.
    bundle = io.BytesIO()
    with zipfile.ZipFile(bundle, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, data in (
            ("app-index.html", html),
            ("app-index.html.gz", compressed),
            ("version.json", manifest_raw),
        ):
            info = zipfile.ZipInfo(name, date_time=(2027, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o600 << 16
            info.create_system = 0
            z.writestr(info, data, compresslevel=9)

    # The manifest is the last local switch. The review/merge must publish all
    # files together in one Git ref update (never push these writes piecemeal).
    atomic_write(root / "app-index.html.gz", compressed)
    atomic_write(root / "index-update.zip", bundle.getvalue())
    atomic_write(root / "index.html.gz", site)
    atomic_write(manifest_path, manifest_raw)
    return manifest, len(html), len(compressed), len(bundle.getvalue())


def main() -> int:
    try:
        manifest, html_size, gz_size, zip_size = make_candidate()
    except (OSError, ValueError, KeyError, AttributeError) as exc:
        print(f"FAIL: hotupdate candidate: {exc}", file=sys.stderr)
        return 1
    print(f"ok hotupdate {manifest['version']}: html={html_size} gz={gz_size} zip={zip_size}")
    print(f"   sha256={manifest['sha256']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
