//! 主流流媒体数据源插件：Spotify / Deezer（官方 API）。
//!
//! 定位：软件是插件壳，数据源可插拔。网易云是第一个插件；
//! Spotify/Deezer 走各自官方 OAuth + Web API，用户用自己在平台
//! 开发者后台建的应用 Client ID/Secret 登录，凭据只存本机。
//!
//! 诚实限制（官方 API 决定，不冒充）：
//! - Spotify 官方 API 不提供完整音源直链，只有 30 秒 preview；
//!   本插件用于拉个人库/歌单/标注找歌，试听为 preview 并明确标注。
//! - Deezer 同理只有 30 秒 preview。
//! - QQ 音乐 / Apple Music / YouTube Music 无可用公开 API 接个人库+音源，
//!   走外部插件接口（PLUGIN.md），不在此冒充内置支持。
use pml_plugin_api::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}
fn get_json(url: &str, token: &str) -> Result<Value> {
    let resp = agent().get(url).set("Authorization", &format!("Bearer {token}"))
        .call().map_err(|e| PluginError(format!("平台接口请求失败：{e}")))?;
    let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
    serde_json::from_str(&text).map_err(|_| PluginError("平台接口返回不是 JSON".into()))
}
fn b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// 字符串 id（Spotify）映射成前端要的数字 id，映射表存本机 data 目录。
fn id_map_file(platform: &str) -> PathBuf {
    let dir = std::env::var("PML_DATA_DIR").map(PathBuf::from).unwrap_or_else(|_| {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.join("data")))
            .unwrap_or_else(|| PathBuf::from("data"))
    });
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("idmap-{platform}.json"))
}
static IDMAP: Mutex<Option<HashMap<String, HashMap<String, String>>>> = Mutex::new(None);
fn num_id(platform: &str, sid: &str) -> u64 {
    if let Ok(n) = sid.parse::<u64>() { return n; }
    let mut guard = IDMAP.lock().unwrap();
    let all = guard.get_or_insert_with(HashMap::new);
    let map = all.entry(platform.to_string()).or_insert_with(|| {
        std::fs::read_to_string(id_map_file(platform))
            .ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    // FNV-1a 哈希做数字 id，冲突时靠映射表校验
    let mut h: u64 = 0xcbf29ce484222325;
    for b in sid.bytes() { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); }
    let mut id = h & 0x1f_ffff_ffff_ffff;
    while map.get(&id.to_string()).map(|v| v != sid).unwrap_or(false) { id += 1; }
    if map.insert(id.to_string(), sid.to_string()).is_none() {
        let _ = std::fs::write(id_map_file(platform),
            serde_json::to_string(map).unwrap_or_default());
    }
    id
}
fn str_id(platform: &str, nid: &str) -> String {
    let mut guard = IDMAP.lock().unwrap();
    let all = guard.get_or_insert_with(HashMap::new);
    let map = all.entry(platform.to_string()).or_insert_with(|| {
        std::fs::read_to_string(id_map_file(platform))
            .ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    map.get(nid).cloned().unwrap_or_else(|| nid.to_string())
}

fn cred_token(credential: &str) -> String {
    serde_json::from_str::<Value>(credential).ok()
        .and_then(|v| v.get("access_token").and_then(|t| t.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| credential.to_string())
}

// ---------------- Spotify ----------------
pub struct SpotifyPlugin;
impl DataSource for SpotifyPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "spotify".into(), name: "Spotify".into(), version: "0.1.0".into(),
            capabilities: vec!["oauth-login".into(), "library".into(), "album".into(),
                "playlist".into(), "preview".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> { err("Spotify 用 OAuth 登录，请在登录页选 Spotify") }
    fn qr_check(&self, _key: &str) -> Result<QrCheck> { err("Spotify 用 OAuth 登录") }
    fn oauth_url(&self, client_id: &str, redirect: &str, state: &str) -> Result<String> {
        if client_id.is_empty() { return err("先填你在 Spotify 开发者后台建的应用 Client ID"); }
        Ok(format!("https://accounts.spotify.com/authorize?response_type=code&client_id={}&redirect_uri={}&state={}&scope={}",
            enc(client_id), enc(redirect), enc(state),
            enc("user-library-read playlist-read-private playlist-read-collaborative user-read-private")))
    }
    fn oauth_exchange(&self, code: &str, client_id: &str, client_secret: &str,
                      redirect: &str) -> Result<(String, Account)> {
        use base64::Engine;
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("{client_id}:{client_secret}"));
        let resp = agent().post("https://accounts.spotify.com/api/token")
            .set("Authorization", &format!("Basic {basic}"))
            .send_form(&[("grant_type", "authorization_code"), ("code", code),
                         ("redirect_uri", redirect)])
            .map_err(|e| PluginError(format!("Spotify 换 token 失败（检查 Client ID/Secret）：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| PluginError("Spotify token 返回异常".into()))?;
        let token = v.get("access_token").and_then(|t| t.as_str())
            .ok_or_else(|| PluginError("Spotify 没返回 access_token".into()))?.to_string();
        let me = get_json("https://api.spotify.com/v1/me", &token)?;
        let account = Account {
            uid: me.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            nickname: me.get("display_name").and_then(|x| x.as_str()).unwrap_or("Spotify").to_string(),
            avatar: me.pointer("/images/0/url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        };
        if account.uid.is_empty() { return err("Spotify 登录成功但未能确认账号"); }
        Ok((json!({"access_token": token,
                   "refresh_token": v.get("refresh_token").cloned().unwrap_or(Value::Null)}).to_string(),
            account))
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        match get_json("https://api.spotify.com/v1/me", &cred_token(credential)) {
            Ok(me) => Ok(Some(Account {
                uid: me.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                nickname: me.get("display_name").and_then(|x| x.as_str()).unwrap_or("Spotify").to_string(),
                avatar: me.pointer("/images/0/url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })),
            Err(e) if e.0.contains("401") => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn library(&self, credential: &str, _uid: &str,
               on_progress: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let token = cred_token(credential);
        let mut albums = Vec::new();
        let mut url = Some("https://api.spotify.com/v1/me/albums?limit=50".to_string());
        while let Some(u) = url {
            let page = get_json(&u, &token)?;
            for item in page.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let a = &item["album"];
                let sid = a.get("id").and_then(|x| x.as_str()).unwrap_or("");
                albums.push(json!([
                    a.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    a.pointer("/artists/0/name").and_then(|x| x.as_str()).unwrap_or(""),
                    a.get("total_tracks").and_then(|x| x.as_u64()).unwrap_or(0),
                    a.pointer("/images/0/url").and_then(|x| x.as_str()).unwrap_or(""),
                    "", num_id("spotify", sid),
                ]));
            }
            on_progress(LibraryProgress { stage: "albums".into(), page: 0,
                albums: albums.len() as u64, total: 0 }, None);
            url = page.get("next").and_then(|x| x.as_str()).map(|s| s.to_string());
            if albums.len() > 10000 { break; }
        }
        let mut playlists = Vec::new();
        let mut url = Some("https://api.spotify.com/v1/me/playlists?limit=50".to_string());
        while let Some(u) = url {
            let page = get_json(&u, &token)?;
            for p in page.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let sid = p.get("id").and_then(|x| x.as_str()).unwrap_or("");
                playlists.push(json!({
                    "id": num_id("spotify", sid),
                    "name": p.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    "count": p.pointer("/tracks/total").and_then(|x| x.as_u64()).unwrap_or(0),
                    "cover": p.pointer("/images/0/url").and_then(|x| x.as_str()).unwrap_or(""),
                }));
            }
            url = page.get("next").and_then(|x| x.as_str()).map(|s| s.to_string());
        }
        Ok(Library { albums, playlists })
    }
    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>> {
        let token = cred_token(credential);
        let sid = str_id("spotify", album_id);
        let page = get_json(&format!("https://api.spotify.com/v1/albums/{sid}/tracks?limit=50"), &token)?;
        Ok(page.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().map(|t| {
            json!([num_id("spotify", t.get("id").and_then(|x| x.as_str()).unwrap_or("")),
                   t.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                   t.pointer("/artists/0/name").and_then(|x| x.as_str()).unwrap_or("")])
        }).collect())
    }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let token = cred_token(credential);
        let sid = str_id("spotify", playlist_id);
        let mut out = Vec::new();
        let mut url = Some(format!("https://api.spotify.com/v1/playlists/{sid}/tracks?limit=100"));
        while let Some(u) = url {
            let page = get_json(&u, &token)?;
            for item in page.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let t = &item["track"];
                if t.is_null() { continue; }
                out.push(json!({
                    "id": num_id("spotify", t.get("id").and_then(|x| x.as_str()).unwrap_or("")),
                    "name": t.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                    "artists": t.pointer("/artists/0/name").and_then(|x| x.as_str()).unwrap_or(""),
                    "album": t.pointer("/album/name").and_then(|x| x.as_str()).unwrap_or(""),
                    "albumId": num_id("spotify", t.pointer("/album/id").and_then(|x| x.as_str()).unwrap_or("")),
                    "pic": t.pointer("/album/images/0/url").and_then(|x| x.as_str()).unwrap_or(""),
                }));
            }
            url = page.get("next").and_then(|x| x.as_str()).map(|s| s.to_string());
            if out.len() > 5000 { break; }
        }
        Ok(out)
    }
    fn song_url(&self, credential: &str, song_id: &str, _br: u64) -> Result<SongUrl> {
        // 官方 API 无完整音源：只有 30 秒 preview，明确标注不冒充整首
        let token = cred_token(credential);
        let sid = str_id("spotify", song_id);
        let t = get_json(&format!("https://api.spotify.com/v1/tracks/{sid}"), &token)?;
        match t.get("preview_url").and_then(|x| x.as_str()) {
            Some(u) if !u.is_empty() => Ok(SongUrl {
                url: u.to_string(), r#type: "preview".into(), br: 96000, size: 0 }),
            _ => Ok(SongUrl::default()),
        }
    }
}

// ---------------- Deezer ----------------
pub struct DeezerPlugin;
impl DeezerPlugin {
    fn api(&self, path: &str, credential: &str) -> Result<Value> {
        let token = cred_token(credential);
        let sep = if path.contains('?') { "&" } else { "?" };
        let resp = agent().get(&format!("https://api.deezer.com{path}{sep}access_token={}", enc(&token)))
            .call().map_err(|e| PluginError(format!("Deezer 接口请求失败：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| PluginError("Deezer 返回不是 JSON".into()))?;
        if let Some(e) = v.get("error") {
            return err(format!("Deezer 接口错误：{}", e.get("message").and_then(|x| x.as_str()).unwrap_or("")));
        }
        Ok(v)
    }
}
impl DataSource for DeezerPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "deezer".into(), name: "Deezer".into(), version: "0.1.0".into(),
            capabilities: vec!["oauth-login".into(), "library".into(), "album".into(),
                "playlist".into(), "preview".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> { err("Deezer 用 OAuth 登录，请在登录页选 Deezer") }
    fn qr_check(&self, _key: &str) -> Result<QrCheck> { err("Deezer 用 OAuth 登录") }
    fn oauth_url(&self, client_id: &str, redirect: &str, state: &str) -> Result<String> {
        if client_id.is_empty() { return err("先填你在 Deezer 开发者后台建的应用 App ID"); }
        Ok(format!("https://connect.deezer.com/oauth/auth.php?app_id={}&redirect_uri={}&perms=basic_access,offline_access,manage_library&state={}",
            enc(client_id), enc(redirect), enc(state)))
    }
    fn oauth_exchange(&self, code: &str, client_id: &str, client_secret: &str,
                      _redirect: &str) -> Result<(String, Account)> {
        let url = format!("https://connect.deezer.com/oauth/access_token.php?app_id={}&secret={}&code={}&output=json",
            enc(client_id), enc(client_secret), enc(code));
        let resp = agent().get(&url).call()
            .map_err(|e| PluginError(format!("Deezer 换 token 失败（检查 App ID/Secret）：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| PluginError("Deezer token 返回异常".into()))?;
        let token = v.get("access_token").and_then(|t| t.as_str())
            .ok_or_else(|| PluginError("Deezer 没返回 access_token".into()))?.to_string();
        let cred = json!({"access_token": token}).to_string();
        let account = self.account(&cred)?.ok_or_else(|| PluginError("Deezer 登录成功但未能确认账号".into()))?;
        Ok((cred, account))
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        match self.api("/user/me", credential) {
            Ok(me) => Ok(Some(Account {
                uid: me.get("id").map(|x| x.to_string().trim_matches('"').to_string()).unwrap_or_default(),
                nickname: me.get("name").and_then(|x| x.as_str()).unwrap_or("Deezer").to_string(),
                avatar: me.get("picture_medium").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })),
            Err(e) if e.0.contains("OAuth") || e.0.contains("token") => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn library(&self, credential: &str, _uid: &str,
               on_progress: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let mut albums = Vec::new();
        let mut index = 0;
        loop {
            let page = self.api(&format!("/user/me/albums?limit=100&index={index}"), credential)?;
            let items = page.get("data").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            if items.is_empty() { break; }
            for a in &items {
                albums.push(json!([
                    a.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                    a.pointer("/artist/name").and_then(|x| x.as_str()).unwrap_or(""),
                    a.get("nb_tracks").and_then(|x| x.as_u64()).unwrap_or(0),
                    a.get("cover_big").and_then(|x| x.as_str()).unwrap_or(""),
                    "", a.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                ]));
            }
            on_progress(LibraryProgress { stage: "albums".into(), page: 0,
                albums: albums.len() as u64, total: 0 }, None);
            index += items.len();
            if page.get("next").is_none() || albums.len() > 10000 { break; }
        }
        let page = self.api("/user/me/playlists?limit=100", credential)?;
        let playlists = page.get("data").and_then(|x| x.as_array()).cloned().unwrap_or_default()
            .iter().map(|p| json!({
                "id": p.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                "name": p.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                "count": p.get("nb_tracks").and_then(|x| x.as_u64()).unwrap_or(0),
                "cover": p.get("picture_big").and_then(|x| x.as_str()).unwrap_or(""),
            })).collect();
        Ok(Library { albums, playlists })
    }
    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>> {
        let page = self.api(&format!("/album/{album_id}/tracks?limit=100"), credential)?;
        Ok(page.get("data").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().map(|t| {
            json!([t.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                   t.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                   t.pointer("/artist/name").and_then(|x| x.as_str()).unwrap_or("")])
        }).collect())
    }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let page = self.api(&format!("/playlist/{playlist_id}/tracks?limit=500"), credential)?;
        Ok(page.get("data").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().map(|t| {
            json!({
                "id": t.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                "name": t.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                "artists": t.pointer("/artist/name").and_then(|x| x.as_str()).unwrap_or(""),
                "album": t.pointer("/album/title").and_then(|x| x.as_str()).unwrap_or(""),
                "albumId": t.pointer("/album/id").and_then(|x| x.as_u64()).unwrap_or(0),
                "pic": t.pointer("/album/cover_big").and_then(|x| x.as_str()).unwrap_or(""),
            })
        }).collect())
    }
    fn song_url(&self, credential: &str, song_id: &str, _br: u64) -> Result<SongUrl> {
        let t = self.api(&format!("/track/{song_id}"), credential)?;
        match t.get("preview").and_then(|x| x.as_str()) {
            Some(u) if !u.is_empty() => Ok(SongUrl {
                url: u.to_string(), r#type: "preview".into(), br: 96000, size: 0 }),
            _ => Ok(SongUrl::default()),
        }
    }
}

// ---------------- SoundCloud（官方 API） ----------------
pub struct SoundCloudPlugin;
impl SoundCloudPlugin {
    fn api(&self, path: &str, credential: &str) -> Result<Value> {
        get_json(&format!("https://api.soundcloud.com{path}"), &cred_token(credential))
    }
}
impl DataSource for SoundCloudPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "soundcloud".into(), name: "SoundCloud".into(), version: "0.1.0".into(),
            capabilities: vec!["oauth-login".into(), "library".into(), "playlist".into(), "stream".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> { err("SoundCloud 用 OAuth 登录") }
    fn qr_check(&self, _k: &str) -> Result<QrCheck> { err("SoundCloud 用 OAuth 登录") }
    fn oauth_url(&self, client_id: &str, redirect: &str, state: &str) -> Result<String> {
        if client_id.is_empty() { return err("先填 SoundCloud 应用 Client ID"); }
        Ok(format!("https://secure.soundcloud.com/authorize?client_id={}&redirect_uri={}&response_type=code&state={}",
            enc(client_id), enc(redirect), enc(state)))
    }
    fn oauth_exchange(&self, code: &str, client_id: &str, client_secret: &str, redirect: &str)
        -> Result<(String, Account)> {
        let resp = agent().post("https://secure.soundcloud.com/oauth/token")
            .send_form(&[("grant_type", "authorization_code"), ("client_id", client_id),
                         ("client_secret", client_secret), ("redirect_uri", redirect), ("code", code)])
            .map_err(|e| PluginError(format!("SoundCloud 换 token 失败：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| PluginError("SoundCloud token 返回异常".into()))?;
        let token = v.get("access_token").and_then(|t| t.as_str())
            .ok_or_else(|| PluginError("SoundCloud 没返回 access_token".into()))?.to_string();
        let cred = json!({"access_token": token}).to_string();
        let account = self.account(&cred)?.ok_or_else(|| PluginError("SoundCloud 未能确认账号".into()))?;
        Ok((cred, account))
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        match self.api("/me", credential) {
            Ok(me) => Ok(Some(Account {
                uid: me.get("id").map(|x| x.to_string().trim_matches('"').to_string()).unwrap_or_default(),
                nickname: me.get("username").and_then(|x| x.as_str()).unwrap_or("SoundCloud").to_string(),
                avatar: me.get("avatar_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })),
            Err(e) if e.0.contains("401") => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn library(&self, credential: &str, _uid: &str,
               _p: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let likes = self.api("/me/likes/tracks?limit=200", credential).unwrap_or(json!([]));
        let albums = likes.as_array().cloned().unwrap_or_default().iter().map(|t| json!([
            t.get("title").and_then(|x| x.as_str()).unwrap_or(""),
            t.pointer("/user/username").and_then(|x| x.as_str()).unwrap_or(""),
            1, t.get("artwork_url").and_then(|x| x.as_str()).unwrap_or(""),
            "", t.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
        ])).collect();
        let pls = self.api("/me/playlists?limit=100", credential).unwrap_or(json!([]));
        let playlists = pls.as_array().cloned().unwrap_or_default().iter().map(|p| json!({
            "id": p.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
            "name": p.get("title").and_then(|x| x.as_str()).unwrap_or(""),
            "count": p.get("track_count").and_then(|x| x.as_u64()).unwrap_or(0),
            "cover": p.get("artwork_url").and_then(|x| x.as_str()).unwrap_or(""),
        })).collect();
        Ok(Library { albums, playlists })
    }
    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>> {
        let t = self.api(&format!("/tracks/{album_id}"), credential)?;
        Ok(vec![json!([t.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
            t.get("title").and_then(|x| x.as_str()).unwrap_or(""),
            t.pointer("/user/username").and_then(|x| x.as_str()).unwrap_or("")])])
    }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let p = self.api(&format!("/playlists/{playlist_id}"), credential)?;
        Ok(p.get("tracks").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().map(|t| json!({
            "id": t.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
            "name": t.get("title").and_then(|x| x.as_str()).unwrap_or(""),
            "artists": t.pointer("/user/username").and_then(|x| x.as_str()).unwrap_or(""),
            "album": "", "albumId": 0,
            "pic": t.get("artwork_url").and_then(|x| x.as_str()).unwrap_or(""),
        })).collect())
    }
    fn song_url(&self, credential: &str, song_id: &str, _br: u64) -> Result<SongUrl> {
        let t = self.api(&format!("/tracks/{song_id}"), credential)?;
        if t.get("streamable").and_then(|x| x.as_bool()) == Some(false) {
            return Ok(SongUrl::default());
        }
        // 官方 stream 接口 302 到音频，本体代理跟随
        Ok(SongUrl { url: format!("https://api.soundcloud.com/tracks/{song_id}/stream"),
            r#type: "mp3".into(), br: 128000, size: 0 })
    }
}

// ---------------- 哔哩哔哩（公开收藏接口，填 UID） ----------------
pub struct BilibiliPlugin;
impl BilibiliPlugin {
    fn api(&self, url: &str) -> Result<Value> { self.api_cookie(url, "") }
    fn api_cookie(&self, url: &str, cookie: &str) -> Result<Value> {
        let resp = agent().get(url)
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .set("Referer", "https://www.bilibili.com/")
            .set("Cookie", cookie)
            .call().map_err(|e| PluginError(format!("B站接口请求失败：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| PluginError("B站返回不是 JSON".into()))?;
        if v.get("code").and_then(|c| c.as_i64()) != Some(0) {
            return err(format!("B站接口错误：{}",
                v.get("message").and_then(|x| x.as_str()).unwrap_or("未知")));
        }
        Ok(v.get("data").cloned().unwrap_or(json!({})))
    }
}

fn wbi_sign(cookie:&str, params:&mut Vec<(String,String)>, plugin:&BilibiliPlugin)->String{
    let nav=plugin.api_cookie("https://api.bilibili.com/x/web-interface/nav",cookie).unwrap_or(json!({}));
    let img=nav.pointer("/wbi_img/img_url").and_then(|x|x.as_str()).unwrap_or("");
    let sub=nav.pointer("/wbi_img/sub_url").and_then(|x|x.as_str()).unwrap_or("");
    let key_of=|u:&str|u.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("").to_string();
    let raw=format!("{}{}",key_of(img),key_of(sub));
    const TAB:[usize;64]=[46,47,18,2,53,8,23,32,15,50,10,31,58,3,45,35,27,43,5,49,33,9,42,19,29,28,14,39,12,38,41,13,37,48,7,16,24,55,40,61,26,17,0,1,60,51,30,4,22,25,54,21,56,59,6,63,57,62,11,36,20,34,44,52];
    let mixin:String=TAB.iter().filter_map(|&i|raw.chars().nth(i)).collect::<String>().chars().take(32).collect();
    let wts=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_secs()).unwrap_or(0);
    params.push(("wts".into(),wts.to_string()));
    params.sort();
    let q=params.iter().map(|(k,v)|format!("{}={}",k,v)).collect::<Vec<_>>().join("&");
    format!("{:x}",md5::compute(format!("{}{}",q,mixin)))
}

impl DataSource for BilibiliPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "bilibili".into(), name: "哔哩哔哩".into(), version: "0.1.0".into(),
            capabilities: vec!["qr-login".into(), "uid-login".into(), "library".into(), "playlist".into(), "stream".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> {
        // 生成与轮询必须带同一套 cookie（buvid 等），否则轮询判二维码失效
        // 先访问主页种 buvid，生成/轮询全程同一套 cookie
        let seed = agent().get("https://www.bilibili.com/")
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call().ok();
        let mut cookie: Vec<String> = seed.as_ref()
            .map(|r| r.all("set-cookie").iter()
                .filter_map(|c| c.split(';').next().map(|kv| kv.trim().to_string())).collect())
            .unwrap_or_default();
        let resp = agent().get("https://passport.bilibili.com/x/passport-login/web/qrcode/generate")
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .set("Referer", "https://www.bilibili.com/")
            .set("Cookie", &cookie.join("; "))
            .call().map_err(|e| PluginError(format!("B站二维码获取失败：{e}")))?;
        for c in resp.all("set-cookie") {
            if let Some(kv) = c.split(';').next() {
                let kv = kv.trim().to_string();
                let name = kv.split('=').next().unwrap_or("").to_string();
                cookie.retain(|x| !x.starts_with(&format!("{name}=")));
                cookie.push(kv);
            }
        }
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|_| PluginError("B站二维码返回异常".into()))?;
        let d = v.get("data").cloned().unwrap_or(json!({}));
        let url = d.get("url").and_then(|x| x.as_str()).unwrap_or("");
        let key = d.get("qrcode_key").and_then(|x| x.as_str()).unwrap_or("");
        if url.is_empty() || key.is_empty() { return err("B站二维码获取失败"); }
        Ok(format!("{key}|{url}|{}", cookie.join("; ")))
    }
    fn qr_check(&self, k: &str) -> Result<QrCheck> {
        let mut parts = k.splitn(3, '|');
        let key = parts.next().unwrap_or(k);
        let _url = parts.next().unwrap_or("");
        let cookie = parts.next().unwrap_or("");
        let resp = agent().get(&format!(
            "https://passport.bilibili.com/x/passport-login/web/qrcode/poll?qrcode_key={key}"))
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .set("Referer", "https://www.bilibili.com/")
            .set("Cookie", cookie)
            .call().map_err(|e| PluginError(format!("B站扫码状态查询失败：{e}")))?;
        let resp_cookie: Vec<String> = resp.all("set-cookie").iter()
            .filter_map(|c| c.split(';').next().map(|kv| kv.trim().to_string())).collect();
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|_| PluginError("B站扫码返回异常".into()))?;
        let d = v.get("data").cloned().unwrap_or(json!({}));
        let code = d.get("code").and_then(|x| x.as_i64()).unwrap_or(-1);
        let msg = d.get("message").and_then(|x| x.as_str()).unwrap_or("").to_string();
        match code {
            0 => {
                let url = d.get("url").and_then(|x| x.as_str()).unwrap_or("");
                let mut cookie = String::new();
                if let Some(qs) = url.split('?').nth(1) {
                    for pair in qs.split('&') {
                        let name = pair.split('=').next().unwrap_or("");
                        if ["SESSDATA", "bili_jct", "DedeUserID", "DedeUserID__ckMd5", "sid"]
                            .contains(&name) {
                            if !cookie.is_empty() { cookie.push_str("; "); }
                            cookie.push_str(pair);
                        }
                    }
                }
                if !cookie.contains("SESSDATA") {
                    // 登录 cookie 也可能在轮询响应头里
                    for kv in &resp_cookie {
                        let name = kv.split('=').next().unwrap_or("");
                        if ["SESSDATA", "bili_jct", "DedeUserID", "DedeUserID__ckMd5", "sid"]
                            .contains(&name) {
                            if !cookie.is_empty() { cookie.push_str("; "); }
                            cookie.push_str(kv);
                        }
                    }
                }
                if !cookie.contains("SESSDATA") {
                    return err("B站扫码成功但没拿到登录态，请重试");
                }
                let cred = json!({"access_token": cookie}).to_string();
                let account = self.account(&cred)?;
                Ok(QrCheck { code: 803, message: "登录成功".into(),
                    credential: Some(cred), account })
            }
            86101 => Ok(QrCheck { code: 801, message: msg, credential: None, account: None }),
            86090 => Ok(QrCheck { code: 802, message: msg, credential: None, account: None }),
            86038 => Ok(QrCheck { code: 800, message: msg, credential: None, account: None }),
            _ => err(format!("B站扫码状态异常：{msg}")),
        }
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        let token = cred_token(credential);
        if token.contains("SESSDATA") {
            let d = self.api_cookie("https://api.bilibili.com/x/web-interface/nav", &token)?;
            if d.get("isLogin").and_then(|x| x.as_bool()) != Some(true) { return Ok(None); }
            return Ok(Some(Account {
                uid: d.get("mid").map(|x| x.to_string()).unwrap_or_default(),
                nickname: d.get("uname").and_then(|x| x.as_str()).unwrap_or("B站用户").to_string(),
                avatar: d.get("face").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            }));
        }
        let uid = token;
        let d = self.api(&format!("https://api.bilibili.com/x/web-interface/card?mid={uid}"))?;
        Ok(Some(Account { uid,
            nickname: d.pointer("/card/name").and_then(|x| x.as_str()).unwrap_or("B站用户").to_string(),
            avatar: d.pointer("/card/face").and_then(|x| x.as_str()).unwrap_or("").to_string() }))
    }
    fn library(&self, credential: &str, _uid: &str,
               _p: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let token = cred_token(credential);
        let uid = if token.contains("DedeUserID=") {
            token.split(';').map(|p| p.trim())
                .find_map(|p| p.strip_prefix("DedeUserID=").map(|v| v.to_string()))
                .unwrap_or_default()
        } else { token.clone() };
        let d = self.api_cookie(&format!(
            "https://api.bilibili.com/x/v3/fav/folder/created/list-all?up_mid={uid}"), &token)?;
        let mut playlists: Vec<Value> = d.get("list").and_then(|x| x.as_array())
            .cloned().unwrap_or_default().iter().map(|f| json!({
                "id": f.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                "name": f.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                "count": f.get("media_count").and_then(|x| x.as_u64()).unwrap_or(0),
                "cover": f.get("cover").and_then(|x| x.as_str()).unwrap_or(""),
            })).collect();
        // 订阅的收藏夹/合集（音理音理式媒体库）
        for pn in 1..=5 {
            let c = match self.api_cookie(&format!(
                "https://api.bilibili.com/x/v3/fav/folder/collected/list?pn={pn}&ps=20&up_mid={uid}&platform=web"),
                &token) { Ok(v) => v, Err(_) => break };
            let list = c.get("list").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            if list.is_empty() { break; }
            for f in &list {
                let ftype = f.get("type").and_then(|x| x.as_u64()).unwrap_or(0);
                let upper = f.pointer("/upper/mid").and_then(|x| x.as_u64()).unwrap_or(0);
                let fid = f.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
                playlists.push(json!({
                    "id": if ftype == 21 { json!(format!("season:{upper}:{fid}")) } else { json!(fid) },
                    "name": f.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                    "count": f.get("media_count").and_then(|x| x.as_u64()).unwrap_or(0),
                    "cover": f.get("cover").and_then(|x| x.as_str()).unwrap_or(""),
                }));
            }
        }
        Ok(Library { albums: vec![], playlists })
    }
    fn album_tracks(&self, _c: &str, _id: &str) -> Result<Vec<Value>> { Ok(vec![]) }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let cookie = cred_token(credential);
        if let Some(rest) = playlist_id.strip_prefix("season:") {
            let mut it = rest.split(':');
            let mid = it.next().unwrap_or("0");
            let season_id = it.next().unwrap_or("0");
            let mut tracks = Vec::new();
            for pn in 1..=20 {
                let d = self.api_cookie(&format!(
                    "https://api.bilibili.com/x/polymer/web-space/seasons_archives_list?mid={mid}&season_id={season_id}&sort_reverse=false&page_num={pn}&page_size=30"),
                    &cookie)?;
                let archives = d.pointer("/archives").and_then(|x| x.as_array())
                    .cloned().unwrap_or_default();
                if archives.is_empty() { break; }
                for m in &archives {
                    tracks.push(json!({
                        "id": m.get("aid").and_then(|x| x.as_u64()).unwrap_or(0),
                        "name": m.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                        "artists": "",
                        "album": "",
                        "albumId": 0,
                        "pic": m.get("pic").and_then(|x| x.as_str()).unwrap_or(""),
                    }));
                }
            }
            return Ok(tracks);
        }
        let mut out = Vec::new();
        for pn in 1..=10 {
            let d = self.api_cookie(&format!(
                "https://api.bilibili.com/x/v3/fav/resource/list?media_id={playlist_id}&pn={pn}&ps=20&platform=web"), &cookie)?;
            let medias = d.get("medias").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            if medias.is_empty() { break; }
            for m in &medias {
                out.push(json!({
                    "id": m.get("id").and_then(|x| x.as_u64()).unwrap_or(0),
                    "name": m.get("title").and_then(|x| x.as_str()).unwrap_or(""),
                    "artists": m.pointer("/upper/name").and_then(|x| x.as_str()).unwrap_or(""),
                    "album": "", "albumId": 0,
                    "pic": m.get("cover").and_then(|x| x.as_str()).unwrap_or(""),
                }));
            }
        }
        Ok(out)
    }
    fn song_url(&self, credential: &str, song_id: &str, _br: u64) -> Result<SongUrl> {
        // 收藏视频当歌听：先取第一分P cid，再取 DASH 音频轨
        let cookie = cred_token(credential);
        let view = self.api_cookie(&format!(
            "https://api.bilibili.com/x/web-interface/view?aid={song_id}"), &cookie).unwrap_or(json!({}));
        let bvid = view.get("bvid").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let pages = self.api_cookie(&format!(
            "https://api.bilibili.com/x/player/pagelist?aid={song_id}"), &cookie)?;
        let cid = pages.as_array().and_then(|a| a.first())
            .and_then(|p| p.get("cid")).and_then(|c| c.as_u64()).unwrap_or(0);
        let mut params=vec![("bvid".into(),bvid.clone()),("cid".into(),cid.to_string()),
            ("qn".into(),"64".into()),("fnval".into(),"4048".into()),("fourk".into(),"1".into())];
        let wrid=wbi_sign(&cookie,&mut params,self);
        let qs=params.iter().map(|(k,v)|format!("{}={}",k,v)).collect::<Vec<_>>().join("&");
        let mut d = self.api_cookie(&format!(
            "https://api.bilibili.com/x/player/wbi/playurl?{qs}&w_rid={wrid}"),
            &cookie).unwrap_or(json!({}));
        if d.pointer("/dash/audio/0/baseUrl").is_none() && d.pointer("/durl/0/url").is_none() {
            d = self.api_cookie(&format!(
                "https://api.bilibili.com/x/player/playurl?bvid={bvid}&cid={cid}&qn=64&fnval=1"),
                &cookie).unwrap_or(json!({}));
        }
        let audio = d.pointer("/dash/audio/0/baseUrl").and_then(|x| x.as_str())
            .or_else(|| d.pointer("/durl/0/url").and_then(|x| x.as_str()));
        match audio {
            Some(u) => Ok(SongUrl { url: u.to_string(), r#type: "m4a".into(), br: 128000, size: 0 }),
            None => Ok(SongUrl::default()),
        }
    }
}

// ---------------- QQ音乐 / 酷狗（无官方 API，用户 cookie 实验插件） ----------------
pub struct QqMusicPlugin;
impl QqMusicPlugin {
    fn api(&self, url: &str, credential: &str) -> Result<Value> {
        let resp = agent().get(url)
            .set("Cookie", &cred_token(credential))
            .set("Referer", "https://y.qq.com/")
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call().map_err(|e| PluginError(format!("QQ音乐接口请求失败：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        serde_json::from_str(&text).map_err(|_| PluginError("QQ音乐返回不是 JSON（cookie 可能失效）".into()))
    }
    fn uin(&self, credential: &str) -> String {
        for part in cred_token(credential).split(';') {
            let part = part.trim();
            if let Some(v) = part.strip_prefix("uin=o") { return v.to_string(); }
            if let Some(v) = part.strip_prefix("uin=") { return v.trim_start_matches('o').to_string(); }
        }
        String::new()
    }
}
impl DataSource for QqMusicPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "qqmusic".into(), name: "QQ音乐（实验）".into(), version: "0.1.0".into(),
            capabilities: vec!["qr-login".into(), "cookie-login".into(), "library".into(), "playlist".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> {
        // QQ 互联扫码：取二维码图片地址 + qrsig（轮询用）
        let resp = agent().get("https://ssl.ptlogin2.qq.com/ptqrshow?appid=716027609&e=2&l=M&s=3&d=72&v=4&t=0.1&daid=383&pt_3rd_aid=100497308")
            .set("Referer", "https://xui.ptlogin2.qq.com/cgi-bin/xlogin?appid=716027609&daid=383")
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call().map_err(|e| PluginError(format!("QQ二维码获取失败：{e}")))?;
        let qrsig = resp.all("set-cookie").iter()
            .find_map(|c| c.split(';').next().and_then(|kv| kv.strip_prefix("qrsig="))
                .map(|v| v.to_string()))
            .ok_or_else(|| PluginError("QQ二维码没返回 qrsig".into()))?;
        use std::io::Read;
        let mut bytes = Vec::new();
        resp.into_reader().take(200_000).read_to_end(&mut bytes)
            .map_err(|e| PluginError(e.to_string()))?;
        Ok(format!("qqqr:{qrsig}|data:image/png;base64,{}", b64(&bytes)))
    }
    fn qr_check(&self, k: &str) -> Result<QrCheck> {
        let qrsig = k.strip_prefix("qqqr:").unwrap_or(k);
        // ptqrtoken = hash33(qrsig)
        let mut hash: i64 = 0;
        for c in qrsig.chars() { hash = (hash << 5) + hash + c as i64; }
        let token = hash & 0x7fffffff;
        let resp = agent().get(&format!(
            "https://ssl.ptlogin2.qq.com/ptqrlogin?u1=https%3A%2F%2Fy.qq.com%2F&ptqrtoken={token}&ptredirect=0&h=1&t=1&g=1&from_ui=1&ptlang=2052&action=0-0-1&js_ver=20102616&js_type=1&login_sig=&pt_uistyle=40&aid=716027609&daid=383&pt_3rd_aid=100497308"))
            .set("Cookie", &format!("qrsig={qrsig}"))
            .set("Referer", "https://xui.ptlogin2.qq.com/")
            .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call().map_err(|e| PluginError(format!("QQ扫码状态查询失败：{e}")))?;
        let text = resp.into_string().map_err(|e| PluginError(e.to_string()))?;
        // ptuiCB('66','0','','0','二维码未失效。','')
        let code = text.split('\'').nth(1).unwrap_or("");
        match code {
            "66" => Ok(QrCheck { code: 801, message: "等待扫码".into(), credential: None, account: None }),
            "67" => Ok(QrCheck { code: 802, message: "已扫码，请确认".into(), credential: None, account: None }),
            "65" => Ok(QrCheck { code: 800, message: "二维码已过期".into(), credential: None, account: None }),
            "0" => {
                // 成功：第三段是 check_sig 跳转地址，跟随拿 qm_keyst 等 cookie
                let url = text.split('\'').nth(5).unwrap_or("").to_string();
                if url.is_empty() { return err("QQ扫码成功但没返回跳转地址"); }
                let resp2 = agent().get(&url)
                    .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
                    .call().map_err(|e| PluginError(format!("QQ登录跳转失败：{e}")))?;
                let mut cookie = String::new();
                for c in resp2.all("set-cookie") {
                    if let Some(kv) = c.split(';').next() {
                        let name = kv.split('=').next().unwrap_or("");
                        if ["uin", "qm_keyst", "qqmusic_key", "p_skey", "skey", "pt2gguin"]
                            .contains(&name) {
                            if !cookie.is_empty() { cookie.push_str("; "); }
                            cookie.push_str(kv.trim());
                        }
                    }
                }
                if !cookie.contains("uin=") {
                    return err("QQ扫码成功但没拿到登录 cookie，请重试");
                }
                let cred = json!({"access_token": cookie}).to_string();
                let account = self.account(&cred)?;
                Ok(QrCheck { code: 803, message: "登录成功".into(),
                    credential: Some(cred), account })
            }
            _ => err(format!("QQ扫码状态异常：{text}")),
        }
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        let uin = self.uin(credential);
        if uin.is_empty() { return err("cookie 里没找到 uin，请复制完整 cookie"); }
        let v = self.api(&format!(
            "https://c.y.qq.com/rsc/fcgi-bin/fcg_get_profile_homepage.fcg?format=json&cid=205360838&ct=20&userid={uin}&reqfrom=1&reqtype=0"),
            credential)?;
        let nick = v.pointer("/data/creator/nick").and_then(|x| x.as_str()).unwrap_or("");
        if nick.is_empty() { return Ok(None); }
        Ok(Some(Account { uid: uin, nickname: nick.to_string(),
            avatar: v.pointer("/data/creator/headpic").and_then(|x| x.as_str()).unwrap_or("").to_string() }))
    }
    fn library(&self, credential: &str, _uid: &str,
               _p: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let uin = self.uin(credential);
        let v = self.api(&format!(
            "https://c.y.qq.com/rsc/fcgi-bin/fcg_user_created_diss?hostuin={uin}&sin=0&size=100&format=json"),
            credential)?;
        let list = v.pointer("/data/disslist").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        if list.is_empty() {
            return err("QQ音乐歌单拉取为空（cookie 失效或接口变动，实验插件）");
        }
        let playlists = list.iter().map(|d| json!({
            "id": num_id("qqmusic", d.get("dissid").map(|x| x.to_string().trim_matches('"').to_string()).as_deref().unwrap_or("")),
            "name": d.get("dissname").and_then(|x| x.as_str()).unwrap_or(""),
            "count": d.get("song_cnt").and_then(|x| x.as_u64()).unwrap_or(0),
            "cover": d.get("diss_cover").and_then(|x| x.as_str()).unwrap_or(""),
        })).collect();
        Ok(Library { albums: vec![], playlists })
    }
    fn album_tracks(&self, _c: &str, _id: &str) -> Result<Vec<Value>> { Ok(vec![]) }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let dissid = str_id("qqmusic", playlist_id);
        let v = self.api(&format!(
            "https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg?type=1&json=1&utf8=1&onlysong=0&disstid={dissid}&format=json"),
            credential)?;
        let songs = v.pointer("/cdlist/0/songlist").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        Ok(songs.iter().map(|s| json!({
            "id": num_id("qqmusic", s.get("songmid").and_then(|x| x.as_str()).unwrap_or("")),
            "name": s.get("songname").and_then(|x| x.as_str()).unwrap_or(""),
            "artists": s.pointer("/singer/0/name").and_then(|x| x.as_str()).unwrap_or(""),
            "album": s.get("albumname").and_then(|x| x.as_str()).unwrap_or(""),
            "albumId": 0, "pic": "",
        })).collect())
    }
    fn song_url(&self, _c: &str, _id: &str, _br: u64) -> Result<SongUrl> {
        // 无官方音源接口，明确无音源不冒充
        Ok(SongUrl::default())
    }
}

pub struct KugouPlugin;
impl DataSource for KugouPlugin {
    fn manifest(&self) -> Manifest {
        Manifest { id: "kugou".into(), name: "酷狗音乐（实验）".into(), version: "0.1.0".into(),
            capabilities: vec!["cookie-login".into()],
            command: None, args: vec![], builtin: true }
    }
    fn qr_key(&self) -> Result<String> { err("酷狗无官方 API，粘贴自己浏览器 cookie 登录（实验）") }
    fn qr_check(&self, _k: &str) -> Result<QrCheck> { err("酷狗用 cookie 登录") }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        let cookie = cred_token(credential);
        let userid = cookie.split(';').map(|p| p.trim())
            .find_map(|p| p.strip_prefix("KuGoo=").map(|v| v.to_string()))
            .unwrap_or_default();
        if userid.is_empty() && !cookie.contains("token") {
            return err("cookie 里没找到酷狗登录信息，请复制完整 cookie");
        }
        Ok(Some(Account { uid: if userid.is_empty() { "kugou".into() } else { userid },
            nickname: "酷狗用户".into(), avatar: String::new() }))
    }
    fn library(&self, _c: &str, _uid: &str,
               _p: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        err("酷狗无官方 API，个人库接口未接通（实验插件占位，不冒充可用）")
    }
    fn album_tracks(&self, _c: &str, _id: &str) -> Result<Vec<Value>> { Ok(vec![]) }
    fn playlist_tracks(&self, _c: &str, _id: &str) -> Result<Vec<Value>> { Ok(vec![]) }
    fn song_url(&self, _c: &str, _id: &str, _br: u64) -> Result<SongUrl> { Ok(SongUrl::default()) }
}
