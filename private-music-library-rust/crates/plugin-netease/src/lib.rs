//! 网易云数据源插件：扫码登录（weapi）、收藏专辑/歌单、曲目、播放/下载直链。
//! 逻辑移植自 Electron 版 `intn9-app/server.js`（build 44），行为保持一致：
//! cookie 清洗防重复键串号、拉库并行分页+渐进进度、失败明确报错不冒充。
//! cookie 只由本体存本机 session，本插件不落盘、不打日志。

use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use num_bigint::BigUint;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use pml_plugin_api::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/2.10.2.200154";
const PRESET: &[u8; 16] = b"0CoJUm6Qyw8W8jud";
const IV: &[u8; 16] = b"0102030405060708";
const MODULUS_HEX: &str = "00e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7";

pub struct NeteasePlugin {
    agent: ureq::Agent,
}

impl Default for NeteasePlugin { fn default() -> Self { Self::new() } }

impl NeteasePlugin {
    pub fn new() -> Self {
        // 连接池复用（ureq Agent 内置 keep-alive），慢网络下免重复握手。
        // 代理：尊重 https_proxy/HTTPS_PROXY 环境变量（与旧版 Node fetch 行为一致）。
        let mut b = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout_read(Duration::from_secs(15))
            .timeout_write(Duration::from_secs(10));
        if let Ok(p) = std::env::var("https_proxy").or_else(|_| std::env::var("HTTPS_PROXY")) {
            if let Ok(proxy) = ureq::Proxy::new(&p) { b = b.proxy(proxy); }
        }
        Self { agent: b.build() }
    }

    fn call(&self, req: ureq::Request, body: Option<&str>) -> Result<ureq::Response> {
        let r = match body {
            Some(b) => req.send_string(b),
            None => req.call(),
        };
        match r {
            Ok(resp) => Ok(resp),
            Err(ureq::Error::Status(_, resp)) => Ok(resp), // 非 2xx 也读 body 判 code
            Err(e) => err(format!("连不上网易云：{e}")),
        }
    }

    fn api_get(&self, path: &str, cookie: &str, timeout: Duration) -> Result<Value> {
        let resp = self.call(
            self.agent.get(&format!("https://music.163.com{path}"))
                .timeout(timeout)
                .set("User-Agent", UA)
                .set("Referer", "https://music.163.com")
                .set("Cookie", cookie),
            None,
        )?;
        resp.into_string().map_err(|e| PluginError(format!("网易云返回数据异常：{e}")))
            .and_then(|t| serde_json::from_str(&t).map_err(|e| PluginError(format!("网易云返回数据异常：{e}"))))
    }

    fn weapi_post(&self, path: &str, obj: &Value, cookie: Option<&str>) -> Result<(Value, Vec<String>)> {
        let body = weapi_body(obj);
        let mut req = self.agent.post(&format!("https://music.163.com{path}"))
            .timeout(Duration::from_secs(12))
            .set("Content-Type", "application/x-www-form-urlencoded")
            .set("User-Agent", UA)
            .set("Referer", "https://music.163.com")
            // 海外 IP 时 cloudsearch 等接口返回 abroad 加密 result，
            // 带国内 X-Real-IP 后返回明文（与增强版 API 的 realIP 做法一致）
            .set("X-Real-IP", "116.25.146.177")
            .set("X-Forwarded-For", "116.25.146.177");
        if let Some(c) = cookie { if !c.is_empty() { req = req.set("Cookie", c); } }
        let resp = self.call(req, Some(&body))?;
        let set_cookie: Vec<String> = resp.all("set-cookie").iter().map(|s| s.to_string()).collect();
        let j = resp.into_string().map_err(|e| PluginError(format!("网易云返回数据异常：{e}")))
            .and_then(|t| serde_json::from_str(&t).map_err(|e| PluginError(format!("网易云返回数据异常：{e}"))))?;
        Ok((j, set_cookie))
    }

    fn csrf_of(cookie: &str) -> String {
        cookie.split(';').map(|p| p.trim())
            .find_map(|p| p.strip_prefix("__csrf=").map(|v| v.to_string()))
            .unwrap_or_default()
    }

