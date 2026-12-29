#!/usr/bin/env python3
"""生成带 sha256 的热更新 version.json。

sha256 是 app-index.html 解压后内容的 SHA256 hex；host 端 update_apply
下载（解压）后、写入前会拿它校验，不匹配直接拒绝且不动本地文件。

用法：
  python3 make_version_json.py app-index.html --version 2026-12-29-61648.63 \
      --note "更新说明" --out version.json

不带 --out 时只把 JSON 打到 stdout，不写文件。
传入 .gz 时自动解压后算哈希（与 host 口径一致），并在 stderr 提示。
"""
import argparse
import gzip
import hashlib
import json
import re
import sys

APP_VERSION_RE = re.compile(r"""APP_VERSION\s*=\s*["']([^"']+)["']""")


def load_payload(path: str) -> bytes:
    with open(path, "rb") as f:
        raw = f.read()
    if path.endswith(".gz"):
        print(f"提示：{path} 是 gzip，已解压后计算 sha256", file=sys.stderr)
        return gzip.decompress(raw)
    return raw


def main() -> int:
    ap = argparse.ArgumentParser(description="生成带 sha256 的热更新 version.json")
    ap.add_argument("app_index", help="app-index.html 路径（传 .gz 会自动解压）")
    ap.add_argument("--version", required=True, help='版本号，如 2026-12-29-61648.63')
    ap.add_argument("--note", default="", help="更新说明")
    ap.add_argument("--optional", action=argparse.BooleanOptionalAction, default=True,
                    help="是否可选更新（默认 true，--no-optional 改为 false）")
    ap.add_argument("--annotated", type=int, default=None, help="可选：标注数量，写入 annotated 字段")
    ap.add_argument("--updated", default=None, help="可选：更新日期，写入 updated 字段")
    ap.add_argument("--out", default=None, help="输出路径；不带则只打印到 stdout")
    ap.add_argument("--allow-version-mismatch", action="store_true",
                    help="文件内 APP_VERSION 与 --version 不一致时仍生成（默认报错拦截）")
    args = ap.parse_args()

    try:
        data = load_payload(args.app_index)
    except (OSError, gzip.BadGzipFile) as e:
        print(f"错误：读不了 {args.app_index}：{e}", file=sys.stderr)
        return 1

    # 与 host 端 validate_update_payload 同一口径，提前拦住发不出去的包
    if not (200_000 <= len(data) < 2_000_000):
        print(f"错误：文件大小 {len(data)} 字节不在 host 接受区间 [200000, 2000000)，"
              "发出去也会被拒绝", file=sys.stderr)
        return 1
    text = data.decode("utf-8", errors="ignore")
    for marker in ("私人音乐库", "/api/ann", "APP_VERSION"):
        if marker not in text:
            print(f"错误：文件缺少标记 {marker!r}，host 会拒绝这个更新包", file=sys.stderr)
            return 1
    m = APP_VERSION_RE.search(text)
    file_version = m.group(1) if m else None
    if file_version != args.version and not args.allow_version_mismatch:
        print(f"错误：文件内 APP_VERSION={file_version!r} 与 --version {args.version!r} 不一致，"
              "先改对再生成（确要强行生成加 --allow-version-mismatch）", file=sys.stderr)
        return 1

    manifest = {
        "version": args.version,
        "sha256": hashlib.sha256(data).hexdigest(),
        "optional": args.optional,
        "note": args.note,
    }
    if args.annotated is not None:
        manifest["annotated"] = args.annotated
    if args.updated is not None:
        manifest["updated"] = args.updated

    out_text = json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            f.write(out_text)
        print(f"已写 {args.out}：version={manifest['version']} "
              f"sha256={manifest['sha256']}（{len(data)} 字节）")
    else:
        sys.stdout.write(out_text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
