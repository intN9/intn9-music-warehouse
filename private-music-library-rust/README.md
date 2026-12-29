# 私人音乐库（Rust 版）

不带数据源的壳 + 标注库。数据源是插件：网易云是第一个内置插件，
QQ 音乐 / Spotify 等按 [PLUGIN.md](PLUGIN.md) 写独立程序放进 `plugins/` 即可。

## 方案要点（为什么这样选）

- **不用 Tauri 硬交叉**：在 Linux 上打 Windows Tauri 包需要 MSVC/WebView2 工具链，
  官方不支持、极易卡死。改为**单文件 Rust exe**：内嵌界面与标注库
  （gzip 后约 7MB），双击启动本地服务并自动打开浏览器，包体十几 MB
  （Electron 便携版约 122MB）。界面与功能零改动复用：灵感库/专辑墙/标注专区/
  歌单/实体收藏/索引/总览/设置、三播放界面、无缝播放、无损下载、睡眠定时、
  播放设备、自动补标注三层全在内嵌前端里，本体实现它依赖的全部 `/api/*`。
- 后续若要真·原生窗口：在 Windows 上用 Tauri 包同一套前端+插件 crate 即可，
  插件契约（`crates/plugin-api`）不变。
- **插件两层**：Rust trait（内置）+ 外部进程 JSON-RPC（第三方，任意语言）。
  本体只依赖 `pml-plugin-api`，不依赖任何平台。
- **账号逻辑照定版**：无账号只留登录页；登录后构建个人库；退出清空；
  拉取失败明确报错，绝不拿内嵌数据冒充；标注只显示你自己收藏里的；
  cookie/token 只存本机 `data/`，按账号隔离，绝不回传前端。
- 图标纯黑单个白 N（已嵌 exe），软件名「私人音乐库」，包名 `PrivateMusicLibrary`。

## 结构

```
crates/plugin-api/       插件契约（trait + 数据形状 + JSON-RPC 类型）
crates/plugin-netease/   网易云插件（weapi 扫码、拉库、曲目、直链）
crates/plugin-discogs/   Discogs 实体收藏（用户名+token）
crates/host/             本体：本地服务、插件路由/发现、热更新、Deezer 补标注
assets/                  内嵌界面（index.html.gz，含标注库）、qrcode、图标
plugins/example-qqmusic/ 第三方插件骨架（未实现，照 PLUGIN.md 填）
PLUGIN.md                插件接口文档（公开）
```

## 运行（Windows）

解压后双击 `PrivateMusicLibrary.exe`，浏览器自动打开，扫码登录网易云。
数据（登录态、缓存、热更新文件）在 exe 同目录 `data/`；
放进 `plugins/` 的第三方数据源启动时自动发现。
已有实例在跑时再次双击只会打开已有页面，不起第二个。

## 构建

Linux 交叉编译 Windows exe（已验证路径）：

```bash
rustup target add x86_64-pc-windows-gnu
# 需要 mingw-w64（Debian/Ubuntu: apt install gcc-mingw-w64-x86-64）
./build-windows.sh        # 产物 dist/PrivateMusicLibrary.exe + zip
```

Windows 本机：装 Rust 后 `build-windows.ps1`（MSVC 目标，图标不嵌 exe、随包附带）。

界面/标注更新：替换 `assets/index.html.gz` 后重编译；
或用应用内热更新（五路镜像，覆盖文件落 `data/index.html`，与旧版一致）。
