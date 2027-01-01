# 从源码构建

结构：`private-music-library-tauri/`（Tauri 2 壳）依赖同级的
`private-music-library-rust/`（Rust host + 插件），两者须保持同级目录。

## Windows

前置：Rust stable、WebView2（Win10/11 一般自带）。

```powershell
cargo install tauri-cli --version "^2" --locked
cd private-music-library-tauri
cargo tauri build --no-bundle
# 产物：src-tauri/target/release/PrivateMusicLibrary.exe
```

与 CI（`.github/workflows/build-windows.yml`）完全相同的构建命令；
`main` 的 PR、打 `v*` tag、手动触发 workflow，或 `main` 源码/热更新变更，
都会在 GitHub Actions 公开构建。

## CI 还会跑的检查（本地可照跑）

```powershell
# 标注资产守卫：公开构建只能用空库占位（见 ANNOTATIONS.md）
# 前端：内联 script 语法 + index.html.gz 与源码一致（需 node）
python tools/check_frontend.py
python -m unittest discover -s tools -p test_hotupdate_pack.py
node --test tools/playback_regression.test.cjs
# Rust 单元测试（host + 全部插件 workspace）
cargo test --workspace --manifest-path private-music-library-rust/Cargo.toml
# Clippy（当前只报告警告、不拦截构建，见 workflow 注释）
cargo clippy --workspace --all-targets --manifest-path private-music-library-rust/Cargo.toml
# 构建后冒烟：产物存在且体积正常，并打印大小与 SHA-256
```

## 前端

前端源码是 `private-music-library-rust/assets/index.html`，
改完跑 `python tools/pack_frontend.py` 重新生成内嵌用的
`index.html.gz` 再构建；忘了打包，`tools/check_frontend.py` 会失败。

## 热更新发布

发布门禁、候选打包命令和完整包客户端方案见 [HOTUPDATE_RELEASE.md](HOTUPDATE_RELEASE.md)。
PR 必须先通过 lint/build/hotupdate-gate，再等 Muse 核证与老板验收批准才可合并发布。

## 标注库

公开源码内嵌空库占位，见 ANNOTATIONS.md。

## 代码签名

见 CODE_SIGNING_POLICY.md。SignPath Foundation 免费签名已申请、
等审批；批准前 CI 产物为 unsigned（首次运行 SmartScreen 可能拦截），
批准后只有 CI 从 tag 构建的产物才送签，本地自建二进制不签名。