    /// 在线搜索必须走 weapi cloudsearch（与 Electron 版 server.js 一致）。
    /// 旧 GET /api/search/get 现在对很多客户端直接返回空结果/code -460，
    /// 前端只会看到「平台上也没搜到」——真机搜索为空的根因就是这个，
    /// 不是限流。code 非 200 时把网易云的 code/message 透传成 Err，
    /// 绝不把失败伪装成空结果。
    fn cloudsearch(&self, credential: &str, q: &str, typ: u64, limit: u64) -> Result<Value> {
        let (j, _) = self.weapi_post("/weapi/cloudsearch/get/web?csrf_token=",
            &json!({"hlpretag": "<span>", "hlposttag": "</span>", "s": q,
                    "type": typ, "offset": 0, "total": true, "limit": limit}),
            Some(credential))?;
        let code = j.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
        if code != 200 {
            let msg = j.get("message").and_then(|v| v.as_str())
                .or_else(|| j.get("msg").and_then(|v| v.as_str())).unwrap_or("");
            return err(format!("网易云搜索失败（code {code}{}）",
                if msg.is_empty() { String::new() } else { format!("：{msg}") }));
        }
        Ok(j.get("result").cloned().unwrap_or(json!({})))
    }
}

/// weapi 加密：AES-128-CBC 两层 + RSA 无填充（与旧版 server.js 一致）。
fn aes_b64(text: &str, key: &[u8; 16]) -> String {
    let ct = cbc::Encryptor::<aes::Aes128>::new(key.into(), IV.into())
        .encrypt_padded_vec_mut::<Pkcs7>(text.as_bytes());
    B64.encode(ct)
}
fn weapi_body(obj: &Value) -> String {
    use rand::Rng;
    let secret: String = (0..16).map(|_| format!("{:x}", rand::thread_rng().gen_range(0..16))).collect();
    let mut key = [0u8; 16];
    key.copy_from_slice(secret.as_bytes());
    let params = aes_b64(&aes_b64(&obj.to_string(), PRESET), &key);
    // RSA: padded = 0x00…0x00 || reverse(secret)，m^65537 mod n，输出 256 位 hex
    let rev: Vec<u8> = secret.bytes().rev().collect();
    let mut padded = vec![0u8; 128 - rev.len()];
    padded.extend_from_slice(&rev);
    let m = BigUint::from_bytes_be(&padded);
    let n = BigUint::parse_bytes(MODULUS_HEX.as_bytes(), 16).expect("modulus");
    let c = m.modpow(&BigUint::from(65537u32), &n);
    let enc = format!("{:0>256}", c.to_str_radix(16));
    format!(
        "params={}&encSecKey={}",
        utf8_percent_encode(&params, NON_ALPHANUMERIC),
        enc
    )
}

/// 网易云返回的 cookie 串带 Expires/Path 等属性且同名键重复，
/// 原样转发时服务端取哪一个不确定，必须清洗成每键一个值（取最后一个）。
pub fn clean_cookie(raw: &str) -> String {
    let mut map: Vec<(String, String)> = Vec::new();
    for part in raw.split(';') {
        let Some(i) = part.find('=') else { continue };
        let k = part[..i].trim().to_string();
        let v = part[i + 1..].trim().to_string();
        if k.is_empty()
            || ["expires", "max-age", "path", "domain", "secure", "httponly", "samesite"]
                .iter().any(|a| k.eq_ignore_ascii_case(a))
        { continue; }
        if let Some(e) = map.iter_mut().find(|(ek, _)| *ek == k) { e.1 = v; } else { map.push((k, v)); }
    }
    map.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
}

fn suffix(url: &str) -> String {
    // https://p1.music.126.net/xxx.jpg -> xxx.jpg（前端 cover() 再拼域名）
    if let Some(pos) = url.find(".music.126.net/") {
        url[pos + ".music.126.net/".len()..].to_string()
    } else { url.to_string() }
}
fn artists(v: &Value) -> String {
    v.as_array().map(|a| a.iter()
        .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
        .collect::<Vec<_>>().join("/")).unwrap_or_default()
}
fn map_album(a: &Value) -> Value {
    json!([
        a.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        artists(a.get("artists").unwrap_or(&Value::Null)),
        a.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        suffix(a.get("picUrl").and_then(|v| v.as_str()).unwrap_or("")),
        "",
        a.get("id").cloned().unwrap_or(json!(0)),
    ])
}

