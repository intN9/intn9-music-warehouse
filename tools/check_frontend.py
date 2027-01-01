#!/usr/bin/env python3
"""前端检查（CI 与本地共用）：

1. 抽取 assets/index.html 里全部内联 <script>，逐个 `node --check` 查语法。
2. 校验 assets/index.html.gz 解压后与 index.html 逐字节一致
   （host 内嵌的是 .gz；改了前端忘了跑 tools/pack_frontend.py 会在这里失败）。
3. 校验热更新根产物：app-index.html 的 window.APP_VERSION / window.PATCH_ID
   必须等于 version.json 的 version / patch_id，sha256 必须匹配解压后 HTML；
   app-index.html.gz、index-update.zip、宣传页 index.html.gz 必须与根目录文件一致。

需要 PATH 里有 node。任一检查失败以非零码退出。
"""
import argparse
import gzip
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile

from pack_hotupdate import lf, validate_version_binding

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
                ["node", "--check", path], capture_output=True, text=True,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)
            )
        finally:
            os.unlink(path)
        if r.returncode != 0:
            print(f"FAIL: {label} 内联 script #{i} 语法错误\n{r.stderr}", file=sys.stderr)
            return False
    print(f"ok: {label} {len(blocks)} 个内联 script 语法检查通过")
    return True


def check_hotupdate(root, require_raw_lf=False):
    ver_path = os.path.join(root, "version.json")
    html_path = os.path.join(root, "app-index.html")
    gz_path = os.path.join(root, "app-index.html.gz")
    zip_path = os.path.join(root, "index-update.zip")
    try:
        with open(ver_path, "rb") as f:
            ver_raw = lf(f.read())
        ver = json.loads(ver_raw.decode("utf-8"))
        version = ver.get("version")
        with open(html_path, "rb") as f:
            html_raw = f.read()
        html = lf(html_raw)
        # Windows developer checkouts may use CRLF; the published Git blob
        # (Linux CI checkout) must have LF because the host also tries raw HTML.
        if require_raw_lf and html_raw != html:
            raise ValueError("app-index.html Git blob 必须使用 LF；否则 raw HTML 与 sha256 不一致")
        validate_version_binding(html, version, ver.get("patch_id"))
        digest = ver.get("sha256")
        if not isinstance(digest, str) or re.fullmatch(r"[0-9a-f]{64}", digest) is None:
            raise ValueError("version.json 缺少有效的小写 SHA256")
        if digest != hashlib.sha256(html).hexdigest():
            raise ValueError("version.json sha256 与解压后规范化 HTML 不一致")
        with open(gz_path, "rb") as f:
            gz_data = f.read()
        if gzip.decompress(gz_data) != html:
            raise ValueError("app-index.html.gz 解压后与 app-index.html 不一致")
        with zipfile.ZipFile(zip_path) as z:
            names = z.namelist()
            if len(names) != 3 or set(names) != {"version.json", "app-index.html", "app-index.html.gz"}:
                raise ValueError(f"index-update.zip 条目异常：{names}")
            for name, expected in (
                ("version.json", ver_raw),
                ("app-index.html", html),
                ("app-index.html.gz", gz_data),
            ):
                if z.read(name) != expected:
                    raise ValueError(f"index-update.zip 内 {name} 与根目录不一致")
        with open(os.path.join(root, "index.html"), "rb") as f:
            site = lf(f.read())
        with open(os.path.join(root, "index.html.gz"), "rb") as f:
            if gzip.decompress(f.read()) != site:
                raise ValueError("宣传页 index.html.gz 与 index.html 不一致")
    except Exception as e:
        print(f"FAIL: 热更新产物验证失败：{e}；先跑 python tools/pack_hotupdate.py", file=sys.stderr)
        return False
    print(f"ok: 热更新产物一致，version/patch_id/APP_VERSION/PATCH_ID={version}, sha256={digest}")
    return True


def version_groups(version):
    # Same numeric-group ordering and zero-padding semantics as the Rust host.
    return tuple(int(part) for part in re.findall(r"[0-9]+", version))


def check_version_advance(root, base_ref):
    try:
        base_html = lf(subprocess.check_output(
            ["git", "show", f"{base_ref}:app-index.html"], cwd=root))
        base_manifest = json.loads(subprocess.check_output(
            ["git", "show", f"{base_ref}:version.json"], cwd=root))
        with open(os.path.join(root, "app-index.html"), "rb") as f:
            html = lf(f.read())
        with open(os.path.join(root, "version.json"), encoding="utf-8") as f:
            new_version = json.load(f)["version"]
        old_version = base_manifest["version"]
        old, new = version_groups(old_version), version_groups(new_version)
        if not old or not new:
            raise ValueError("基线或候选版本号无有效数字段")
        width = max(len(old), len(new))
        old += (0,) * (width - len(old))
        new += (0,) * (width - len(new))
        if new < old or (base_html != html and new <= old):
            raise ValueError(f"候选版本必须单调且改 HTML 必须升版本：{old_version} -> {new_version}")
    except (OSError, ValueError, TypeError, KeyError, subprocess.CalledProcessError) as e:
        print(f"FAIL: 热更新基线比较失败：{e}", file=sys.stderr)
        return False
    print(f"ok: 热更新版本基线 {old_version} -> {new_version}")
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-raw-lf", action="store_true", help="CI: require LF in raw published HTML")
    parser.add_argument("--base-ref", help="CI: compare against Git base SHA and require a new version when HTML changes")
    args = parser.parse_args()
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
    if not check_hotupdate(root, require_raw_lf=args.require_raw_lf):
        return 1
    if args.base_ref and not check_version_advance(root, args.base_ref):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
