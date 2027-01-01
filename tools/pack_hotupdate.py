#!/usr/bin/env python3
"""按根目录 app-index.html / version.json 重建热更新产物。

产物：
  app-index.html.gz  —— LF 规范化后的 app-index.html，gzip level 9、mtime=0（确定性）
  index-update.zip   —— 含 version.json / app-index.html / app-index.html.gz，与工作树一致

同时校验版本号三处一致：version.json 的 version/patch_id，以及 app-index.html 里
window.APP_VERSION / window.PATCH_ID。任何不一致直接失败，避免把“界面还是旧版号”
的包发到 main（.140/.141 热更新失效的根因）。
"""
import gzip
import json
import os
import re
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HTML = os.path.join(ROOT, "app-index.html")
GZ = os.path.join(ROOT, "app-index.html.gz")
VER = os.path.join(ROOT, "version.json")
ZIP = os.path.join(ROOT, "index-update.zip")

APP_VERSION_RE = re.compile(r"""window\.APP_VERSION\s*=\s*["']([^"']+)["']""")
PATCH_ID_RE = re.compile(r"""window\.PATCH_ID\s*=\s*["']([^"']+)["']""")


def lf(data: bytes) -> bytes:
    return data.replace(b"\r\n", b"\n")


def load_checked():
    ver_raw = lf(open(VER, "rb").read())
    ver = json.loads(ver_raw.decode("utf-8"))
    version = str(ver.get("version", ""))
    patch_id = str(ver.get("patch_id", ""))
    if not version or version != patch_id:
        raise SystemExit(f"version.json 的 version/patch_id 不一致或为空：{version!r} / {patch_id!r}")

    html = lf(open(HTML, "rb").read())
    text = html.decode("utf-8")
    html_versions = APP_VERSION_RE.findall(text)
    html_patches = PATCH_ID_RE.findall(text)
    if not html_versions or set(html_versions) != {version}:
        raise SystemExit(
            f"app-index.html 的 window.APP_VERSION={html_versions} 与 version.json version={version!r} 不一致")
    if not html_patches or set(html_patches) != {version}:
        raise SystemExit(
            f"app-index.html 的 window.PATCH_ID={html_patches} 与 version.json patch_id={patch_id!r} 不一致")
    return ver, ver_raw, html


def main() -> int:
    ver, ver_raw, html = load_checked()
    gz = gzip.compress(html, compresslevel=9, mtime=0)
    with open(GZ, "wb") as f:
        f.write(gz)

    def info(name):
        zi = zipfile.ZipInfo(name, date_time=(2027, 1, 1, 0, 0, 0))
        zi.compress_type = zipfile.ZIP_DEFLATED
        zi.external_attr = 0o600 << 16
        zi.create_system = 0
        return zi

    with zipfile.ZipFile(ZIP, "w") as z:
        z.writestr(info("version.json"), ver_raw)
        z.writestr(info("app-index.html"), html)
        z.writestr(info("app-index.html.gz"), gz)

    print(f"ok hotupdate {ver['version']}: html={len(html)} gz={len(gz)} zip={os.path.getsize(ZIP)}")
    print(f"   notes={ver.get('notes', '')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
