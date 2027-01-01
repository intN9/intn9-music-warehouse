# 私人音乐库 · Private Music Library

为大批量管理个人歌曲而生：收藏成千上万首也管得住。软件是插件化的：本体只管整理，
每个音乐平台是一个插件，装上哪个平台，哪个平台的收藏就进同一个库。
现在已装网易云（扫码登录你自己的账号）和 Discogs（实体收藏）；
Spotify、Deezer 等有官方 API 的主流流媒体平台，都会以插件形式逐个加上；
QQ 音乐、Apple Music、YouTube Music 没有可用的公开 API，走外部插件接口并明说限制、不冒充官方。
不只网易云一家，插件接口公开。
软件自动分析你的收藏，你的歌自动带标注——BPM、Camelot 调性、情绪、能量、曲风逐首标注，
封面有描述有主色。歌再多，想找哪首一眼找到。轻量小巧，不占内存，开着听歌不拖电脑。

## 下载

- PC 版：[Release v1.02](https://github.com/intN9/intn9-music-warehouse/releases/tag/v1.02) 里的 [`PrivateMusicLibrary-win-x64.zip`](https://github.com/intN9/intn9-music-warehouse/releases/download/v1.02/PrivateMusicLibrary-win-x64.zip)（重构版，轻量低内存），免安装，解压双击扫码即用。
- 安卓版：同步迭代中。
- 网页版是展示页，真播放、真下载在 app 里。

### 版本号怎么看

两个号不是一回事，别混：

- **发布版 `v1.0x`**（如 v1.02）：对外发布的完整包版本，在
  [Releases](https://github.com/intN9/intn9-music-warehouse/releases) 下载，
  更新记录见 [CHANGELOG.md](CHANGELOG.md)。
- **界面 `buildNN`**（如 build63）：热更新界面的构建号，显示在软件里。
  界面小改走热更新、build 号往上走，不用重下完整包；只有本体大改才发新
  `v1.0x` 完整包。报 bug 时两个号都写上。

## 登录后会发生什么

1. 扫码登录，软件直连拉取你自己的收藏专辑和歌单，构建你的音乐库。登录信息只存本机。
2. 软件自动分析你的收藏，你的歌自动带标注。刚登录时标注可能不多——不是空的，
   标注会逐步补齐：BPM、调性、能量自动补（自动值会明确标记），
   情绪、曲风、封面描述可接自己的 AI 接口批量补（Key 只存本机）。
   总览页有标注进度卡，显示正在为你的库标注。
3. 没登录时什么都不显示；登录谁显示谁的收藏和标注，退出清空，不串号。

## 私人音乐库是什么

为大批量管理个人歌曲而生：插件壳本体只管整理，平台是插件。
扫码登录你自己的账号后，自动构建属于你自己的音乐库，你的收藏自动带标注。

## 核心功能

- 专辑墙 / 歌单 / 实体收藏（接入 Discogs 实现）
- 你的收藏自动带标注：BPM、调性、情绪、能量、曲风逐首标注，登录后自动分析、逐步补齐
- 封面描述与主色搜索
- 灵感推荐：同大类别主题轮换，手动换一批
- 七种播放界面：CDJ 碟机 / Apple Music / CD 播放器 / Material 3 / Fluent 2 / Spotify / 示波器
- 无缝播放、无损下载
- 标注逐步补齐：BPM/调性/能量自动补，情绪/曲风/封面描述可接 AI
- 插件化多平台：网易云、Discogs 已接入，Spotify/Deezer 等官方 API 平台以插件加上
- 热更新

## 功能

- **基础听歌**：搜没收藏过的歌、直接播放、收藏到歌单、收藏专辑都有。不是主打特色，
  但足够平替网易云桌面端日常听歌，同时贯彻标注特色。
- **标注找歌**：按 BPM / 调性 / 情绪 / 能量 / 曲风筛选排序，索引按歌手、曲风、情绪、封面颜色逛。
- **封面也能搜**：封面描述和主色分类，记不住歌名也能凭画面找到。
- **灵感库**：专辑展示墙 + 主题灵感歌曲，每批同一大类别，不自动换歌，手动换一批。
- **无缝无损**：整轨预载、采样级无缝衔接，默认最高无损，暂停继续加载，下载存 FLAC。
- **多种播放界面**：CDJ 碟机 / Apple Music / CD 播放器 / Material 3 / Fluent 2 / Spotify / 示波器，随时切换不断播。
- **实体收藏**：实体专辑通过接入 Discogs 实现，填 Discogs 用户名和个人 token（只存本机）同步 CD 和黑胶。
- **插件化多平台**：本体是管理器，平台是插件。已接入网易云、Discogs；Spotify、Deezer 等
  有官方 API 的主流平台都会以插件形式加上，QQ 音乐、Apple Music、YouTube Music 无可用公开 API，
  走外部插件接口并明说限制。多个平台的收藏进同一个库、同一套标注找歌。
- **热更新**：打开软件自动检查新版，提示更新内容但不强制；想更新去设置里检查更新，应用内下载带进度，不用反复下大包。

## AI 辅助标注说明

- BPM / 调性查公开数据库并经本地音频分析补齐，查不到就标未标注，绝不编造。
- 情绪、曲风、封面描述依赖 AI 批量标注；没有 AI 辅助时这部分不会自动生成，
  软件自动补的只有 BPM、调性、能量。
- AI 接入：可接任意 OpenAI 兼容接口（DeepSeek、通义、Kimi、GLM、OpenAI、Ollama）给你的歌批量标注，Key 只存本机，不经过任何服务器。

## 架构

不是纯网页：本体是 **Tauri 2 + Rust + 系统 WebView2 + SQLite**。

- `private-music-library-tauri/`：Tauri 2 桌面壳（窗口、系统集成），
  前端由系统 WebView 渲染，界面文件是构建生成的单文件产物。
- `private-music-library-rust/crates/host/`：Rust 本体——本地 HTTP 服务、
  插件路由、SQLite 标注库按需查询、AI 标注接入口、热更新校验。
- `private-music-library-rust/crates/plugin-api/`：数据源插件契约
  （`DataSource` trait + 外部插件 JSON-RPC 协议）。
- `crates/plugin-netease/`、`crates/plugin-streaming/`（Spotify / Deezer /
  SoundCloud / 哔哩哔哩 / QQ 音乐实验 / 酷狗实验）、`crates/plugin-discogs/`
  （实体收藏）：内置插件。
- 宣传页：https://intn9.github.io/intn9-music-warehouse/

## 加插件

新增音乐平台不用改本体：按
[`private-music-library-rust/PLUGIN.md`](private-music-library-rust/PLUGIN.md)
写一个独立程序 + `plugin.json`，放进软件目录的 `plugins/<id>/`，
本体启动自动发现，经 stdio JSON-RPC 调用（登录、拉库、曲目、播放、
搜索、歌词、收藏、OAuth 都可实现）。示例骨架在
`private-music-library-rust/plugins/example-qqmusic/`。
也可以在 `crates/` 里加 Rust crate 实现 `DataSource` trait 做内置插件。

## 源码与构建

源码公开（Apache-2.0，见 LICENSE），构建方法见 BUILDING.md，
标注库为空库占位、登录后在本机逐步补齐（见 ANNOTATIONS.md）。
AI 标注算法与指令见 `private-music-library-tauri/AI.md`：
按专辑查一次发行时间/发行公司/简短介绍，逐首定情绪/能量/曲风，
只信权威音乐站互相对比，查不到留空不编造。

## 隐私

没有自己的服务器、不收集数据：登录、标注、AI Key、Discogs token
全部只存本机，出网都是直连对应平台。细节见 [PRIVACY.md](PRIVACY.md)。

## AI 构建声明

本软件由维护者与 AI 编程助手协作开发，如实说明范围：

- **AI 生成/协助的部分**：Rust 本体与插件代码、单文件前端界面、
  构建脚本与 CI、本文档等大部分代码和文档由 AI 按维护者的规格
  编写和迭代；歌曲标注中的情绪/曲风/封面描述由 AI 批量生成
  （见上「AI 辅助标注说明」）。
- **人工的部分**：产品定义、功能取舍与界面规格由维护者拍板；
  每个版本由维护者真机验收（登录、播放、搜索、标注显示）后才发布，
  验收不过不发；代码签名请求由维护者逐个手动审批
  （见 [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)）。
- AI 写的代码不等于没人负责：公开源码、CI 公开构建，问题在
  Issues 报，维护者处理。

## Code signing policy

见 [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)。
SignPath Foundation 免费签名已申请、等审批；批准前 Windows 包为
unsigned，首次运行 SmartScreen 可能拦截，属正常现象。
