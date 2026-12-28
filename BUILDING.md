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

与 CI（`.github/workflows/build-windows.yml`）完全相同的命令；
打 `v*` tag 或手动触发 workflow 都会在 GitHub Actions 公开构建。

## 前端

前端源码是 `private-music-library-rust/assets/index.html`，
改完跑 `python tools/pack_frontend.py` 重新生成内嵌用的
`index.html.gz` 再构建。

## 标注库

公开源码内嵌空库占位，见 ANNOTATIONS.md。

## 代码签名

见 CODE_SIGNING_POLICY.md。本地自建二进制不签名；
正式包由 CI 构建后送签。
