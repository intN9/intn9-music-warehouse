# 私人音乐库 Mac 版说明（mac-1 准备稿）

状态：准备阶段。本机是 Linux、无 Mac、无 Apple SDK，**还没有真出 Mac 二进制**，
不要把准备包当成 Mac 版软件发给别人。真正的 .app/.dmg 要在 macOS 上构建
（GitHub Actions macos runner，workflow 已备好在 `.github/workflows/build-mac.yml`，
按定版等最后决定版再上传 GitHub 触发）。

给测试者的大白话傻瓜说明在同目录 `MAC-测试说明.txt`（下载/安装/被拦截/
扫码登录/测什么，一步一行），发测试包时把这个 txt 一起发。

## 规格（已配置好）

- 形态：Tauri 2 重构版（与 Windows 重构版同一套代码），系统 WKWebView 渲染，
  Rust 后端本地服务 + SQLite 标注库按需查询，低内存口径与重构版一致。
- 架构：universal 包，一个包同时支持 Intel 与 Apple Silicon（M 系列）。
- 系统要求：macOS 11.0（Big Sur）及以上（`minimumSystemVersion: 11.0`）。
- 前端：与主版本 build58 同步瘦身生成，版本标识随构建。
- 图标：纯黑单个白 N，`icon.icns` 已由 icon.png 生成多尺寸
  （源图只有 256px，放大生成 512/1024 档，简单图形可接受；有高清源图后重生成）。
- 数据目录：`~/Library/Application Support/PrivateMusicLibrary/`
  （登录 cookie、缓存、下载都在这里，只存本机；不往 .app 包里写）。
- 窗口：无边框自绘窗口按钮，与主版本一致；Mac 原生红绿灯不显示，
  关闭/最小化用界面右上角按钮。

## 未签名包怎么打开（Gatekeeper）

内测包未做 Apple 签名和公证，从网上下载后 macOS 会拦，提示
「无法打开，因为无法验证开发者」或「已损坏」。这不是软件坏了，是系统对
未签名软件的默认拦截。两种打开方法，任选其一：

方法一（推荐，不用终端）：
1. 把 PrivateMusicLibrary.app 拖进「应用程序」文件夹。
2. 在「应用程序」里**右键（或 Control+点按）**图标 →「打开」。
3. 弹窗里再点「打开」。只需第一次这样，之后双击即可。

方法二（终端去隔离标记）：
```bash
xattr -dr com.apple.quarantine /Applications/PrivateMusicLibrary.app
```
然后正常双击打开。

注意：如果提示「已损坏，无法打开」，先用方法二去隔离再试；
还不行就是包下载不完整，重新下载。

## 签名与公证的限制（如实写）

- 正式签名 + 公证（用户双击直接开、无任何警告）需要 Apple Developer Program
  账号，**99 美元/年**，且必须在 macOS 上用 Xcode 工具链签名。
- 没有开发者账号就只能发未签名包，靠上面的右键打开/xattr 方法，无法绕过。
  自签名证书对 Gatekeeper 无效（和 Windows 自签名信任发布者不是一回事）。
- 以后买了账号：workflow 里已留好位置，在 GitHub 仓库 Secrets 配置
  `APPLE_CERTIFICATE` 等六项即可自动签名公证；`mac/entitlements.plist`
  已备好（网络客户端权限），签名时把 tauri.conf.json 里
  `bundle.macOS.entitlements` 指到它、`signingIdentity` 填证书名。

## 构建路径

1. 最后决定版上传 GitHub 时，把 `.github/workflows/build-mac.yml` 一起推
   （仓库需同时含 `private-music-library-tauri/` 与 `private-music-library-rust/`）。
2. 在 GitHub Actions 手动触发 build-mac，macos-14 runner 出 universal
   .app + .dmg，产物在该次运行的 Artifacts 里下载。
3. 下载后在真 Mac 上验收：右键打开、扫码登录、播放、下载、退出清空、
   内存占用。没在真机验收前不要对外宣称 Mac 版可用。

## 已知卡点

- Linux 本机无法交叉编译出 macOS 二进制（缺 Apple SDK 与链接器，
  Tauri 的 WKWebView 绑定必须在 macOS 上编），所以本机只做配置与代码兼容检查。
  实测记录（2026-12-28）：`rustup target add aarch64-apple-darwin` 成功，
  但 `cargo check --target aarch64-apple-darwin` 卡在依赖 ring 的 C 编译——
  本机 cc 不认 `-arch arm64`，换 clang 后仍因缺 macOS SDK 头文件失败。
  这是环境卡点不是代码问题；同一代码 Linux 本机 `cargo check` 通过。
  Mac 兼容性最终以 GitHub Actions macos runner 构建结果为准。
- `additional_browser_args`（WebView2 缓存上限）是 Windows 专属 API，
  已 cfg 隔离，Mac 上不调用；Mac 的 WKWebView 缓存由系统管理。
- 播放设备选择、睡眠定时等功能与主版本同步；Mac 上音频输出设备枚举
  走浏览器 API，WKWebView 支持程度需真机验收。
