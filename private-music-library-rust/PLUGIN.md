# 私人音乐库 · 数据源插件接口文档

本体（壳）不带数据源：它只有界面、标注库、播放器和插件路由。
每个音乐平台是一个**数据源插件**。网易云是第一个内置插件；
QQ 音乐、Spotify 等按本文档写一个独立程序放进 `plugins/` 即可，
**不需要改本体、不需要重新编译本体**。插件出事换插件，本体和标注库还在。

## 两种插件

| | 内置插件 | 外部插件（第三方） |
|---|---|---|
| 形式 | Rust crate，实现 `pml-plugin-api` 的 `DataSource` trait | 任意语言的可执行程序 + `plugin.json` |
| 例子 | `crates/plugin-netease` | `plugins/example-qqmusic/`（骨架） |
| 通信 | 进程内调用 | stdio JSON-RPC，一行一个 JSON |

外部插件目录结构（放在 exe 同目录的 `plugins/` 或数据目录的 `plugins/`）：

```
plugins/
  qqmusic/
    plugin.json
    qqmusic-plugin.exe      ← 你的程序（command 指向它）
```

`plugin.json`：

```json
{
  "id": "my-platform",
  "name": "我的平台",
  "version": "0.1.0",
  "capabilities": ["qr-login", "library", "album", "playlist", "stream", "download"],
  "command": "qqmusic-plugin.exe",
  "args": []
}
```

- `id` 全局唯一，不能与已有插件冲突。内置已占用：`netease`、`spotify`、
  `deezer`、`soundcloud`、`bilibili`、`qqmusic`、`kugou`；冲突的外部插件会被跳过并打日志。
- 本体启动时扫描并在日志/`GET /api/plugins` 列出发现的插件。
- 登录接口带插件参数：`GET /api/qr/key?plugin=my-platform`、
  `GET /api/qr/check?plugin=my-platform&key=...`。不带参数默认网易云。
  OAuth 插件走 `GET /api/plugin-auth?plugin=<id>&clientId=...&clientSecret=...`
  （用户自带应用凭据，只存本机），回调 `GET /api/plugin-callback?plugin=<id>`。
  登录成功后 session 绑定该插件，后续拉库/播放全部路由到它。

## JSON-RPC 协议

本体每次调用 spawn 一次插件进程（工作目录 = 插件目录）：

- stdin 写一行请求，stdout 读一行响应，然后本体结束进程。插件应尽快响应后退出。
- stderr 是日志通道，本体透传到自己的日志；**绝不把凭据打到 stderr**。
- 超时：登录类 20 秒，library 120 秒，playlist 60 秒，其余 30 秒。超时本体杀进程并明确报错。

请求：

```json
{"id": 1, "method": "library", "params": {"credential": "<登录时存下的凭据>", "uid": "12345"}}
```

响应（成功 / 失败二选一；`error` 是给用户看的中文文案，要说清怎么办）：

```json
{"id": 1, "result": {"albums": [...], "playlists": [...]}}
{"id": 1, "error": "QQ音乐登录已失效，请重新扫码"}
```

## 方法一览

| method | params | result |
|---|---|---|
| `qr_key` | `{}` | `{"key": "..."}` 申请扫码登录 key |
| `qr_check` | `{"key"}` | 见下 |
| `account` | `{"credential"}` | `{"uid","nickname","avatar"}` 或 `null`（失效） |
| `library` | `{"credential","uid"}` | `{"albums":[...],"playlists":[...]}` |
| `album_tracks` | `{"credential","albumId"}` | `[[id, 歌名, 艺人], ...]` |
| `playlist_tracks` | `{"credential","playlistId"}` | `[{id,name,artists,album,albumId,pic}, ...]` |
| `song_url` | `{"credential","songId","br"}` | `{"url","type","br","size"}`，无音源 `url` 为空串 |
| `album_ids`（可选） | `{"credential","uid"}` | `["专辑id", ...]`，不实现则本体从 library 推导 |
| `search_online`（可选） | `{"credential","q"}` | `{"songs":[{id,name,artists,album,albumId,pic}],"albums":[...]}` |
| `search_song`（可选） | `{"credential","name","artist"}` | `{"id":"..."}` 精确匹配，没有给 `null` |
| `lyric`（可选） | `{"credential","songId"}` | `{"lrc":"..."}`，没有歌词给空串 |
| `favorite`（可选） | `{"credential","kind","id","target"}` | `null`；kind=song-like/song-playlist/album |
| `oauth_url`（可选） | `{"clientId","redirect","state"}` | `{"url":"https://..."}` 授权页 |
| `oauth_exchange`（可选） | `{"code","clientId","clientSecret","redirect"}` | `{"credential":"...","account":{"uid","nickname","avatar"}}` |

可选方法不实现就返回 `error` 说明不支持，本体原样报错、不冒充。
注意本体当前路由：`collect`（加歌单/新建隐私歌单/收藏专辑歌单）与
`scrobble`（听歌上报）只走网易云内置插件，外部插件暂不经这两条；
全局搜索与歌词也走网易云。外部插件的搜索走 `/api/search-online`
（当前登录插件），收藏走 `/api/favorite`（当前登录插件）。

