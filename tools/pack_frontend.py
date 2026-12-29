#!/usr/bin/env python3
"""把 assets/index.html（前端源码）压成 assets/index.html.gz（host 内嵌用）。"""
import gzip, os
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
src = os.path.join(root, "private-music-library-rust", "assets", "index.html")
out = src + ".gz"
data = open(src, "rb").read()
with open(out, "wb") as f:
    f.write(gzip.compress(data, compresslevel=9, mtime=0))
print(f"wrote {out} ({os.path.getsize(out)} bytes)")
