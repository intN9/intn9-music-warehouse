//! 私人音乐库 · 数据源插件接口
//!
//! 本体（壳）只依赖本 crate 定义的契约，不依赖任何具体平台。
//! 网易云是第一个内置插件（`pml-plugin-netease`）；第三方数据源
//! （QQ 音乐 / Spotify / …）按 `PLUGIN.md` 写独立可执行程序，
//! 放进 `plugins/<id>/` 即可被本体发现并通过 JSON-RPC 调用，
//! 无需改本体、无需重新编译本体。
//!
//! 约定（与现有前端契约一致，见 PLUGIN.md「数据形状」）：
//! - 专辑数组元素：`[专辑名, 艺人, 曲目数, 封面后缀或完整URL, 描述, 专辑id]`
//! - 歌单对象：`{id, name, count, cover}`
//! - 专辑曲目：`[[歌曲id, 歌名, 艺人], ...]`
//! - 歌单曲目：`[{id, name, artists, album, albumId, pic}, ...]`
//! - 凭据（cookie/token）只存用户本机、只传给对应插件，绝不回传前端、绝不进日志。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub type Result<T> = std::result::Result<T, PluginError>;

#[derive(Debug, Clone)]
pub struct PluginError(pub String);
impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}", self.0) }
}
impl std::error::Error for PluginError {}
impl From<String> for PluginError { fn from(s: String) -> Self { Self(s) } }
impl From<&str> for PluginError { fn from(s: &str) -> Self { Self(s.to_string()) } }
pub fn err<T>(msg: impl Into<String>) -> Result<T> { Err(PluginError(msg.into())) }

/// 插件清单：内置插件在代码里返回，外部插件写在 `plugins/<id>/plugin.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,                 // 全局唯一，如 "netease" / "qqmusic"
    pub name: String,               // 显示名，如 "网易云音乐"
    pub version: String,
    #[serde(default)]
    pub capabilities: Vec<String>,  // qr-login / oauth-login / cookie-login / uid-login / library / album /
    // playlist / stream / download / preview / search / lyric / favorite
    /// 外部插件专用：可执行文件相对路径（相对插件目录）；内置插件为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub uid: String,        // 平台内用户 id（字符串，兼容非数字 id）
    pub nickname: String,
    #[serde(default)]
    pub avatar: String,
}

/// 扫码登录一步的结果。code 语义与网易云一致，外部插件映射到同一组：
/// 800 二维码过期 / 801 等待扫码 / 802 已扫码待确认 / 803 登录成功。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrCheck {
    pub code: i64,
    #[serde(default)]
    pub message: String,
    /// 仅 code==803 时有值：凭据（cookie/token 串）+ 已确认的账号。
    /// 本体拿到后只存本机 session，绝不把 credential 发给前端。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryProgress {
    pub stage: String,
    pub page: u64,
    pub albums: u64,
    pub total: u64,
}

/// 个人库：albums / playlists 的形状见 crate 文档。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Library {
    pub albums: Vec<Value>,
    pub playlists: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SongUrl {
    pub url: String,   // 空串 = 无音源（本体明确报错，不冒充）
    #[serde(default)]
    pub r#type: String, // flac / mp3 / …
    #[serde(default)]
    pub br: u64,
    #[serde(default)]
    pub size: u64,
}

/// 数据源插件契约。所有方法同步阻塞，本体在工作线程里调用。
/// `credential` 是该插件自己的凭据（登录时存下的 cookie/token），
/// 本体不解析、不跨插件传递。
pub trait DataSource: Send + Sync {
    fn manifest(&self) -> Manifest;

    /// 申请扫码登录 key；前端用 key 拼二维码内容（拼法由插件在 PLUGIN.md 约定，
    /// 网易云为 `https://music.163.com/login?codekey=<key>`）。
    fn qr_key(&self) -> Result<String>;
    fn qr_check(&self, key: &str) -> Result<QrCheck>;
    /// 用凭据核对当前账号；失效返回 Ok(None)，网络错误返回 Err（本体不因此踢人）。
    fn account(&self, credential: &str) -> Result<Option<Account>>;

