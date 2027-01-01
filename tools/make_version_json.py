#!/usr/bin/env python3
"""生成带 sha256 的热更新 version.json。

sha256 是 app-index.html 解压后内容的 SHA256 hex；host 端 update_apply
下载（解压）后、写入前会拿它校验，不匹配直接拒绝且不动本地文件。

用法：
  python3 make_version_json.py app-index.html --version 2026-12-29-61648.63 \
      --note "更新说明" --out version.json

不带 --out 时只把 JSON 打到 stdout，不写文件。
正式候选应优先用 tools/pack_hotupdate.py，以保留 min/base/max 等现有字段并重建配套产物。
传入 .gz 时自动解压后算哈希（与 host 口径一致），并在 stderr 提示。
"""
import argparse
import gzip
import hashlib
import json
import sys

from pack_hotupdate import lf, validate_version_binding


def load_payload(path: str) -> bytes:
    with open(path, "rb") as f:
        raw = f.read()
    if path.endswith(".gz"):
        print(f"提示：{path} 是 gzip，已解压后计算 sha256", file=sys.stderr)
        return lf(gzip.decompress(raw))
    return lf(raw)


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
                    help="旧参数，已禁用；不再允许绕过版本一致性")
    args = ap.parse_args()

    try:
        data = load_payload(args.app_index)
    except (OSError, gzip.BadGzipFile) as e:
        print(f"错误：读不了 {args.app_index}：{e}", file=sys.stderr)
        return 1

    if args.allow_version_mismatch:
        print("错误：已禁用 --allow-version-mismatch，必须修正版本后再生成。", file=sys.stderr)
        return 1
    try:
        validate_version_binding(data, args.version, args.version)
    except ValueError as e:
        print(f"错误：{e}", file=sys.stderr)
        return 1

    manifest = {
        "version": args.version,
        "patch_id": args.version,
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
