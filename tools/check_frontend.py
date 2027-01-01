#!/usr/bin/env python3
"""前端检查（CI 与本地共用）：

1. 抽取 assets/index.html 里全部内联 <script>，逐个 `node --check` 查语法。
2. 校验 assets/index.html.gz 解压后与 index.html 逐字节一致
   （host 内嵌的是 .gz；改了前端忘了跑 tools/pack_frontend.py 会在这里失败）。
3. 校验热更新根产物：app-index.html 的 window.APP_VERSION / window.PATCH_ID
   必须等于 version.json 的 version / patch_id；app-index.html.gz、index-update.zip
   必须与根目录文件逐字节一致（先跑 tools/pack_hotupdate.py）。

需要 PATH 里有 node。任一检查失败以非零码退出。
"""
import gzip
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile

for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
src = os.path.join(root, "private-music-library-rust", "assets", "index.html")
gz_path = src + ".gz"


def check_scripts(html, label):
    blocks = re.findall(r"<script(?![^>]*\bsrc=)[^>]*>(.*?)</script>", html, re.S)
    if not blocks:
        print(f"FAIL: {label} 里没找到内联 <script>", file=sys.stderr)
        return False
    for i, block in enumerate(blocks):
        with tempfile.NamedTemporaryFile(
            "w", suffix=".js", delete=False, encoding="utf-8"
        ) as f:
            f.write(block)
            path = f.name
        try:
            r = subprocess.run(
                ["node", "--check", path], capture_output=True, text=True
            )
        finally:
            os.unlink(path)
        if r.returncode != 0:
            print(f"FAIL: {label} 内联 script #{i} 语法错误\n{r.stderr}", file=sys.stderr)
            return False
    print(f"ok: {label} {len(blocks)} 个内联 script 语法检查通过")
    return True


def check_hotupdate(root):
    ver_path = os.path.join(root, "version.json")
    html_path = os.path.join(root, "app-index.html")
    gz_path = os.path.join(root, "app-index.html.gz")
    zip_path = os.path.join(root, "index-update.zip")
    try:
        ver_raw = open(ver_path, "rb").read().replace(b"\r\n", b"\n")
        ver = json.loads(ver_raw.decode("utf-8"))
        version = str(ver.get("version", ""))
        patch_id = str(ver.get("patch_id", ""))
        if not version or version != patch_id:
            print(f"FAIL: version.json 的 version/patch_id 不一致或为空：{version!r} / {patch_id!r}",
                  file=sys.stderr)
            return False
        html = open(html_path, "rb").read().replace(b"\r\n", b"\n")
        text = html.decode("utf-8")
        html_versions = re.findall(r"""window\.APP_VERSION\s*=\s*["']([^"']+)["']""", text)
        html_patches = re.findall(r"""window\.PATCH_ID\s*=\s*["']([^"']+)["']""", text)
        if not html_versions or set(html_versions) != {version}:
            print(f"FAIL: app-index.html 的 window.APP_VERSION={html_versions} "
                  f"与 version.json version={version!r} 不一致（热更新会卡在旧版本号）",
                  file=sys.stderr)
            return False
        if not html_patches or set(html_patches) != {version}:
            print(f"FAIL: app-index.html 的 window.PATCH_ID={html_patches} "
                  f"与 version.json patch_id={patch_id!r} 不一致（热更新会卡在旧版本号）",
                  file=sys.stderr)
            return False
        gz_data = open(gz_path, "rb").read()
        if gzip.decompress(gz_data) != html:
            print("FAIL: app-index.html.gz 解压后与 app-index.html 不一致，"
                  "先跑 python tools/pack_hotupdate.py", file=sys.stderr)
            return False
        with zipfile.ZipFile(zip_path) as z:
            if set(z.namelist()) != {"version.json", "app-index.html", "app-index.html.gz"}:
                print(f"FAIL: index-update.zip 条目异常：{z.namelist()}", file=sys.stderr)
                return False
            if z.read("version.json") != ver_raw:
                print("FAIL: index-update.zip 内 version.json 与根目录不一致", file=sys.stderr)
                return False
            if z.read("app-index.html") != html:
                print("FAIL: index-update.zip 内 app-index.html 与根目录不一致", file=sys.stderr)
                return False
            if z.read("app-index.html.gz") != gz_data:
                print("FAIL: index-update.zip 内 app-index.html.gz 与根目录不一致", file=sys.stderr)
                return False
    except Exception as e:
        print(f"FAIL: 热更新产物检查异常：{e}", file=sys.stderr)
        return False
    print(f"ok: 热更新产物一致，version/patch_id/APP_VERSION/PATCH_ID={version}")
    return True


def main() -> int:
    html = open(src, encoding="utf-8").read()
    if not check_scripts(html, "assets/index.html"):
        return 1

    packed = gzip.decompress(open(gz_path, "rb").read())
    if packed != html.encode("utf-8"):
        print(
            "FAIL: index.html.gz 与 index.html 不一致，"
            "先跑 python tools/pack_frontend.py 再提交",
            file=sys.stderr,
        )
        return 1
    print("ok: index.html.gz 与 index.html 一致")

    hot_html = open(os.path.join(root, "app-index.html"), encoding="utf-8").read()
    if not check_scripts(hot_html, "app-index.html"):
        return 1
    if not check_hotupdate(root):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