    /// 拉个人库（收藏专辑 + 歌单）。`on_progress` 可多次调用汇报进度与
    /// 已拉到的部分数据（渐进同步：先到先显）；最终返回完整库。
    /// 拉取失败必须 Err 明确报错，绝不返回空库冒充成功（真·零收藏除外，
    /// 那时 albums/playlists 均空且无错误——本体据此与失败区分）。
    fn library(
        &self,
        credential: &str,
        uid: &str,
        on_progress: &(dyn Fn(LibraryProgress, Option<Library>) + Sync),
    ) -> Result<Library>;

    /// 专辑曲目：`[[id, name, artists], ...]`
    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>>;
    /// 歌单曲目：`[{id,name,artists,album,albumId,pic}, ...]`
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>>;
    /// 播放/下载直链。br 为目标码率（320000 播放、999000 无损下载）。
    fn song_url(&self, credential: &str, song_id: &str, br: u64) -> Result<SongUrl>;

    /// 跨平台互补：按歌名+艺人精确搜索本平台歌曲 id。默认不支持。
    fn search_song(&self, _credential: &str, _name: &str, _artist: &str) -> Result<Option<String>> {
        Ok(None)
    }

    /// 歌词 LRC 文本。默认无。
    fn lyric(&self, _credential: &str, _song_id: &str) -> Result<String> { Ok(String::new()) }
    /// 在线搜歌（未收藏的也能搜）：返回 {songs:[{id,name,artists,album,albumId,pic}],albums:[...]}
    fn search_online(&self, _credential: &str, _q: &str) -> Result<Value> {
        err("当前平台不支持在线搜索")
    }
    /// 收藏：kind=song-like|song-playlist|album，target=歌单 id（song-playlist 时）
    fn favorite(&self, _credential: &str, _kind: &str, _id: &str, _target: &str) -> Result<()> {
        err("当前平台不支持收藏操作")
    }
    /// 听歌上报（scrobble）：真实播放才报，played_secs 为实际播放秒数。
    fn scrobble(&self, _credential: &str, _song_id: &str, _source_id: &str,
                _played_secs: u64) -> Result<()> {
        err("当前平台不支持听歌上报")
    }
    /// 收藏操作（前端 /api/collect 的 action 透传）：加歌单/新建隐私歌单/收藏专辑歌单/喜欢。
    /// uid 为当前账号 uid（校验歌单归属用，订阅的歌单绝不改动）。
    fn collect(&self, _credential: &str, _uid: &str, _body: &Value) -> Result<Value> {
        err("当前平台不支持收藏操作")
    }

    /// OAuth 登录（Spotify/Deezer 等）：返回授权页 URL。默认不支持。
    fn oauth_url(&self, _client_id: &str, _redirect: &str, _state: &str) -> Result<String> {
        err("该插件不支持 OAuth 登录")
    }
    /// OAuth 回调换凭据：返回 (credential, 已确认账号)。
    fn oauth_exchange(&self, _code: &str, _client_id: &str, _client_secret: &str,
                      _redirect: &str) -> Result<(String, Account)> {
        err("该插件不支持 OAuth 登录")
    }

    /// 收藏专辑 id 列表（标注统计用）。默认实现走 library()，插件可覆写走轻量接口。
    fn album_ids(&self, credential: &str, uid: &str) -> Result<Vec<String>> {
        let lib = self.library(credential, uid, &|_, _| {})?;
        Ok(lib.albums.iter()
            .filter_map(|a| a.get(5).map(|v| match v {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => String::new(),
            }))
            .filter(|s| !s.is_empty())
            .collect())
    }
}

/// 外部插件 JSON-RPC 协议（stdio，一行一个 JSON，见 PLUGIN.md）。
pub mod rpc {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    #[derive(Debug, Serialize, Deserialize)]
    pub struct Request {
        pub id: u64,
        pub method: String, // qr_key/qr_check/account/library/album_tracks/playlist_tracks/song_url/
        // album_ids/search_song/lyric/search_online/favorite/oauth_url/oauth_exchange
        #[serde(default)]
        pub params: Value,
    }
    #[derive(Debug, Serialize, Deserialize)]
    pub struct Response {
        pub id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub error: Option<String>,
    }
}