`qr_check` result 语义（与网易云对齐，外部插件映射到同一组 code）：

```json
{"code": 801, "message": "等待扫码"}
{"code": 803, "credential": "<cookie/token 串>", "account": {"uid": "123", "nickname": "昵称", "avatar": "https://..."}}
```

code：800 二维码过期 / 801 等待扫码 / 802 已扫码待确认 / 803 登录成功。
**803 必须同时给 credential 和已确认的 account**，确认不了账号就返回 error，
本体绝不建 session（防串号）。二维码内容拼法由插件约定并写在插件自己的 README 里
（网易云为 `https://music.163.com/login?codekey=<key>`，前端已内置；
新插件接入登录界面时需在前端加对应拼法，本体路由已通用）。

## 数据形状（与前端契约一致）

- 专辑：`[专辑名, 艺人, 曲目数, 封面, "", 专辑id]`
  封面可以是完整 URL（`https://...`，前端直接用）或网易云 CDN 后缀
  （`xxx/yyy.jpg`，前端拼 `https://p2.music.126.net/`）。第三方插件请给完整 URL。
- 歌单：`{"id": 123, "name": "歌单名", "count": 42, "cover": "封面同上"}`
- 专辑曲目：`[[歌曲id, "歌名", "艺人"], ...]`
- 歌单曲目：`[{"id":1,"name":"歌名","artists":"艺人","album":"专辑名","albumId":2,"pic":"封面"}]`
- id 可以是数字或字符串，但同一插件内要稳定；标注按歌曲 id 对应，
  跨平台 id 不同则对应不到已有标注（走自动补标注），这是预期行为。

## 铁律（插件作者必须遵守）

1. **凭据只存用户本机**：credential 由本体存 session 文件（本机 data 目录），
   只在调用时传给插件自己。插件不得把凭据发往平台官方接口以外的任何地方，
   不得落盘到插件目录以外、不得打日志。
2. **失败明确报错，绝不冒充**：拉库失败返回 `error` 说明原因；
   真·零收藏才返回空 albums/playlists。无音源 `url` 给空串，不要给试听片段冒充完整版。
3. **登录谁显示谁**：library 只返回该 credential 对应账号的数据；
   账号核对（account）发现 uid 变化时本体自动清缓存。
4. **不做自动化播放刷记录、不改用户已有歌单**；新建歌单一律隐私（如插件提供该能力）。
5. 标注（BPM/调性/情绪/能量/风格）是本体的事，插件只供数据源，不要在插件里编造标注。

## 本体 HTTP 接口（前端契约，插件作者不用实现）

`GET /api/ping` · `GET /api/plugins` · `GET /api/qr/key|check` · `GET /api/logout`
`GET /api/library?async=1` + `GET /api/library/progress?id=`（秒进缓存+渐进同步）
`GET /api/album?id=` · `GET /api/playlist?id=` · `GET /api/stream?id=&br=`（Range 透传）
`GET /api/download?id=&name=`（无损）· `POST /api/annotate`（Deezer 补 BPM）
`GET|POST /api/discogs`（实体收藏，用户名+token）· `POST|GET /api/stats`
`GET /api/update/check|progress` · `POST /api/update/apply`（热更新界面+标注）
未登录时除 ping/qr/update/annotate 外全部 401——无账号什么都不显示。

## 内置插件（与源码注册表一致）

软件定位是插件壳，数据源可插拔。`crates/host` 启动时注册：
- 网易云音乐（`netease`）：扫码登录，完整播放/下载/搜索/歌词/收藏/听歌上报。
- Spotify（`spotify`）：官方 OAuth + Web API，用户自带应用 Client ID/Secret。
  拉收藏专辑/歌单/曲目；官方不给完整音源，试听为 30 秒 preview。
- Deezer（`deezer`）：官方 OAuth + API，用户自带 App ID/Secret。同上 preview。
- SoundCloud（`soundcloud`）：官方 OAuth，收藏/歌单/播放。
- 哔哩哔哩（`bilibili`）：扫码/UID 登录，收藏夹与播放；与网易云歌曲严格区分，
  不加网易云歌单、不上报网易云听歌记录。
- QQ 音乐（`qqmusic`，实验）：扫码/cookie 登录，收藏/歌单；无官方公开 API，
  随时可能失效，不冒充官方支持。
- 酷狗音乐（`kugou`，实验）：cookie 登录骨架，能力有限。
- Discogs（`plugin-discogs`）：实体收藏同步，不是播放数据源。
Apple Music / YouTube Music 无可用公开 API 接个人库+音源，
按本文外部插件协议自接，本体不冒充内置支持。
新增平台优先写外部插件（不用改本体）；要做内置则在
`private-music-library-rust/crates/` 加 crate 实现 `DataSource` trait，
并在 host 注册表里注册 id。
