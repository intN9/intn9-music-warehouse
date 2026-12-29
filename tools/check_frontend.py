#!/usr/bin/env python3
"""前端检查（CI 与本地共用）：

1. 抽取 assets/index.html 里全部内联 <script>，逐个 `node --check` 查语法。
2. 校验 assets/index.html.gz 解压后与 index.html 逐字节一致
   （host 内嵌的是 .gz；改了前端忘了跑 tools/pack_frontend.py 会在这里失败）。

需要 PATH 里有 node。任一检查失败以非零码退出。
"""
import gzip
import os
import re
import subprocess
import sys
import tempfile

for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
src = os.path.join(root, "private-music-library-rust", "assets", "index.html")
gz_path = src + ".gz"


def main() -> int:
    html = open(src, encoding="utf-8").read()

    blocks = re.findall(r"<script(?![^>]*\bsrc=)[^>]*>(.*?)</script>", html, re.S)
    if not blocks:
        print("FAIL: index.html 里没找到内联 <script>", file=sys.stderr)
        return 1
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
            print(f"FAIL: 内联 script #{i} 语法错误\n{r.stderr}", file=sys.stderr)
            return 1
    print(f"ok: {len(blocks)} 个内联 script 语法检查通过")

    packed = gzip.decompress(open(gz_path, "rb").read())
    if packed != html.encode("utf-8"):
        print(
            "FAIL: index.html.gz 与 index.html 不一致，"
            "先跑 python tools/pack_frontend.py 再提交",
            file=sys.stderr,
        )
        return 1
    print("ok: index.html.gz 与 index.html 一致")
    return 0


if __name__ == "__main__":
    sys.exit(main())
