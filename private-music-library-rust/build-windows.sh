#!/usr/bin/env bash
# Linux 交叉编译 Windows exe（mingw-w64），产物 dist/PrivateMusicLibrary.exe + zip
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
rustup target add x86_64-pc-windows-gnu >/dev/null
command -v x86_64-w64-mingw32-gcc >/dev/null || {
  echo "缺 mingw-w64：Debian/Ubuntu 执行 apt install gcc-mingw-w64-x86-64" >&2; exit 1; }
cargo build --release --target x86_64-pc-windows-gnu -p private-music-library
mkdir -p dist/PrivateMusicLibrary/plugins
cp target/x86_64-pc-windows-gnu/release/PrivateMusicLibrary.exe dist/PrivateMusicLibrary/
cp PLUGIN.md README.md dist/PrivateMusicLibrary/
cp -r plugins/example-qqmusic dist/PrivateMusicLibrary/plugins/
cp assets/icon.png dist/PrivateMusicLibrary/
cd dist && rm -f PrivateMusicLibrary-rust.zip && zip -qr PrivateMusicLibrary-rust.zip PrivateMusicLibrary
ls -lh PrivateMusicLibrary/PrivateMusicLibrary.exe PrivateMusicLibrary-rust.zip
