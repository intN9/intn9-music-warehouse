# Windows 本机构建（MSVC 目标）：装好 Rust (rustup) 后在工程根目录运行
$ErrorActionPreference = "Stop"
cargo build --release -p private-music-library
New-Item -ItemType Directory -Force dist\PrivateMusicLibrary\plugins | Out-Null
Copy-Item target\release\PrivateMusicLibrary.exe dist\PrivateMusicLibrary\
Copy-Item PLUGIN.md, README.md dist\PrivateMusicLibrary\
Copy-Item -Recurse plugins\example-qqmusic dist\PrivateMusicLibrary\plugins\
Copy-Item assets\icon.png dist\PrivateMusicLibrary\
Compress-Archive -Force dist\PrivateMusicLibrary dist\PrivateMusicLibrary-rust.zip
Get-Item dist\PrivateMusicLibrary\PrivateMusicLibrary.exe, dist\PrivateMusicLibrary-rust.zip |
  Select-Object Name, Length