impl DataSource for NeteasePlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "netease".into(), name: "网易云音乐".into(), version: "0.1.0".into(),
            capabilities: ["qr-login", "library", "album", "playlist", "stream", "download"]
                .iter().map(|s| s.to_string()).collect(),
            command: None, args: vec![], builtin: true,
        }
    }

    fn qr_key(&self) -> Result<String> {
        let (j, _) = self.weapi_post("/weapi/login/qrcode/unikey?csrf_token=", &json!({"type": 1}), None)?;
        let key = j.get("unikey").and_then(|v| v.as_str()).unwrap_or("");
        if key.is_empty() { return err("获取登录二维码失败，请稍后重试"); }
        Ok(key.to_string())
    }

    fn qr_check(&self, key: &str) -> Result<QrCheck> {
        let (j, set_cookie) = self.weapi_post(
            "/weapi/login/qrcode/client/login?csrf_token=",
            &json!({"key": key, "type": 1}), None)?;
        let code = j.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
        if code != 803 {
            return Ok(QrCheck {
                code,
                message: j.get("message").and_then(|v| v.as_str()).unwrap_or("").into(),
                credential: None, account: None,
            });
        }
        let mut cookie = j.get("cookie").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if cookie.is_empty() && !set_cookie.is_empty() { cookie = set_cookie.join("; "); }
        let cookie = clean_cookie(&cookie);
        // 必须确认账号才算登录成功，确认不了绝不建 session（防串号）
        let acc = self.account(&cookie)?;
        match acc {
            Some(account) => Ok(QrCheck { code, message: String::new(), credential: Some(cookie), account: Some(account) }),
            None => err("登录成功但未能确认账号，请重新扫码"),
        }
    }

    fn account(&self, credential: &str) -> Result<Option<Account>> {
        let j = self.api_get("/api/nuser/account/get", credential, Duration::from_secs(10))?;
        let prof = j.get("profile").cloned().unwrap_or(Value::Null);
        let uid = prof.get("userId").and_then(|v| v.as_u64()).unwrap_or(0);
        if uid == 0 { return Ok(None); }
        Ok(Some(Account {
            uid: uid.to_string(),
            nickname: prof.get("nickname").and_then(|v| v.as_str()).unwrap_or("").into(),
            avatar: prof.get("avatarUrl").and_then(|v| v.as_str()).unwrap_or("").into(),
        }))
    }

    fn library(&self, credential: &str, uid: &str,
               on_progress: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        let deadline = Instant::now() + Duration::from_secs(45);
        let remain = || deadline.saturating_duration_since(Instant::now());

        // 歌单与专辑并行拉
        let playlists_slot: Mutex<Option<std::result::Result<Vec<Value>, String>>> = Mutex::new(None);
        let partial_albums: Mutex<Vec<Value>> = Mutex::new(Vec::new());
        let partial_playlists: Mutex<Option<Vec<Value>>> = Mutex::new(None);

        let fetch_page = |offset: u64| -> Result<(Vec<Value>, u64)> {
            let mut last_err = String::new();
            for attempt in 0..3 {
                if remain().is_zero() {
                    return err("拉取收藏专辑超时，网易云接口无响应或网络太差，请重试");
                }
                let timeout = remain().min(Duration::from_secs(7)).max(Duration::from_secs(1));
                match self.api_get(&format!("/api/album/sublist?limit=200&offset={offset}"), credential, timeout) {
                    Ok(j) => {
                        let code = j.get("code").and_then(|v| v.as_i64()).unwrap_or(200);
                        if code != 200 {
                            return err(format!("网易云收藏专辑接口返回 {code}{}，请稍后重试或重新登录",
                                j.get("message").and_then(|v| v.as_str()).map(|m| format!("：{m}")).unwrap_or_default()));
                        }
                        let data: Vec<Value> = j.get("data").and_then(|v| v.as_array())
                            .map(|a| a.iter().map(map_album).collect()).unwrap_or_default();
                        let total = j.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
                        if !data.is_empty() || total == 0 { return Ok((data, total)); }
                        last_err = "空页".into();
                    }
                    Err(e) => last_err = e.0,
                }
                if attempt < 2 { std::thread::sleep(Duration::from_millis(600 * (attempt + 1))); }
            }
            err(format!("拉取收藏专辑失败：{last_err}"))
        };

        let result = std::thread::scope(|scope| -> Result<Library> {
            let pl_handle = scope.spawn(|| {
                let r = (|| -> std::result::Result<Vec<Value>, String> {
                    std::thread::sleep(Duration::from_millis(400)); let pj = self.api_get(
                        &format!("/api/user/playlist?uid={uid}&limit=1000&offset=0"),
                        credential, remain().min(Duration::from_secs(10)).max(Duration::from_secs(1)))
                        .map_err(|e| e.0)?;
                    let code = pj.get("code").and_then(|v| v.as_i64()).unwrap_or(200);
                    if code != 200 {
                        return Err(format!("网易云歌单接口返回 {code}{}，请稍后重试或重新登录",
                            pj.get("message").and_then(|v| v.as_str()).map(|m| format!("：{m}")).unwrap_or_default()));
                    }
                    Ok(pj.get("playlist").and_then(|v| v.as_array()).map(|a| a.iter().filter(|p| !p.is_null()).map(|pl| json!({
                        "id": pl.get("id").cloned().unwrap_or(json!(0)),
                        "name": pl.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                        "count": pl.get("trackCount").and_then(|v| v.as_u64()).unwrap_or(0),
                        "cover": suffix(pl.get("coverImgUrl").and_then(|v| v.as_str()).unwrap_or("")),
                    })).collect()).unwrap_or_default())
                })();
                if let Ok(list) = &r { *partial_playlists.lock().unwrap() = Some(list.clone()); }
                *playlists_slot.lock().unwrap() = Some(r);
            });

            on_progress(LibraryProgress { stage: "拉取收藏专辑第 1 页…".into(), page: 1, albums: 0, total: 0 }, None);
            let (first, total) = fetch_page(0)?;
            *partial_albums.lock().unwrap() = first.clone();
            on_progress(
                LibraryProgress { stage: if total > 200 { format!("并行拉取收藏专辑（共 {total} 张）…") } else { "拉取歌单…".into() },
                    page: 1, albums: first.len() as u64, total },
                Some(Library { albums: first.clone(), playlists: partial_playlists.lock().unwrap().clone().unwrap_or_default() }),
            );

            let mut pages: BTreeMap<u64, Vec<Value>> = BTreeMap::new();
            pages.insert(0, first);
            if total > 200 {
                let offsets: Vec<u64> = (200..total).step_by(200).collect();
                let pages_m: Mutex<BTreeMap<u64, Vec<Value>>> = Mutex::new(BTreeMap::new());
                let idx = std::sync::atomic::AtomicUsize::new(0);
                let done = std::sync::atomic::AtomicU64::new(pages[&0].len() as u64);
                let first_err: Mutex<Option<String>> = Mutex::new(None);
                std::thread::scope(|s2| {
                    for _ in 0..6.min(offsets.len()) {
                        s2.spawn(|| loop {
                            let i = idx.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            if i >= offsets.len() || first_err.lock().unwrap().is_some() { break; }
                            match fetch_page(offsets[i]) {
                                Ok((data, _)) => {
                                    let n = done.fetch_add(data.len() as u64, std::sync::atomic::Ordering::SeqCst) + data.len() as u64;
                                    pages_m.lock().unwrap().insert(offsets[i], data);
                                    let mut all: Vec<Value> = partial_albums.lock().unwrap().clone();
                                    for (_, v) in pages_m.lock().unwrap().iter() { all.extend(v.iter().cloned()); }
                                    on_progress(
                                        LibraryProgress { stage: format!("并行拉取收藏专辑（共 {total} 张）…"),
                                            page: offsets[i] / 200 + 1, albums: n, total },
                                        Some(Library { albums: all, playlists: partial_playlists.lock().unwrap().clone().unwrap_or_default() }),
                                    );
                                }
                                Err(e) => { *first_err.lock().unwrap() = Some(e.0); break; }
                            }
                        });
                    }
                });
                if let Some(e) = first_err.lock().unwrap().clone() { return err(e); }
                pages.extend(pages_m.lock().unwrap().clone());
            }
            let albums: Vec<Value> = pages.into_values().flatten().collect();
            on_progress(LibraryProgress { stage: "拉取歌单…".into(), page: 0, albums: albums.len() as u64, total }, None);
            let _ = pl_handle.join();
            let playlists = match playlists_slot.lock().unwrap().take() {
                Some(Ok(list)) => list,
                Some(Err(e)) => {
                    if albums.is_empty() { return err(e); }
                    Vec::new()
                }
                None => Vec::new(),
            };
            if albums.is_empty() && playlists.is_empty() && total > 0 {
                return err("网易云收藏拉取失败（可能被风控或登录失效），请稍后重试或重新登录");
            }
            Ok(Library { albums, playlists })
        });
        result
    }

    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>> {
        let j = self.api_get(&format!("/api/album/{album_id}"), credential, Duration::from_secs(12))?;
        let songs = j.get("album").and_then(|a| a.get("songs")).and_then(|v| v.as_array())
            .cloned().unwrap_or_default();
        Ok(songs.iter().map(|s| json!([
            s.get("id").cloned().unwrap_or(json!(0)),
            s.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            artists(s.get("artists").unwrap_or(&Value::Null)),
        ])).collect())
    }

    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let id_num: u64 = playlist_id.parse().unwrap_or(0);
        let (j, _) = self.weapi_post("/weapi/v6/playlist/detail?csrf_token=",
            &json!({"id": id_num, "n": 100000, "s": 8}), Some(credential))?;
        let ids: Vec<u64> = j.get("playlist").and_then(|p| p.get("trackIds"))
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.get("id").and_then(|v| v.as_u64())).collect())
            .unwrap_or_default();
        let mut tracks = Vec::new();
        for batch in ids.chunks(500) {
            let joined = batch.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let sj = self.api_get(&format!("/api/song/detail?ids=%5B{joined}%5D"), credential, Duration::from_secs(15))?;
            let by_id: std::collections::HashMap<u64, &Value> = sj.get("songs")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|s| s.get("id").and_then(|v| v.as_u64()).map(|id| (id, s))).collect())
                .unwrap_or_default();
            for sid in batch {
                let Some(s) = by_id.get(sid) else { continue };
                let album = s.get("album").cloned().unwrap_or(Value::Null);
                tracks.push(json!({
                    "id": s.get("id").cloned().unwrap_or(json!(0)),
                    "name": s.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    "artists": artists(s.get("artists").unwrap_or(&Value::Null)),
                    "album": album.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    "albumId": album.get("id").cloned().unwrap_or(json!(0)),
                    "pic": suffix(album.get("picUrl").and_then(|v| v.as_str()).unwrap_or("")),
                }));
            }
        }
        Ok(tracks)
    }

    fn song_url(&self, credential: &str, song_id: &str, br: u64) -> Result<SongUrl> {
        let j = self.api_get(
            &format!("/api/song/enhance/player/url?ids=%5B{song_id}%5D&br={br}"),
            credential, Duration::from_secs(12))?;
        let d = j.get("data").and_then(|v| v.as_array()).and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
        Ok(SongUrl {
            url: d.get("url").and_then(|v| v.as_str()).unwrap_or("").into(),
            r#type: d.get("type").and_then(|v| v.as_str()).unwrap_or("").into(),
            br: d.get("br").and_then(|v| v.as_u64()).unwrap_or(0),
            size: d.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        })
    }

    fn search_song(&self, credential: &str, name: &str, artist: &str) -> Result<Option<String>> {
        // 跨平台互补：标题+艺人规范化精确匹配才算找到，绝不拿相近的冒充
        fn norm(s: &str) -> String {
            s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
        }
        // 热门歌翻唱版很多，原唱可能排在 20 名外：先歌名+艺人搜 50，
        // 没有再只搜歌名 50，始终只认同名+同艺人精确匹配。
        let mut songs = Vec::new();
        for kw in [format!("{name} {artist}"), name.to_string()] {
            let result = self.cloudsearch(credential, &kw, 1, 50)?;
            songs = result.get("songs").and_then(|v| v.as_array())
                .cloned().unwrap_or_default();
            let want_artist = norm(artist.split(&['/', '／', ',', '、'][..]).next().unwrap_or(artist));
            let hit = songs.iter().any(|song| {
                let t = song.get("name").and_then(|v| v.as_str()).unwrap_or("")
                    .replace("<span>", "").replace("</span>", "");
                norm(&t) == norm(name) && (want_artist.is_empty()
                    || song.get("ar").or_else(|| song.get("artists"))
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.get("name")
                            .and_then(|n| n.as_str()).map(|n| norm(n)))
                            .any(|a| a == want_artist)).unwrap_or(false))
            });
            if hit { break; }
        }
        for song in &songs {
            let title_raw = song.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let title = title_raw.replace("<span>", "").replace("</span>", "");
            let artists: Vec<String> = song.get("artists").or_else(|| song.get("ar")).and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str())
                    .map(|n| norm(n))).collect()).unwrap_or_default();
            let want_artist = norm(artist.split(&['/', '／', ',', '、'][..]).next().unwrap_or(artist));
            if norm(&title) == norm(name)
                && (want_artist.is_empty() || artists.iter().any(|a| a == &want_artist)) {
                if let Some(id) = song.get("id").and_then(|v| v.as_u64()) {
                    return Ok(Some(id.to_string()));
                }
            }
        }
        Ok(None)
    }

    fn lyric(&self, credential: &str, song_id: &str) -> Result<String> {
        // weapi 歌词接口（旧 /api/song/lyric 同样会被风控返回空）
        let id_num: u64 = song_id.parse().unwrap_or(0);
        if id_num > 0 {
            if let Ok((j, _)) = self.weapi_post("/weapi/song/lyric?csrf_token=",
                &json!({"id": id_num, "lv": -1, "kv": -1, "tv": -1}), Some(credential)) {
                if let Some(l) = j.pointer("/lrc/lyric").and_then(|v| v.as_str()) {
                    if !l.trim().is_empty() { return Ok(l.to_string()); }
                }
                // code 200 但无 lrc = 这首真没歌词（纯音乐等），返回空不报错
                if j.get("code").and_then(|c| c.as_i64()) == Some(200) {
                    return Ok(String::new());
                }
            }
        }
        let j = self.api_get(&format!("/api/song/lyric?id={song_id}&lv=1&kv=1&tv=-1"),
            credential, Duration::from_secs(12))?;
        Ok(j.pointer("/lrc/lyric").and_then(|v| v.as_str()).unwrap_or("").to_string())
    }

    fn search_online(&self, credential: &str, q: &str) -> Result<Value> {
        let q = q.trim();
        if q.is_empty() { return err("搜索词为空"); }
        let strip = |v: &Value| v.as_str().unwrap_or("")
            .replace("<span>", "").replace("</span>", "");
        // 歌曲是主结果：失败直接 Err 透传，前端显示真实原因，不报「没搜到」
        let sr = self.cloudsearch(credential, q, 1, 30)?;
        let songs: Vec<Value> = sr.get("songs").and_then(|v| v.as_array())
            .cloned().unwrap_or_default().iter().map(|song| json!({
                "id": song.get("id").cloned().unwrap_or(json!(0)),
                "name": strip(song.get("name").unwrap_or(&Value::Null)),
                "artists": song.get("ar").or_else(|| song.get("artists")).and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                        .collect::<Vec<_>>().join("/")).unwrap_or_default(),
                "album": strip(song.pointer("/al/name").or_else(|| song.pointer("/album/name")).unwrap_or(&Value::Null)),
                "albumId": song.pointer("/al/id").or_else(|| song.pointer("/album/id")).cloned().unwrap_or(json!(0)),
                "pic": suffix(song.pointer("/al/picUrl").or_else(|| song.pointer("/album/picUrl")).and_then(|v| v.as_str()).unwrap_or("")),
                "fee": song.get("fee").cloned().unwrap_or(json!(0)),
            })).collect();
        std::thread::sleep(Duration::from_millis(150));
        let albums: Vec<Value> = self.cloudsearch(credential, q, 10, 20).ok()
            .and_then(|r| r.get("albums").and_then(|v| v.as_array()).cloned())
            .unwrap_or_default().iter().map(|al| json!({
                "id": al.get("id").cloned().unwrap_or(json!(0)),
                "name": strip(al.get("name").unwrap_or(&Value::Null)),
                "artist": al.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or(""),
                "pic": suffix(al.get("picUrl").and_then(|v| v.as_str()).unwrap_or("")),
                "size": al.get("size").cloned().unwrap_or(json!(0)),
            })).collect();
        std::thread::sleep(Duration::from_millis(150));
        let artists: Vec<Value> = self.cloudsearch(credential, q, 100, 12).ok()
            .and_then(|r| r.get("artists").and_then(|v| v.as_array()).cloned())
            .unwrap_or_default().iter().map(|a| json!({
                "id": a.get("id").cloned().unwrap_or(json!(0)),
                "name": strip(a.get("name").unwrap_or(&Value::Null)),
                "pic": suffix(a.get("picUrl").or_else(|| a.get("img1v1Url")).and_then(|v| v.as_str()).unwrap_or("")),
                "albumSize": a.get("albumSize").cloned().unwrap_or(json!(0)),
            })).collect();
        std::thread::sleep(Duration::from_millis(150));
        let playlists: Vec<Value> = self.cloudsearch(credential, q, 1000, 12).ok()
            .and_then(|r| r.get("playlists").and_then(|v| v.as_array()).cloned())
            .unwrap_or_default().iter().map(|a| json!({
                "id": a.get("id").cloned().unwrap_or(json!(0)),
                "name": strip(a.get("name").unwrap_or(&Value::Null)),
                "count": a.get("trackCount").cloned().unwrap_or(json!(0)),
                "cover": suffix(a.get("coverImgUrl").and_then(|v| v.as_str()).unwrap_or("")),
                "creator": a.pointer("/creator/nickname").and_then(|v| v.as_str()).unwrap_or(""),
            })).collect();
        Ok(json!({"songs": songs, "albums": albums, "artists": artists, "playlists": playlists}))
    }

    fn favorite(&self, credential: &str, kind: &str, id: &str, target: &str) -> Result<()> {
        let csrf = credential.split(';').map(|p| p.trim())
            .find_map(|p| p.strip_prefix("__csrf=").map(|v| v.to_string()))
            .unwrap_or_default();
        let (path, obj) = match kind {
            "song-like" => (format!("/weapi/song/like?csrf_token={csrf}"),
                json!({"trackId": id, "like": true, "time": 25})),
            "song-playlist" => (format!("/weapi/playlist/manipulate/tracks?csrf_token={csrf}"),
                json!({"op": "add", "pid": target, "trackIds": format!("[{id}]"),
                       "tracks": format!("[{{\"type\":3,\"id\":{id}}}]")})),
            "album" => (format!("/weapi/album/sub?csrf_token={csrf}"),
                json!({"id": id, "t": 1})),
            _ => return err("未知收藏类型"),
        };
        let (j, _) = self.weapi_post(&path, &obj, Some(credential))?;
        if j.get("code").and_then(|c| c.as_i64()) == Some(200) { return Ok(()); }
        err(format!("收藏失败：{}",
            j.get("message").and_then(|v| v.as_str())
                .or_else(|| j.get("msg").and_then(|v| v.as_str()))
                .unwrap_or("平台未确认")))
    }

    fn scrobble(&self, credential: &str, song_id: &str, source_id: &str,
                played_secs: u64) -> Result<()> {
        // 标准第三方上报：weapi/feedback/weblog，action=play。
        // 只报真实播放（前端满 30 秒才发、host 节流），不刷量。
        let csrf = Self::csrf_of(credential);
        let logs = json!([{"action": "play", "json": {
            "download": 0, "end": "playend", "id": song_id,
            "sourceId": source_id, "time": played_secs,
            "type": "song", "wifi": 0, "source": "list", "alg": ""}}]);
        let (j, _) = self.weapi_post(
            &format!("/weapi/feedback/weblog?csrf_token={csrf}"),
            &json!({"logs": logs.to_string()}), Some(credential))?;
        if j.get("code").and_then(|c| c.as_i64()) == Some(200) { return Ok(()); }
        err(format!("听歌上报失败（网易云返回 {}）",
            j.get("code").and_then(|c| c.as_i64()).unwrap_or(0)))
    }

    fn collect(&self, credential: &str, uid: &str, body: &Value) -> Result<Value> {
        // 与 Electron 版 /api/collect 行为一致：只动自己创建的歌单、
        // 新建歌单一律隐私、失败把网易云 code/message 透传。
        let csrf = Self::csrf_of(credential);
        let num = |k: &str| body.get(k).and_then(|v| v.as_u64())
            .or_else(|| body.get(k).and_then(|v| v.as_str()).and_then(|t| t.parse().ok()))
            .unwrap_or(0);
        let check = |j: &Value, what: &str| -> Result<()> {
            let code = j.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
            if code == 200 || code == 201 { return Ok(()); }
            let msg = j.get("message").and_then(|v| v.as_str())
                .or_else(|| j.get("msg").and_then(|v| v.as_str())).unwrap_or("");
            err(format!("{what}失败{}", if msg.is_empty() {
                format!("（网易云返回 {code}）") } else { format!("：{msg}") }))
        };
        let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("");
        match action {
            "addToPlaylist" => {
                let (pid, song_id) = (num("pid"), num("songId"));
                if pid == 0 || song_id == 0 { return err("参数不对"); }
                let pj = self.api_get(
                    &format!("/api/user/playlist?uid={uid}&limit=1000&offset=0"),
                    credential, Duration::from_secs(12))?;
                let target = pj.get("playlist").and_then(|v| v.as_array())
                    .and_then(|a| a.iter().find(|pl|
                        pl.get("id").and_then(|v| v.as_u64()) == Some(pid)));
                let Some(target) = target else { return err("这个歌单不在你的账号里"); };
                if target.pointer("/creator/userId").and_then(|v| v.as_u64())
                    .map(|u| u.to_string()).as_deref() != Some(uid) {
                    return err("只能收藏到自己创建的歌单，订阅的歌单不会被改动");
                }
                let (j, _) = self.weapi_post(
                    &format!("/weapi/playlist/manipulate/tracks?csrf_token={csrf}"),
                    &json!({"op": "add", "pid": pid,
                            "trackIds": format!("[{song_id}]"), "imme": "true"}),
                    Some(credential))?;
                check(&j, "收藏到歌单")?;
                Ok(json!({"ok": true, "pid": pid}))
            }
            "createPlaylist" => {
                let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("")
                    .trim().chars().take(60).collect::<String>();
                if name.is_empty() { return err("先给歌单起个名字"); }
                let (j, _) = self.weapi_post(
                    &format!("/weapi/playlist/create?csrf_token={csrf}"),
                    &json!({"name": name, "privacy": "10", "type": "NORMAL"}),
                    Some(credential))?;
                check(&j, "新建歌单")?;
                let pid = j.pointer("/playlist/id").and_then(|v| v.as_u64())
                    .or_else(|| j.get("id").and_then(|v| v.as_u64())).unwrap_or(0);
                let song_id = num("songId");
                if pid > 0 && song_id > 0 {
                    let (j2, _) = self.weapi_post(
                        &format!("/weapi/playlist/manipulate/tracks?csrf_token={csrf}"),
                        &json!({"op": "add", "pid": pid,
                                "trackIds": format!("[{song_id}]"), "imme": "true"}),
                        Some(credential))?;
                    check(&j2, "加入新歌单")?;
                }
                Ok(json!({"ok": true, "pid": pid, "name": name, "privacy": 10}))
            }
            "subAlbum" => {
                let album_id = num("albumId");
                if album_id == 0 { return err("参数不对"); }
                let sub = body.get("sub").and_then(|v| v.as_bool()).unwrap_or(true);
                let (j, _) = self.weapi_post(
                    &format!("/weapi/album/{}?csrf_token={csrf}", if sub { "sub" } else { "unsub" }),
                    &json!({"id": album_id}), Some(credential))?;
                check(&j, if sub { "收藏专辑" } else { "取消收藏专辑" })?;
                Ok(json!({"ok": true, "albumId": album_id, "sub": sub}))
            }
            "subPlaylist" => {
                let pid = num("pid");
                if pid == 0 { return err("参数不对"); }
                let sub = body.get("sub").and_then(|v| v.as_bool()).unwrap_or(true);
                let (j, _) = self.weapi_post(
                    &format!("/weapi/playlist/{}?csrf_token={csrf}",
                        if sub { "subscribe" } else { "unsubscribe" }),
                    &json!({"id": pid}), Some(credential))?;
                check(&j, if sub { "收藏歌单" } else { "取消收藏歌单" })?;
                Ok(json!({"ok": true, "pid": pid, "sub": sub}))
            }
            "likeSong" => {
                let song_id = num("songId");
                if song_id == 0 { return err("参数不对"); }
                let like = body.get("like").and_then(|v| v.as_bool()).unwrap_or(true);
                let (j, _) = self.weapi_post(
                    &format!("/weapi/radio/like?csrf_token={csrf}"),
                    &json!({"trackId": song_id, "like": like, "time": 25}),
                    Some(credential))?;
                check(&j, "喜欢歌曲")?;
                Ok(json!({"ok": true, "songId": song_id}))
            }
            _ => err("未知操作"),
        }
    }

    fn album_ids(&self, credential: &str, _uid: &str) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        let mut offset = 0u64;
        loop {
            let j = self.api_get(&format!("/api/album/sublist?limit=1000&offset={offset}"),
                credential, Duration::from_secs(15))?;
            let data = j.get("data").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let n = data.len();
            ids.extend(data.iter().filter_map(|a| a.get("id").and_then(|v| v.as_u64()).map(|i| i.to_string())));
            if n < 1000 { break; }
            offset += 1000;
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clean_cookie_dedupes_and_strips_attrs() {
        // 重复键取最后一个、属性键剔除（防串号关键逻辑）
        let c = clean_cookie("MUSIC_U=old; Path=/; MUSIC_U=new; Expires=Wed, 01 Jan 2030 00:00:00 GMT; __csrf=abc; HttpOnly");
        assert_eq!(c, "MUSIC_U=new; __csrf=abc");
    }
    #[test]
    fn weapi_body_shape() {
        let b = weapi_body(&json!({"type": 1}));
        assert!(b.starts_with("params="));
        let enc = b.split("encSecKey=").nth(1).unwrap();
        assert_eq!(enc.len(), 256);
        assert!(enc.chars().all(|c| c.is_ascii_hexdigit()));
    }
    #[test]
    fn suffix_strips_cdn_host() {
        assert_eq!(suffix("https://p2.music.126.net/abc/def.jpg"), "abc/def.jpg");
        assert_eq!(suffix("https://i.discogs.com/x.jpg"), "https://i.discogs.com/x.jpg");
    }
}
