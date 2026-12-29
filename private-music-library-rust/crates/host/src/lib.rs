//! 私人音乐库（Rust 版）· 本体（壳）
//!
//! 本体 = 界面（内嵌 index.html，标注库为空库占位、登录后本机补齐）+ 本地 HTTP 服务 +
//! 插件路由 + 标注补全（Deezer/本地分析在前端）+ 热更新。
//! 数据源不在本体内：网易云是内置插件，第三方数据源按 PLUGIN.md
//! 写独立程序放进 plugins/，本体发现后通过 JSON-RPC 调用。
//!
//! 账号逻辑（定版，不可退让）：无账号只留登录页；登录后才构建个人库；
//! 登录谁显示谁、退出清空；拉取失败明确报错，绝不拿内嵌数据冒充。

// Windows 双击不弹黑控制台窗；启动日志落 exe 旁 pml-startup.log 供诊断。


mod ai;
mod ann_db;
mod external;

use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use pml_plugin_api::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server};

const SERVER_BUILD: &str = "rust-4";
fn server_build() -> String {
    std::env::var("PML_BUILD").unwrap_or_else(|_| SERVER_BUILD.to_string())
}
const INDEX_GZ: &[u8] = include_bytes!("../../../assets/index.html.gz");
const QRCODE_JS: &[u8] = include_bytes!("../../../assets/qrcode.min.js");
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/2.10.2.200154";

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
fn log_line(msg: &str) {
    println!("{msg}");
    if let Some(path) = LOG_PATH.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[{}] {msg}", now_ms());
        }
    }
}
fn init_startup_log() {
    let exe_dir = std::env::current_exe().ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let path = exe_dir.join("pml-startup.log");
    // 日志只留最近一次启动，避免无限增长
    let _ = std::fs::write(&path, "");
    let _ = LOG_PATH.set(path);
    std::panic::set_hook(Box::new(|info| {
        log_line(&format!("启动失败（panic）：{info}"));
    }));
    log_line(&format!("私人音乐库启动中（{SERVER_BUILD}）…"));
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn rand_hex(bytes: usize) -> String {
    use rand::Rng;
    (0..bytes).map(|_| format!("{:02x}", rand::thread_rng().gen::<u8>())).collect()
}
fn sha16(s: &str) -> String {
    let h = Sha256::digest(s.as_bytes());
    h[..8].iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- 数据目录：exe 旁 data/（便携），不可写则退到用户目录 ----------
fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PML_DATA_DIR") { return PathBuf::from(d); }
    let exe_dir = std::env::current_exe().ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    // 登录记录存系统目录，更新换包不丢；旧便携 data 自动迁移
    #[cfg(windows)]
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| exe_dir.clone());
    #[cfg(target_os = "macos")]
    let base = std::env::var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support")).unwrap_or_else(|_| exe_dir.clone());
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/share")).unwrap_or_else(|_| exe_dir.clone());
    let d = base.join("PrivateMusicLibrary");
    let _ = std::fs::create_dir_all(&d);
    let portable = exe_dir.join("data");
    if portable.is_dir() && !d.join("sessions.json").exists() {
        if let Ok(entries) = std::fs::read_dir(&portable) {
            for e in entries.flatten() {
                let dest = d.join(e.file_name());
                if !dest.exists() { let _ = std::fs::copy(e.path(), &dest); }
            }
        }
    }
    d
}

fn write_private(path: &Path, data: &[u8]) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, data).is_ok() {
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt;
          let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)); }
        let _ = std::fs::rename(&tmp, path);
    }
}
fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

// ---------- 状态 ----------
#[derive(Clone, Serialize, Deserialize)]
struct Session {
    plugin_id: String,
    credential: String, // 只存本机，绝不回传前端/日志
    uid: String,
    nickname: String,
    #[serde(default)]
    avatar: String,
    #[serde(default)]
    verified_at: u64,
}

#[derive(Clone, Serialize)]
struct LibJobView {
    state: String,
    progress: LibraryProgress,
    partial_albums: Option<Vec<Value>>,
    partial_playlists: Option<Vec<Value>>,
    error: String,
    data: Option<Value>,
}
struct LibJob {
    uid: String,
    key: String,
    cancelled: AtomicBool,
    view: Mutex<LibJobView>,
}

#[derive(Clone, Serialize, Default)]
struct StatsJob {
    state: String,
    #[serde(rename = "doneAlbums")] done_albums: u64,
    #[serde(rename = "totalAlbums")] total_albums: u64,
    #[serde(rename = "totalSongs")] total_songs: u64,
    #[serde(rename = "annotatedSongs")] annotated_songs: u64,
    at: u64,
}

#[derive(Clone, Serialize, Default)]
struct UpdateJob { state: String, received: u64, total: u64, error: String }

struct App {
    data: PathBuf,
    plugins: HashMap<String, Arc<dyn DataSource>>,
    sessions: Mutex<HashMap<String, Session>>,
    lib_cache: Mutex<Option<(String, u64, Value)>>, // (key, at, data)
    lib_jobs: Mutex<HashMap<String, Arc<LibJob>>>,
    stats_jobs: Mutex<HashMap<String, Arc<Mutex<StatsJob>>>>,
    update_job: Mutex<UpdateJob>,
    verifying: Mutex<HashSet<String>>,
}

impl App {
    fn save_plugin_cred(&self, plugin_id: &str, credential: &str) {
        // 各平台凭据分别保存，跨平台互补找音源时用（如 Spotify 登录时借网易云音源）
        let mut all = read_json(&self.data.join("plugin-creds.json")).unwrap_or(json!({}));
        all[plugin_id] = json!(credential);
        write_private(&self.data.join("plugin-creds.json"), all.to_string().as_bytes());
    }
    fn plugin_cred(&self, plugin_id: &str) -> String {
        read_json(&self.data.join("plugin-creds.json"))
            .and_then(|v| v.get(plugin_id).and_then(|c| c.as_str()).map(|s| s.to_string()))
            .unwrap_or_default()
    }
    fn sessions_file(&self) -> PathBuf { self.data.join("sessions.json") }
    fn save_sessions(&self) {
        let s = self.sessions.lock().unwrap();
        if let Ok(text) = serde_json::to_string(&*s) {
            write_private(&self.sessions_file(), text.as_bytes());
        }
    }
    fn plugin(&self, id: &str) -> Option<Arc<dyn DataSource>> { self.plugins.get(id).cloned() }
    fn clear_user_caches(&self) {
        *self.lib_cache.lock().unwrap() = None;
        self.stats_jobs.lock().unwrap().clear();
        for j in self.lib_jobs.lock().unwrap().values() { j.cancelled.store(true, Ordering::SeqCst); }
        self.lib_jobs.lock().unwrap().clear();
        let _ = std::fs::remove_file(self.data.join("library-cache.json"));
    }
    fn lib_key(sess: &Session) -> String {
        format!("{}:{}:{}", sess.plugin_id, sess.uid, sha16(&sess.credential))
    }
    fn read_disk_lib(&self, key: &str, uid: &str) -> Option<Value> {
        let c = read_json(&self.data.join("library-cache.json"))?;
        if c.get("key").and_then(|v| v.as_str()) == Some(key)
            && c.get("data").and_then(|d| d.get("uid")).map(|u| u.to_string().trim_matches('"').to_string())
                .as_deref() == Some(uid) {
            return c.get("data").cloned();
        }
        None
    }
    /// 后台核对账号（不阻塞界面）：换号/失效清缓存，网络错误不动。
    fn verify_bg(self: &Arc<Self>, sid: String, sess: Session) {
        if sess.verified_at > 0 && now_ms().saturating_sub(sess.verified_at) < 600_000 { return; }
        if !self.verifying.lock().unwrap().insert(sid.clone()) { return; }
        let app = self.clone();
        std::thread::spawn(move || {
            if let Some(plugin) = app.plugin(&sess.plugin_id) {
                match plugin.account(&sess.credential) {
                    Ok(Some(acc)) => {
                        let changed = acc.uid != sess.uid;
                        if changed { app.clear_user_caches(); }
                        let mut sessions = app.sessions.lock().unwrap();
                        if let Some(s) = sessions.get_mut(&sid) {
                            s.uid = acc.uid;
                            if !acc.nickname.is_empty() { s.nickname = acc.nickname; }
                            if !acc.avatar.is_empty() { s.avatar = acc.avatar; }
                            s.verified_at = now_ms();
                        }
                        drop(sessions);
                        app.save_sessions();
                    }
                    Ok(None) => {
                        app.sessions.lock().unwrap().remove(&sid);
                        app.clear_user_caches();
                        app.save_sessions();
                    }
                    Err(_) => {} // 网络问题不踢人
                }
            }
            app.verifying.lock().unwrap().remove(&sid);
        });
    }
}

// ---------- HTTP 小工具 ----------
fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}
fn json_resp(req: Request, status: u16, v: &Value, extra: &[(&str, &str)]) {
    let body = v.to_string();
    let mut resp = Response::from_string(body).with_status_code(status)
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"));
    for (k, val) in extra { resp = resp.with_header(header(k, val)); }
    let _ = req.respond(resp);
}
fn err_resp(req: Request, status: u16, msg: &str) {
    json_resp(req, status, &json!({"ok": false, "error": msg}), &[]);
}
fn parse_query(url: &str) -> (String, HashMap<String, String>) {
    let (path, qs) = match url.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (url.to_string(), ""),
    };
    let mut map = HashMap::new();
    for pair in qs.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(
            percent_decode_str(k).decode_utf8_lossy().to_string(),
            percent_decode_str(v).decode_utf8_lossy().to_string(),
        );
    }
    (path, map)
}
fn get_sid(req: &Request) -> Option<String> {
    let cookie = req.headers().iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("cookie"))
        .map(|h| h.value.as_str().to_string())?;
    // 重复 sid 时以最后一个（最新登录）为准
    cookie.split(';').filter_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        if k == "sid" && !v.is_empty() && v.chars().all(|c| c.is_ascii_hexdigit()) {
            Some(v.to_string())
        } else { None }
    }).last()
}
fn req_header(req: &Request, name: &str) -> Option<String> {
    req.headers().iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}
fn read_body(req: &mut Request, limit: usize) -> String {
    let mut buf = Vec::new();
    let _ = req.as_reader().take(limit as u64).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).to_string()
}
fn uid_json(uid: &str) -> Value {
    uid.parse::<u64>().map(|n| json!(n)).unwrap_or_else(|_| json!(uid))
}
fn agent_with_proxy(proxy: &str, timeout: Duration) -> ureq::Agent {
    // 注意：ureq 的 timeout() 是含读 body 的总时限，会掐断长音频/大文件下载；
    // 这里只设连接+单次读超时，慢但持续有数据的传输不中断。
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(timeout);
    let p = if !proxy.is_empty() { Some(proxy.to_string()) }
        else { std::env::var("https_proxy").or_else(|_| std::env::var("HTTPS_PROXY")).ok() };
    if let Some(p) = p {
        let url = if p.contains("://") { p } else { format!("http://{p}") };
        if let Ok(proxy) = ureq::Proxy::new(&url) { b = b.proxy(proxy); }
    }
    b.build()
}
/// 手动读 body 解析 JSON：更新镜像返回 text/plain、Discogs 返回 vnd 类型，
/// ureq into_json 会拒读非 application/json 的响应。
fn resp_json(resp: ureq::Response) -> std::result::Result<Value, String> {
    let text = resp.into_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}
fn http_get(agent: &ureq::Agent, url: &str) -> std::result::Result<ureq::Response, String> {
    match agent.get(url).set("User-Agent", UA).call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(_, r)) => Ok(r),
        Err(e) => Err(e.to_string()),
    }
}

fn index_html(app: &App) -> Vec<u8> {
    // 热更新覆盖文件优先（校验大小防坏文件），否则用内嵌版
    let override_path = app.data.join("index.html");
    if let Ok(meta) = std::fs::metadata(&override_path) {
        if (200_000..2_000_000).contains(&meta.len()) {
            if let Ok(bytes) = std::fs::read(&override_path) {
                let text = String::from_utf8_lossy(&bytes);
                if text.contains("/api/ann") && text.contains("APP_VERSION") { return bytes; }
            }
        }
    }
    static EMBEDDED: OnceLock<Vec<u8>> = OnceLock::new();
    EMBEDDED.get_or_init(|| {
        let mut out = Vec::new();
        let _ = flate2::read::GzDecoder::new(INDEX_GZ).read_to_end(&mut out);
        out
    }).clone()
}

// ---------- 路由 ----------
fn handle(app: Arc<App>, mut req: Request) {
    let (path, q) = parse_query(req.url());
    let method = req.method().clone();
    let sid = get_sid(&req);
    let sess: Option<Session> = sid.as_ref()
        .and_then(|s| app.sessions.lock().unwrap().get(s).cloned());

    match path.as_str() {
        "/" | "/index.html" => {
            let body = index_html(&app);
            let _ = req.respond(Response::from_data(body)
                .with_header(header("Content-Type", "text/html; charset=utf-8"))
                .with_header(header("Cache-Control", "no-store")));
        }
        "/qrcode.min.js" => {
            let _ = req.respond(Response::from_data(QRCODE_JS.to_vec())
                .with_header(header("Content-Type", "application/javascript")));
        }
        "/api/plugins" => {
            let mut list: Vec<Value> = app.plugins.values().map(|p| {
                let m = p.manifest();
                json!({"id": m.id, "name": m.name, "version": m.version,
                       "capabilities": m.capabilities, "builtin": m.builtin})
            }).collect();
            list.sort_by_key(|v| if v["builtin"].as_bool().unwrap_or(false) { 0 } else { 1 });
            json_resp(req, 200, &json!({"ok": true, "plugins": list, "serverBuild": server_build()}), &[]);
        }
        "/api/ping" => {
            if let (Some(sid), Some(s)) = (&sid, &sess) { app.verify_bg(sid.clone(), s.clone()); }
            json_resp(req, 200, &json!({
                "ok": true, "serverBuild": server_build(),
                "loggedIn": sess.is_some(),
                "nickname": sess.as_ref().map(|s| s.nickname.clone()).unwrap_or_default(),
                "uid": sess.as_ref().map(|s| uid_json(&s.uid)).unwrap_or(json!(0)),
                "avatar": sess.as_ref().map(|s| s.avatar.clone()).unwrap_or_default(),
                "plugin": sess.as_ref().map(|s| s.plugin_id.clone()).unwrap_or_default(),
                "savedPlugins": read_json(&app.data.join("plugin-creds.json"))
                    .and_then(|v| v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()))
                    .unwrap_or_default(),
            }), &[]);
        }
        "/api/plugin-auth" => {
            // OAuth 登录（Spotify/Deezer）：用户自带应用 Client ID/Secret，只存本机
            let pid = q.get("plugin").cloned().unwrap_or_default();
            let client_id = q.get("clientId").cloned().unwrap_or_default();
            let client_secret = q.get("clientSecret").cloned().unwrap_or_default();
            let port: u16 = req.headers().iter()
                .find(|h| h.field.as_str().to_ascii_lowercase()=="host")
                .and_then(|h| h.value.as_str().rsplit(':').next().and_then(|p| p.parse().ok()))
                .unwrap_or(8734);
            let redirect = format!("http://127.0.0.1:{port}/api/plugin-callback?plugin={pid}");
            match app.plugin(&pid) {
                Some(p) => {
                    let state = rand_hex(8);
                    let mut cfg = read_json(&app.data.join("plugin-config.json")).unwrap_or(json!({}));
                    cfg[&pid] = json!({"clientId": client_id, "clientSecret": client_secret, "state": state});
                    write_private(&app.data.join("plugin-config.json"), cfg.to_string().as_bytes());
                    match p.oauth_url(&client_id, &redirect, &state) {
                        Ok(url) => json_resp(req, 200, &json!({"ok": true, "url": url, "redirect": redirect}), &[]),
                        Err(e) => err_resp(req, 400, &e.0),
                    }
                }
                None => err_resp(req, 400, &format!("数据源插件不存在：{pid}")),
            }
        }
        "/api/plugin-callback" => {
            let pid = q.get("plugin").cloned().unwrap_or_default();
            let code = q.get("code").cloned().unwrap_or_default();
            let state = q.get("state").cloned().unwrap_or_default();
            let cfg = read_json(&app.data.join("plugin-config.json")).unwrap_or(json!({}));
            let saved = cfg.get(&pid).cloned().unwrap_or(json!({}));
            let port: u16 = req.headers().iter()
                .find(|h| h.field.as_str().to_ascii_lowercase()=="host")
                .and_then(|h| h.value.as_str().rsplit(':').next().and_then(|p| p.parse().ok()))
                .unwrap_or(8734);
            let redirect = format!("http://127.0.0.1:{port}/api/plugin-callback?plugin={pid}");
            let html = |msg: &str| format!("<!doctype html><meta charset=utf-8><body style='background:#111;color:#eee;font-family:sans-serif;display:grid;place-items:center;height:100vh'><p>{msg}</p>");
            if saved.get("state").and_then(|v| v.as_str()) != Some(state.as_str()) || code.is_empty() {
                let _ = req.respond(Response::from_string(html("登录校验失败，请回软件重试"))
                    .with_header(header("Content-Type", "text/html; charset=utf-8")));
            } else {
                match app.plugin(&pid).map(|p| p.oauth_exchange(&code,
                    saved.get("clientId").and_then(|v| v.as_str()).unwrap_or(""),
                    saved.get("clientSecret").and_then(|v| v.as_str()).unwrap_or(""),
                    &redirect)) {
                    Some(Ok((credential, account))) => {
                        if let Some(old) = &sid { app.sessions.lock().unwrap().remove(old); }
                        app.clear_user_caches();
                        let new_sid = rand_hex(16);
                        app.sessions.lock().unwrap().insert(new_sid.clone(), Session {
                            plugin_id: pid.clone(), credential: credential.clone(), uid: account.uid.clone(),
                            nickname: account.nickname.clone(), avatar: account.avatar,
                            verified_at: now_ms(),
                        });
                        app.save_plugin_cred(&pid, &credential);
                        app.save_sessions();
                        let _ = req.respond(Response::from_string(html("登录成功，回私人音乐库即可"))
                            .with_header(header("Content-Type", "text/html; charset=utf-8"))
                            .with_header(header("Set-Cookie",
                                &format!("sid={new_sid}; HttpOnly; Path=/; Max-Age={}", 86400 * 30))));
                    }
                    Some(Err(e)) => {
                        let _ = req.respond(Response::from_string(html(&format!("登录失败：{}", e.0)))
                            .with_header(header("Content-Type", "text/html; charset=utf-8")));
                    }
                    None => err_resp(req, 400, "插件不存在"),
                }
            }
        }
        "/api/qr/key" => {
            let pid = q.get("plugin").cloned().unwrap_or_else(|| "netease".into());
            match app.plugin(&pid) {
                Some(p) => match p.qr_key() {
                    Ok(key) => json_resp(req, 200, &json!({"code": 200, "unikey": key, "plugin": pid}), &[]),
                    Err(e) => err_resp(req, 502, &e.0),
                },
                None => err_resp(req, 400, &format!("数据源插件不存在：{pid}（可用插件见 /api/plugins）")),
            }
        }
        "/api/qr/check" => {
            let pid = q.get("plugin").cloned().unwrap_or_else(|| "netease".into());
            let key = q.get("key").cloned().unwrap_or_default();
            let Some(p) = app.plugin(&pid) else {
                return err_resp(req, 400, &format!("数据源插件不存在：{pid}"));
            };
            match p.qr_check(&key) {
                Ok(check) if check.code == 803 => {
                    let (Some(credential), Some(account)) = (check.credential, check.account) else {
                        return err_resp(req, 502, "登录成功但未能确认账号，请重新扫码");
                    };
                    // 共存：已有网易云会话时扫 B站只存凭据，不顶掉当前界面
                    if pid == "bilibili" {
                        if let Some(cur) = &sess {
                            if cur.plugin_id == "netease" {
                                app.save_plugin_cred(&pid, &credential);
                                return json_resp(req, 200,
                                    &json!({"code": 803, "nickname": account.nickname,
                                            "uid": uid_json(&account.uid), "coexist": true}), &[]);
                            }
                        }
                    }
                    // 换号登录：删旧 session、清全部库缓存，旧账号数据绝不带进新账号
                    if let Some(old) = &sid { app.sessions.lock().unwrap().remove(old); }
                    app.clear_user_caches();
                    let new_sid = rand_hex(16);
                    app.sessions.lock().unwrap().insert(new_sid.clone(), Session {
                        plugin_id: pid.clone(), credential: credential.clone(), uid: account.uid.clone(),
                        nickname: account.nickname.clone(), avatar: account.avatar,
                        verified_at: now_ms(),
                    });
                    app.save_plugin_cred(&pid, &credential);
                    app.save_sessions();
                    json_resp(req, 200,
                        &json!({"code": 803, "nickname": account.nickname, "uid": uid_json(&account.uid)}),
                        &[("Set-Cookie", &format!("sid={new_sid}; HttpOnly; Path=/; Max-Age={}", 86400 * 30))]);
                }
                Ok(check) => json_resp(req, 200, &json!({"code": check.code, "message": check.message}), &[]),
                Err(e) => err_resp(req, 502, &e.0),
            }
        }
        "/api/switch-plugin" => {
            // 双账号同时登录：各平台凭据都在本机，切换当前数据源不用重新扫码
            let pid = q.get("plugin").cloned().unwrap_or_default();
            let cred = app.plugin_cred(&pid);
            if cred.is_empty() { return err_resp(req, 400, "这个平台还没登录过"); }
            match app.plugin(&pid).map(|p| p.account(&cred)) {
                Some(Ok(Some(account))) => {
                    if let Some(old) = &sid { app.sessions.lock().unwrap().remove(old); }
                    app.clear_user_caches();
                    let new_sid = rand_hex(16);
                    app.sessions.lock().unwrap().insert(new_sid.clone(), Session {
                        plugin_id: pid, credential: cred, uid: account.uid.clone(),
                        nickname: account.nickname.clone(), avatar: account.avatar,
                        verified_at: now_ms(),
                    });
                    app.save_sessions();
                    json_resp(req, 200, &json!({"ok": true, "nickname": account.nickname}),
                        &[("Set-Cookie", &format!("sid={new_sid}; HttpOnly; Path=/; Max-Age={}", 86400 * 30))]);
                }
                Some(Ok(None)) => err_resp(req, 401, "这个平台登录已失效，请重新扫码"),
                Some(Err(e)) => err_resp(req, 502, &e.0),
                None => err_resp(req, 400, "插件不存在"),
            }
        }
        "/api/now-playing" if method == Method::Post => {
            // 壁纸软件（Wallpaper Engine/Rainmeter 等）获取歌曲信息：前端上报，落盘+接口读
            let body: Value = serde_json::from_str(&read_body(&mut req, 50_000))
                .unwrap_or(json!({}));
            write_private(&app.data.join("now-playing.json"), body.to_string().as_bytes());
            json_resp(req, 200, &json!({"ok": true}), &[]);
        }
        "/api/now-playing" => {
            let v = read_json(&app.data.join("now-playing.json"))
                .unwrap_or(json!({"playing": false}));
            json_resp(req, 200, &v, &[]);
        }
        "/api/logout" => {
            if let Some(s) = &sid { app.sessions.lock().unwrap().remove(s); app.save_sessions(); }
            app.clear_user_caches();
            json_resp(req, 200, &json!({"ok": true}),
                &[("Set-Cookie", "sid=; HttpOnly; Path=/; Max-Age=0")]);
        }
        "/api/update/check" => update_check(req, q.get("proxy").cloned().unwrap_or_default()),
        "/api/update/progress" => {
            let job = app.update_job.lock().unwrap().clone();
            json_resp(req, 200, &json!({"ok": true, "job": serde_json::to_value(job).unwrap()}), &[]);
        }
        "/api/update/apply" if method == Method::Post => {
            update_apply(app.clone(), req, q.get("proxy").cloned().unwrap_or_default())
        }
        "/api/annotate" if method == Method::Post => annotate(app.clone(), &mut req),
        _ => {
            // 以下全部要求已登录：无账号什么都不给
            let Some(sess) = sess else {
                return json_resp(req, 401, &json!({"error": "not logged in"}), &[]);
            };
            let Some(plugin) = app.plugin(&sess.plugin_id) else {
                return err_resp(req, 500, &format!("数据源插件已卸载：{}", sess.plugin_id));
            };
            match path.as_str() {
                "/api/ai/config" => json_resp(req, 200, &ai::get_config(&app.data), &[]),
                "/api/ai/ann" => json_resp(req, 200, &ai::all_ann(&app.data), &[]),
                "/api/meta" => match ann_db::meta(&app.data) {
                    Ok(m) => json_resp(req, 200, &json!({"ok": true, "meta": m}), &[]),
                    Err(e) => err_resp(req, 500, &e),
                },
            "/api/search" => {
                let body: Value = serde_json::from_str(&read_body(&mut req, 10_000))
                    .unwrap_or(json!({}));
                let q = body.get("q").and_then(|v| v.as_str()).unwrap_or("");
                let cred = if sess.plugin_id == "netease" { sess.credential.clone() }
                    else { app.plugin_cred("netease") };
                match app.plugin("netease").map(|p| p.search_online(&cred, q)) {
                    Some(Ok(v)) => {
                        let mut out = v;
                        out["ok"] = json!(true);
                        json_resp(req, 200, &out, &[]);
                    }
                    Some(Err(e)) => err_resp(req, 502, &e.0),
                    None => err_resp(req, 400, "插件不存在"),
                }
            }
            "/api/search-online" => {
                let q = q.get("q").cloned().unwrap_or_default();
                match plugin.search_online(&sess.credential, &q) {
                    Ok(v) => json_resp(req, 200, &json!({"ok": true, "result": v}), &[]),
                    Err(e) => err_resp(req, 502, &e.0),
                }
            }
            "/api/lyric" => {
                // 歌词走网易云：网易云曲目按 id 直取；哔哩哔哩曲目先按
                // 歌名+艺人在网易云精确搜索（search_song 只认同名同艺人），
                // 搜到再取歌词，搜不到返回空（前端显示「这首没有歌词」）。
                // 此前 host 根本没有这个路由，前端 fetch 到 404，
                // 歌词永远加载失败——与搜索为空是同一类问题。
                let id = q.get("id").cloned().unwrap_or_default();
                let name = q.get("name").cloned().unwrap_or_default();
                let artist = q.get("artist").cloned().unwrap_or_default();
                let is_bili = q.get("plugin").map(|v| v.as_str()) == Some("bilibili");
                let cred = if sess.plugin_id == "netease" { sess.credential.clone() }
                    else { app.plugin_cred("netease") };
                match app.plugin("netease") {
                    Some(ne) => {
                        let direct = if !is_bili && id.chars().all(|c| c.is_ascii_digit())
                            && !id.is_empty() {
                            ne.lyric(&cred, &id).unwrap_or_default()
                        } else { String::new() };
                        if !direct.trim().is_empty() {
                            json_resp(req, 200, &json!({"ok": true, "lrc": direct}), &[]);
                        } else if !name.trim().is_empty() {
                            match ne.search_song(&cred, &name, &artist) {
                                Ok(Some(nid)) => {
                                    let lrc = ne.lyric(&cred, &nid).unwrap_or_default();
                                    json_resp(req, 200, &json!({"ok": true, "lrc": lrc}), &[]);
                                }
                                Ok(None) => json_resp(req, 200,
                                    &json!({"ok": true, "lrc": ""}), &[]),
                                Err(e) => err_resp(req, 502, &e.0),
                            }
                        } else {
                            json_resp(req, 200, &json!({"ok": true, "lrc": ""}), &[]);
                        }
                    }
                    None => err_resp(req, 400, "插件不存在"),
                }
            }
            "/api/collect" => {
                let body: Value = serde_json::from_str(&read_body(&mut req, 10_000))
                    .unwrap_or(json!({}));
                // tauri-121：B站 aid 不是网易云歌曲 id，收藏操作直接拒绝防误加
                if body.get("plugin").and_then(|v| v.as_str()) == Some("bilibili")
                    || body.get("source").and_then(|v| v.as_str()) == Some("bilibili") {
                    return err_resp(req, 400, "B站音乐操作暂不支持");
                }
                let cred = if sess.plugin_id == "netease" { sess.credential.clone() }
                    else { app.plugin_cred("netease") };
                if cred.is_empty() {
                    return err_resp(req, 400, "还没登录网易云，收藏操作需要网易云账号");
                }
                let uid = if sess.plugin_id == "netease" { sess.uid.clone() } else {
                    match app.plugin("netease").map(|p| p.account(&cred)) {
                        Some(Ok(Some(acc))) => acc.uid,
                        _ => return err_resp(req, 401, "网易云登录已失效，请重新扫码"),
                    }
                };
                match app.plugin("netease").map(|p| p.collect(&cred, &uid, &body)) {
                    Some(Ok(mut v)) => {
                        // 收藏改变了库：失效缓存，下次同步以网易云为准
                        *app.lib_cache.lock().unwrap() = None;
                        let _ = std::fs::remove_file(app.data.join("library-cache.json"));
                        v["ok"] = json!(true);
                        json_resp(req, 200, &v, &[]);
                    }
                    Some(Err(e)) => err_resp(req, 502, &e.0),
                    None => err_resp(req, 400, "插件不存在"),
                }
            }
            "/api/scrobble" => {
                // 听歌上报：真实播放满 30 秒才报（前端判定），host 再节流防刷：
                // 同账号两次上报间隔 >=5 秒、同曲 >=30 秒，played 须在 30..=3600。
                let body: Value = serde_json::from_str(&read_body(&mut req, 10_000))
                    .unwrap_or(json!({}));
                let song_id = body.get("id").map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                // tauri-121：B站曲不上报听歌记录（aid 撞号会污染网易云记录）
                if body.get("plugin").and_then(|v| v.as_str()) == Some("bilibili") {
                    return json_resp(req, 200, &json!({"ok": false, "skipped": true}), &[]);
                }
                let played = body.get("played").and_then(|v| v.as_u64()).unwrap_or(0);
                if song_id.is_empty() || !song_id.chars().all(|c| c.is_ascii_digit())
                    || !(30..=3600).contains(&played) {
                    return json_resp(req, 200, &json!({"ok": false, "skipped": true}), &[]);
                }
                let cred = if sess.plugin_id == "netease" { sess.credential.clone() }
                    else { app.plugin_cred("netease") };
                if cred.is_empty() {
                    return json_resp(req, 200, &json!({"ok": false, "skipped": true}), &[]);
                }
                {
                    use std::collections::HashMap;
                    use std::sync::Mutex;
                    use std::time::Instant;
                    static LAST: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
                    let now = Instant::now();
                    let mut g = LAST.lock().unwrap();
                    let map = g.get_or_insert_with(HashMap::new);
                    let uid_key = format!("u:{}", sess.uid);
                    let song_key = format!("s:{}:{}", sess.uid, song_id);
                    let too_soon = map.get(&uid_key).map(|t| now.duration_since(*t).as_secs() < 5).unwrap_or(false)
                        || map.get(&song_key).map(|t| now.duration_since(*t).as_secs() < 30).unwrap_or(false);
                    if too_soon {
                        return json_resp(req, 200, &json!({"ok": false, "skipped": true}), &[]);
                    }
                    map.insert(uid_key, now);
                    map.insert(song_key, now);
                }
                let source_id = body.get("sourceId").map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                match app.plugin("netease").map(|p| p.scrobble(&cred, &song_id, &source_id, played)) {
                    Some(Ok(())) => json_resp(req, 200, &json!({"ok": true}), &[]),
                    Some(Err(e)) => err_resp(req, 502, &e.0),
                    None => err_resp(req, 400, "插件不存在"),
                }
            }
            "/api/favorite" => {
                let body: Value = serde_json::from_str(&read_body(&mut req, 10_000))
                    .unwrap_or(json!({}));
                let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                let id = body.get("id").map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                let target = body.get("target").map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                match plugin.favorite(&sess.credential, kind, &id, &target) {
                    Ok(()) => json_resp(req, 200, &json!({"ok": true}), &[]),
                    Err(e) => err_resp(req, 502, &e.0),
                }
            }
                "/api/discogs" if method == Method::Get => discogs_get(&app, req, &sess),
                "/api/discogs" if method == Method::Post => discogs_post(app.clone(), &mut req, &sess),
                "/api/library/progress" => library_progress(&app, req, &sess, q.get("id").cloned().unwrap_or_default()),
                "/api/library" => library(app.clone(), req, sid.clone().unwrap_or_default(), sess, plugin,
                                           q.contains_key("async")),
                "/api/stats" if method == Method::Post => stats_post(app.clone(), &mut req, sess, plugin),
                "/api/stats" => {
                    let job = app.stats_jobs.lock().unwrap().get(&sess.uid).cloned();
                    match job {
                        Some(j) => json_resp(req, 200, &serde_json::to_value(&*j.lock().unwrap()).unwrap(), &[]),
                        None => match read_json(&app.data.join(format!("stats-{}.json", sess.uid))) {
                            Some(v) => json_resp(req, 200, &v, &[]),
                            None => json_resp(req, 200, &json!({"state": "none"}), &[]),
                        },
                    }
                }
                "/api/album" => {
                    match plugin.album_tracks(&sess.credential, q.get("id").map(|s| s.as_str()).unwrap_or("")) {
                        Ok(tracks) => json_resp(req, 200, &json!({"tracks": tracks}), &[]),
                        Err(e) => err_resp(req, 502, &e.0),
                    }
                }
                "/api/bili/library" => {
                    // 共存模块：不切换当前数据源，用已保存的 B站凭据拉收藏夹+合集
                    let cred = app.plugin_cred("bilibili");
                    if cred.is_empty() {
                        json_resp(req, 200, &json!({"ok": true, "loggedIn": false, "playlists": []}), &[]);
                    } else {
                        match app.plugin("bilibili").map(|p| p.library(&cred, "", &|_, _| {})) {
                            Some(Ok(lib)) => json_resp(req, 200,
                                &json!({"ok": true, "loggedIn": true, "playlists": lib.playlists}), &[]),
                            Some(Err(e)) => err_resp(req, 502, &e.0),
                            None => err_resp(req, 400, "插件不存在"),
                        }
                    }
                }
                "/api/bili/playlist" => {
                    let cred = app.plugin_cred("bilibili");
                    match app.plugin("bilibili").map(|p| p.playlist_tracks(&cred,
                        q.get("id").map(|s| s.as_str()).unwrap_or(""))) {
                        Some(Ok(tracks)) => json_resp(req, 200, &json!({"tracks": tracks}), &[]),
                        Some(Err(e)) => err_resp(req, 502, &e.0),
                        None => err_resp(req, 400, "插件不存在"),
                    }
                }
                "/api/playlist" => {
                    match plugin.playlist_tracks(&sess.credential, q.get("id").map(|s| s.as_str()).unwrap_or("")) {
                        Ok(tracks) => json_resp(req, 200, &json!({"tracks": tracks}), &[]),
                        Err(e) => err_resp(req, 502, &e.0),
                    }
                }
                "/api/url" => {
                    let br: u64 = q.get("br").and_then(|s| s.parse().ok()).unwrap_or(320000);
                    match plugin.song_url(&sess.credential, q.get("id").map(|s| s.as_str()).unwrap_or(""), br) {
                        Ok(d) => json_resp(req, 200, &json!({"url": d.url, "type": d.r#type, "br": d.br, "size": d.size}), &[]),
                        Err(e) => err_resp(req, 502, &e.0),
                    }
                }
                "/api/stream" => stream(req, &app, &sess, &plugin, &q, false),
                "/api/download" => stream(req, &app, &sess, &plugin, &q, true),
                _ => err_resp(req, 404, "not found"),
            }
        }
    }
}

// ---------- 个人库：秒进（缓存）+ 渐进同步（后台任务） ----------
fn library(app: Arc<App>, req: Request, sid: String, sess: Session,
           plugin: Arc<dyn DataSource>, async_mode: bool) {
    app.verify_bg(sid, sess.clone());
    let key = App::lib_key(&sess);
    // 内存缓存 1 小时内秒回（核对 uid 防串号）
    if let Some((k, at, data)) = app.lib_cache.lock().unwrap().clone() {
        if k == key && now_ms().saturating_sub(at) < 3600_000
            && data.get("uid").map(|u| u.to_string().trim_matches('"').to_string()).as_deref() == Some(&sess.uid) {
            let mut d = data;
            d["source"] = json!("cache");
            return json_resp(req, 200, &d, &[]);
        }
    }
    let stale = app.read_disk_lib(&key, &sess.uid).map(|mut d| {
        d["source"] = json!("disk-cache");
        d["serverBuild"] = json!(SERVER_BUILD);
        d
    });
    // 复用进行中的任务
    let running = app.lib_jobs.lock().unwrap().values()
        .find(|j| j.key == key && j.view.lock().unwrap().state == "running").cloned();
    let job_id_of = |app: &App, job: &Arc<LibJob>| -> String {
        app.lib_jobs.lock().unwrap().iter()
            .find(|(_, j)| Arc::ptr_eq(j, job)).map(|(id, _)| id.clone()).unwrap_or_default()
    };
    if let Some(job) = running {
        if let Some(mut d) = stale {
            d["jobId"] = json!(job_id_of(&app, &job));
            return json_resp(req, 200, &d, &[]);
        }
        if async_mode {
            let v = job.view.lock().unwrap().clone();
            return json_resp(req, 200, &json!({
                "jobId": job_id_of(&app, &job), "state": "running",
                "progress": v.progress,
                "partial": {"albums": v.partial_albums, "playlists": v.partial_playlists},
                "serverBuild": server_build(),
            }), &[]);
        }
        // 同步等待（旧前端兼容）
        loop {
            let v = job.view.lock().unwrap().clone();
            match v.state.as_str() {
                "done" => return json_resp(req, 200, &v.data.unwrap_or(json!({})), &[]),
                "error" => return err_resp(req, 502, &v.error),
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        }
    }
    // 新建拉取任务
    let job = Arc::new(LibJob {
        uid: sess.uid.clone(), key: key.clone(), cancelled: AtomicBool::new(false),
        view: Mutex::new(LibJobView {
            state: "running".into(),
            progress: LibraryProgress { stage: "拉取收藏…".into(), page: 0, albums: 0, total: 0 },
            partial_albums: None, partial_playlists: None, error: String::new(), data: None,
        }),
    });
    let job_id = rand_hex(8);
    app.lib_jobs.lock().unwrap().insert(job_id.clone(), job.clone());
    {
        let (app2, job2, sess2) = (app.clone(), job.clone(), sess.clone());
        std::thread::spawn(move || {
            let progress_cb = |p: LibraryProgress, partial: Option<Library>| {
                if job2.cancelled.load(Ordering::SeqCst) { return; }
                let mut v = job2.view.lock().unwrap();
                v.progress = p;
                if let Some(lib) = partial {
                    if !lib.albums.is_empty() { v.partial_albums = Some(lib.albums); }
                    if !lib.playlists.is_empty() { v.partial_playlists = Some(lib.playlists); }
                }
            };
            match plugin.library(&sess2.credential, &sess2.uid, &progress_cb) {
                Ok(lib) => {
                    if job2.cancelled.load(Ordering::SeqCst) {
                        let mut v = job2.view.lock().unwrap();
                        v.state = "error".into();
                        v.error = "拉取已取消（账号已切换或退出）".into();
                        return;
                    }
                    let data = json!({
                        "albums": lib.albums, "playlists": lib.playlists,
                        "nickname": sess2.nickname, "uid": uid_json(&sess2.uid),
                        "source": "fresh", "serverBuild": server_build(),
                    });
                    *app2.lib_cache.lock().unwrap() = Some((job2.key.clone(), now_ms(), data.clone()));
                    write_private(&app2.data.join("library-cache.json"),
                        json!({"key": job2.key, "at": now_ms(), "data": data}).to_string().as_bytes());
                    let mut v = job2.view.lock().unwrap();
                    v.progress.stage = "拉取完成".into();
                    v.state = "done".into();
                    v.data = Some(data);
                }
                Err(e) => {
                    let mut v = job2.view.lock().unwrap();
                    v.state = "error".into();
                    v.error = if e.0.contains("timeout") || e.0.contains("timed out") {
                        "网易云接口超时无响应，请检查网络后重试".into()
                    } else { e.0 };
                }
            }
            std::thread::sleep(Duration::from_secs(120));
            app2.lib_jobs.lock().unwrap().retain(|_, j| !Arc::ptr_eq(j, &job2));
        });
    }
    if let Some(mut d) = stale {
        d["jobId"] = json!(job_id);
        return json_resp(req, 200, &d, &[]);
    }
    if async_mode {
        let v = job.view.lock().unwrap().clone();
        return json_resp(req, 200, &json!({
            "jobId": job_id, "state": "running", "progress": v.progress,
            "partial": {"albums": v.partial_albums, "playlists": v.partial_playlists},
            "serverBuild": server_build(),
        }), &[]);
    }
    loop {
        let v = job.view.lock().unwrap().clone();
        match v.state.as_str() {
            "done" => return json_resp(req, 200, &v.data.unwrap_or(json!({})), &[]),
            "error" => return err_resp(req, 502, &v.error),
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn library_progress(app: &App, req: Request, sess: &Session, id: String) {
    let job = app.lib_jobs.lock().unwrap().get(&id).cloned();
    match job {
        Some(j) if j.uid == sess.uid => {
            let v = j.view.lock().unwrap().clone();
            json_resp(req, 200, &json!({
                "state": v.state, "progress": v.progress,
                "partial": {"albums": v.partial_albums, "playlists": v.partial_playlists},
                "error": v.error,
                "data": if v.state == "done" { v.data.clone().unwrap_or(Value::Null) } else { Value::Null },
                "serverBuild": server_build(),
            }), &[]);
        }
        _ => err_resp(req, 404, "拉取任务不存在，请重试"),
    }
}

// ---------- 播放 / 下载：直链代理（Range 透传，无缝播放靠前端双 audio） ----------
fn stream(req: Request, app: &Arc<App>, sess: &Session, plugin: &Arc<dyn DataSource>,
          q: &HashMap<String, String>, download: bool) {
    let id = q.get("id").cloned().unwrap_or_default();
    let br: u64 = if download { 999000 }
        else { q.get("br").and_then(|s| s.parse().ok()).unwrap_or(320000) };
    // CDN 偶尔拒某个节点（403）：换一条新直链重试一次，再失败明确报状态码
    let mut attempt = 0;
    let (d, resp) = loop {
        attempt += 1;
        let (plugin2, cred2) = if q.get("plugin").map(|s| s.as_str()) == Some("bilibili") {
            (app.plugin("bilibili").unwrap_or_else(|| plugin.clone()), app.plugin_cred("bilibili"))
        } else { (plugin.clone(), sess.credential.clone()) };
        let mut d = match plugin2.song_url(&cred2, &id, br) {
            Ok(d) => d,
            Err(_) => pml_plugin_api::SongUrl::default(), // 本平台失败也走跨平台互补
        };
        // 跨平台互补：本平台无音源或只有 30 秒试听时，按歌名+艺人去网易云找完整音源
        if false {
            if let (Some(name), Some(ne)) = (q.get("name"), app.plugin("netease")) {
                let artist = q.get("artist").cloned().unwrap_or_default();
                let ne_cred = app.plugin_cred("netease");
                if let Ok(Some(nid)) = ne.search_song(&ne_cred, name, &artist) {
                    if let Ok(nd) = ne.song_url(&ne_cred, &nid, br) {
                        if !nd.url.is_empty() { d = nd; }
                    }
                }
            }
        }
        if d.url.is_empty() {
            if let Some(bp)=app.plugin("bilibili") {
                if let Ok(bd)=bp.song_url(&app.plugin_cred("bilibili"),&id,br) {
                    if !bd.url.is_empty() { d=bd; }
                }
            }
        }
        if d.url.is_empty() {
            return err_resp(req, 404, "无音源（版权/下架），已跳过");
        }
        let agent = agent_with_proxy("", Duration::from_secs(60));
        let referer = if sess.plugin_id == "bilibili" || d.url.contains("bilivideo") {
            "https://www.bilibili.com/"
        } else { "https://music.163.com/" };
        let mut up_req = agent.get(&d.url)
            .set("Referer", referer)
            .set("Accept-Encoding", "identity")
            .set("User-Agent", UA);
        if !download {
            if let Some(range) = req_header(&req, "range") { up_req = up_req.set("Range", &range); }
        }
        match up_req.call() {
            Ok(r) => break (d, r),
            Err(ureq::Error::Status(code, r)) if code == 206 => break (d, r),
            Err(ureq::Error::Status(code, _)) => {
                if attempt < 2 { continue; }
                return err_resp(req, 502,
                    &format!("音源上游返回 {code}（CDN 拒绝或链接失效），请稍后重试"));
            }
            Err(e) => {
                if attempt < 2 { continue; }
                return err_resp(req, 502, &format!("音源连接失败：{e}"));
            }
        }
    };
    let status = resp.status();
    let content_type = resp.header("content-type").unwrap_or("audio/mpeg").to_string();
    let content_length: Option<usize> = resp.header("content-length").and_then(|s| s.parse().ok())
        .or_else(|| if download && d.size > 0 { Some(d.size as usize) } else { None });
    let content_range = resp.header("content-range").map(|s| s.to_string());
    let mut out = Response::new(tiny_http::StatusCode(200), Vec::new(), resp.into_reader(), content_length, None)
        .with_status_code(if download { 200 } else { status })
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("Accept-Ranges", "bytes"));
    if download {
        let name = q.get("name").cloned().unwrap_or_else(|| id.clone());
        let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let ext = if d.r#type.is_empty() { "flac" } else { &d.r#type };
        let filename = format!("{safe}.{ext}");
        out = out.with_header(header("Content-Type", "application/octet-stream"))
            .with_header(header("Content-Disposition",
                &format!("attachment; filename*=UTF-8''{}", utf8_percent_encode(&filename, NON_ALPHANUMERIC))));
    } else {
        out = out.with_header(header("Content-Type", &content_type));
        if let Some(cr) = content_range { out = out.with_header(header("Content-Range", &cr)); }
    }
    let _ = req.respond(out);
}

// ---------- Discogs 实体收藏（按账号隔离，token 不回传） ----------
fn discogs_cache(app: &App) -> Value {
    read_json(&app.data.join("discogs-cache.json")).unwrap_or_else(|| json!({}))
}
fn discogs_get(app: &App, req: Request, sess: &Session) {
    let cache = discogs_cache(app);
    match cache.get(&sess.uid) {
        Some(c) => json_resp(req, 200, &json!({
            "ok": true, "username": c.get("username").cloned().unwrap_or(json!("")),
            "items": c.get("items").cloned().unwrap_or(Value::Null),
            "at": c.get("at").cloned().unwrap_or(json!(0)), "serverBuild": server_build(),
        }), &[]),
        None => json_resp(req, 200, &json!({
            "ok": true, "username": "", "items": Value::Null, "serverBuild": server_build(),
        }), &[]),
    }
}
fn discogs_post(app: Arc<App>, req: &mut Request, sess: &Session) {
    let body: Value = serde_json::from_str(&read_body(req, 100_000)).unwrap_or(json!({}));
    let mut cache = discogs_cache(&app);
    if body.get("unlink").and_then(|v| v.as_bool()).unwrap_or(false) {
        if let Some(obj) = cache.as_object_mut() { obj.remove(&sess.uid); }
        write_private(&app.data.join("discogs-cache.json"), cache.to_string().as_bytes());
        // req 已被借用读 body，无法再 respond——见下方说明
        return;
    }
    let mut username = body.get("username").and_then(|v| v.as_str()).unwrap_or("")
        .trim().trim_start_matches('@').to_string();
    if let Some(pos) = username.to_lowercase().find("discogs.com/") {
        let rest = &username[pos + "discogs.com/".len()..];
        let rest = rest.strip_prefix("user/").or_else(|| rest.strip_prefix("users/")).unwrap_or(rest);
        username = percent_decode_str(rest.split(['/', '?', '#']).next().unwrap_or(""))
            .decode_utf8_lossy().to_string();
    }
    let prev = cache.get(&sess.uid).cloned().unwrap_or(json!({}));
    let token = body.get("token").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let token = if token.is_empty() {
        prev.get("token").and_then(|v| v.as_str()).unwrap_or("").to_string()
    } else { token };
    // 校验与拉取在 respond 前完成，结果经全局槽位回传（见 handle_discogs 包装）
    let result = (|| -> std::result::Result<Value, (u16, String)> {
        if username.is_empty() || username.len() > 64
            || !username.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) {
            return Err((400, "Discogs 用户名格式不对，请检查后重试".into()));
        }
        if token.len() < 10 || token.len() > 128
            || !token.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Err((400, "Discogs 现在要求个人 token：到 discogs.com/settings/developers 生成后填进来（只保存在你自己设备上）".into()));
        }
        let items = pml_plugin_discogs::fetch_collection(&username, &token)
            .map_err(|e| (502, e.0))?;
        if let Some(obj) = cache.as_object_mut() {
            obj.insert(sess.uid.clone(), json!({
                "username": username, "token": token, "at": now_ms(), "items": items,
            }));
        }
        write_private(&app.data.join("discogs-cache.json"), cache.to_string().as_bytes());
        Ok(json!({"ok": true, "username": username, "items": items, "serverBuild": server_build()}))
    })();
    DISCOGS_RESULT.with(|slot| *slot.borrow_mut() = Some(result));
}
// discogs_post 需要先读 body 再 respond，tiny_http 的 Request 读 body 是 &mut、
// respond 消费所有权——用 thread_local 槽位把结果带回 handle 层统一 respond。
thread_local! {
    static DISCOGS_RESULT: std::cell::RefCell<Option<std::result::Result<Value, (u16, String)>>>
        = const { std::cell::RefCell::new(None) };
}

// ---------- 标注统计 ----------
fn stats_post(app: Arc<App>, req: &mut Request, sess: Session, plugin: Arc<dyn DataSource>) {
    let body: Value = serde_json::from_str(&read_body(req, 5_000_000)).unwrap_or(json!({}));
    let mut ann_ids: HashSet<u64> = body.get("annIds").and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
    if ann_ids.is_empty() { ann_ids = ann_db::ann_id_set(&app.data); } // SQLite 口径，不靠前端传全量 id
    let existing = app.stats_jobs.lock().unwrap().get(&sess.uid).cloned();
    if let Some(j) = &existing {
        if j.lock().unwrap().state == "running" {
            STATS_RESULT.with(|s| *s.borrow_mut() =
                Some(serde_json::to_value(&*j.lock().unwrap()).unwrap()));
            return;
        }
    }
    let job = Arc::new(Mutex::new(StatsJob {
        state: "running".into(), at: now_ms(), ..Default::default()
    }));
    app.stats_jobs.lock().unwrap().insert(sess.uid.clone(), job.clone());
    STATS_RESULT.with(|s| *s.borrow_mut() =
        Some(serde_json::to_value(&*job.lock().unwrap()).unwrap()));
    std::thread::spawn(move || {
        // 专辑 id 优先用已拉到的库缓存，免重复拉收藏
        let mut album_ids: Vec<String> = Vec::new();
        if let Some((_, _, data)) = app.lib_cache.lock().unwrap().clone() {
            if let Some(albums) = data.get("albums").and_then(|v| v.as_array()) {
                album_ids = albums.iter()
                    .filter_map(|a| a.get(5).and_then(|v| v.as_u64()).map(|i| i.to_string()))
                    .collect();
            }
        }
        if album_ids.is_empty() {
            match plugin.album_ids(&sess.credential, &sess.uid) {
                Ok(ids) => album_ids = ids,
                Err(_) => { job.lock().unwrap().state = "error".into(); return; }
            }
        }
        job.lock().unwrap().total_albums = album_ids.len() as u64;
        let idx = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| loop {
                    let i = idx.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if i >= album_ids.len() { break; }
                    if let Ok(tracks) = plugin.album_tracks(&sess.credential, &album_ids[i]) {
                        let mut j = job.lock().unwrap();
                        j.total_songs += tracks.len() as u64;
                        j.annotated_songs += tracks.iter()
                            .filter(|t| t.get(0).and_then(|v| v.as_u64())
                                .map(|id| ann_ids.contains(&id)).unwrap_or(false))
                            .count() as u64;
                    }
                    job.lock().unwrap().done_albums += 1;
                });
            }
        });
        let mut j = job.lock().unwrap();
        j.state = "done".into();
        j.at = now_ms();
        // 结果落盘：下次打开直接显示上次口径，不从 0 重跑导致进度倒退
        if let Ok(text) = serde_json::to_string(&*j) {
            write_private(&app.data.join(format!("stats-{}.json", sess.uid)), text.as_bytes());
        }
    });
}
thread_local! {
    static STATS_RESULT: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

// ---------- 自动补标注第一层：Deezer 精确匹配 BPM（查不到标 null 不编造） ----------
fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => {
                if c.is_alphanumeric() { out.extend(c.to_lowercase()); }
                else { out.push(' '); }
            }
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn annotate(app: Arc<App>, req: &mut Request) {
    let body: Value = serde_json::from_str(&read_body(req, 1_000_000)).unwrap_or(json!({}));
    let songs: Vec<Value> = body.get("songs").and_then(|v| v.as_array())
        .map(|a| a.iter().take(40).cloned().collect()).unwrap_or_default();
    let cache_path = app.data.join("auto-annotations.json");
    let mut cache = read_json(&cache_path).unwrap_or_else(|| json!({}));
    let agent = agent_with_proxy("", Duration::from_secs(10));
    let mut out = json!({});
    for sg in &songs {
        let id = sg.get("id").cloned().unwrap_or(json!(0));
        let id_key = id.to_string().trim_matches('"').to_string();
        if let Some(cached) = cache.get(&id_key) {
            if !cached.is_null() { out[&id_key] = cached.clone(); }
            continue;
        }
        let name = sg.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let artist = sg.get("artist").and_then(|v| v.as_str()).unwrap_or("");
        let mut bpm: Option<u64> = None;
        let query = format!("artist:\"{artist}\" track:\"{name}\"");
        let url = format!("https://api.deezer.com/search?q={}&limit=5",
            utf8_percent_encode(&query, NON_ALPHANUMERIC));
        match http_get(&agent, &url) {
            Ok(resp) => {
            let status = resp.status();
            match resp_json(resp) {
            Ok(j) => {
                if std::env::var("PML_DEBUG").is_ok() {
                    eprintln!("[annotate] deezer status={status} hits={}",
                        j.get("data").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0));
                }
                let hit = j.get("data").and_then(|v| v.as_array()).and_then(|a| a.iter().find(|t| {
                    let title = t.get("title_short").and_then(|v| v.as_str())
                        .or_else(|| t.get("title").and_then(|v| v.as_str())).unwrap_or("");
                    let t_artist = t.get("artist").and_then(|a| a.get("name"))
                        .and_then(|v| v.as_str()).unwrap_or("");
                    norm(title) == norm(name)
                        && norm(t_artist) == norm(artist.split('/').next().unwrap_or(""))
                }).cloned());
                if let Some(hit) = hit {
                    if let Some(tid) = hit.get("id").and_then(|v| v.as_u64()) {
                        if let Ok(resp) = http_get(&agent, &format!("https://api.deezer.com/track/{tid}")) {
                            if let Ok(tr) = resp_json(resp) {
                                if let Some(b) = tr.get("bpm").and_then(|v| v.as_f64()) {
                                    if b > 40.0 && b < 260.0 { bpm = Some(b.round() as u64); }
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => eprintln!("[annotate] Deezer 返回解析失败：{e}"),
            }
            }
            Err(e) => eprintln!("[annotate] Deezer 请求失败：{e}"),
        }
        if let Some(obj) = cache.as_object_mut() {
            obj.insert(id_key.clone(), bpm.map(|b| json!(b)).unwrap_or(Value::Null));
        }
        if let Some(b) = bpm { out[&id_key] = json!(b); }
    }
    write_private(&cache_path, cache.to_string().as_bytes());
    ANNOTATE_RESULT.with(|s| *s.borrow_mut() = Some(json!({"ok": true, "bpm": out})));
}
thread_local! {
    static ANNOTATE_RESULT: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

// ---------- 热更新（五路镜像并行取最高版本，覆盖文件落 data/） ----------
const UPDATE_BASES: [&str; 5] = [
    "https://ghproxy.net/https://raw.githubusercontent.com/intN9/intn9-music-warehouse/main",
    "https://cdn.statically.io/gh/intN9/intn9-music-warehouse/main",
    "https://gh-proxy.com/https://raw.githubusercontent.com/intN9/intn9-music-warehouse/main",
    "https://raw.githubusercontent.com/intN9/intn9-music-warehouse/main",
    "https://cdn.jsdelivr.net/gh/intN9/intn9-music-warehouse@main",
];
fn version_groups(v: &str) -> Vec<u64> {
    // 版本号拆成数字段逐段比较，兼容两种现行格式：
    // 热更新版 "2026-12-29-61648.63" 与内嵌版 "1.0.2"（前者恒大于后者）。
    let mut groups = Vec::new();
    let mut cur: Option<u64> = None;
    for c in v.chars() {
        if let Some(d) = c.to_digit(10) {
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d as u64));
        } else if let Some(n) = cur.take() {
            groups.push(n);
        }
    }
    if let Some(n) = cur { groups.push(n); }
    groups
}
fn cmp_version(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (ga, gb) = (version_groups(a), version_groups(b));
    if ga.is_empty() || gb.is_empty() {
        // 无数字段的版本号不可信：排在任何正常版本之下；两者都无数字段才按字符串比
        return match (ga.is_empty(), gb.is_empty()) {
            (true, true) => a.cmp(b),
            (true, false) => Ordering::Less,
            _ => Ordering::Greater,
        };
    }
    for i in 0..ga.len().max(gb.len()) {
        // 短的一方补 0："1.0" 与 "1.0.0" 视为相等
        match ga.get(i).unwrap_or(&0).cmp(gb.get(i).unwrap_or(&0)) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}
fn parse_app_version(text: &str) -> Option<String> {
    // 只认 APP_VERSION="..." / APP_VERSION='...' 赋值，跳过 APP_VERSION||''、===APP_VERSION 等用法
    let mut rest = text;
    while let Some(pos) = rest.find("APP_VERSION") {
        let after = rest[pos + "APP_VERSION".len()..].trim_start();
        if let Some(after_eq) = after.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(quote) = after_eq.chars().next().filter(|c| *c == '"' || *c == '\'') {
                if let Some(end) = after_eq[quote.len_utf8()..].find(quote) {
                    let v = &after_eq[quote.len_utf8()..quote.len_utf8() + end];
                    if !v.is_empty()
                        && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                    {
                        return Some(v.to_string());
                    }
                }
            }
        }
        rest = &rest[pos + "APP_VERSION".len()..];
    }
    None
}
fn current_app_version(app: &App) -> Option<String> {
    // 当前版本以实际生效的界面为准：热更新覆盖文件优先，否则内嵌版（与 index_html 同一口径）
    parse_app_version(&String::from_utf8_lossy(&index_html(app)))
}
fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}
#[derive(Debug)]
struct UpdatePayload {
    version: Option<String>,
    sha_verified: bool,
}
/// 热更新文件落盘前的全部校验。任一不通过返回拒绝原因，调用方不得写本地文件。
/// expected_sha256 为 version.json 里的 sha256（解压后 app-index.html 内容的 SHA256 hex）；
/// 为 None 表示旧版 version.json 没带哈希：兼容放行但 sha_verified=false，调用方必须打日志明说。
fn validate_update_payload(
    data: &[u8],
    expected_sha256: Option<&str>,
    current_version: Option<&str>,
) -> std::result::Result<UpdatePayload, String> {
    // 真热更新只接受瘦身新界面：大小区间 + 标注按需接口标记，旧 20MB 界面直接拒绝
    if !(200_000..2_000_000).contains(&data.len()) {
        return Err(format!(
            "更新文件大小异常（{} 字节），已拒绝，本地文件未改动", data.len()));
    }
    let text = String::from_utf8_lossy(data);
    if !text.contains("私人音乐库") || !text.contains("/api/ann") || !text.contains("APP_VERSION") {
        return Err("更新文件内容校验不通过（缺少私人音乐库标记），已拒绝，本地文件未改动".into());
    }
    let sha_verified = match expected_sha256 {
        Some(expected) => {
            let expected = expected.trim().to_ascii_lowercase();
            if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("version.json 里的 sha256 格式异常，已拒绝更新，本地文件未改动".into());
            }
            if sha256_hex(data) != expected {
                return Err("更新文件校验失败（SHA256 与 version.json 不匹配），已拒绝，本地文件未改动".into());
            }
            true
        }
        None => false,
    };
    let version = parse_app_version(&text);
    // 防镜像投毒降级：下载到的文件自身版本也不得低于当前版本
    // （version.json 谎报新版本、文件却是旧版时靠这条拦；哈希同源时挡不住这种组合）
    if let (Some(downloaded), Some(current)) = (&version, current_version) {
        if cmp_version(downloaded, current) != std::cmp::Ordering::Greater {
            return Err(format!(
                "更新文件版本（{downloaded}）不高于当前版本（{current}），疑似镜像回滚，已拒绝，本地文件未改动"));
        }
    }
    Ok(UpdatePayload { version, sha_verified })
}
/// 原子落盘：先写同目录临时文件并刷盘，再 rename 覆盖，失败不留半截文件；旧文件保留 .bak。
fn write_update_atomically(data_dir: &Path, data: &[u8]) -> std::io::Result<()> {
    let target = data_dir.join("index.html");
    let tmp = data_dir.join(format!("index.html.tmp-{}-{}", std::process::id(), now_ms()));
    let result = (|| {
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
        }
        if target.is_file() {
            if let Err(e) = std::fs::copy(&target, data_dir.join("index.html.bak")) {
                log_line(&format!("[热更新] 备份旧界面 index.html.bak 失败（{e}），继续更新"));
            }
        }
        std::fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
fn update_job_error(app: &App, error: String) {
    *app.update_job.lock().unwrap() = UpdateJob {
        state: "error".into(), received: 0, total: 0, error,
    };
}
/// 五路镜像并行拉 version.json，取版本最高的一份，附带其来源镜像（下载时优先从它取文件）。
fn fetch_remote_manifest(proxy: &str) -> Option<(Value, &'static str)> {
    let best: Mutex<Option<(Value, &'static str)>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for base in UPDATE_BASES {
            let (best, proxy) = (&best, proxy);
            scope.spawn(move || {
                let agent = agent_with_proxy(proxy, Duration::from_secs(12));
                let url = format!("{base}/version.json?t={}", now_ms());
                if let Ok(resp) = http_get(&agent, &url) {
                    if resp.status() == 200 {
                        if let Ok(j) = resp_json(resp) {
                            let mut slot = best.lock().unwrap();
                            let better = slot.as_ref().map(|(cur, _)| {
                                cmp_version(
                                    j.get("version").and_then(|v| v.as_str()).unwrap_or(""),
                                    cur.get("version").and_then(|v| v.as_str()).unwrap_or(""),
                                ) == std::cmp::Ordering::Greater
                            }).unwrap_or(true);
                            if better { *slot = Some((j, base)); }
                        }
                    }
                }
            });
        }
    });
    best.into_inner().unwrap()
}
fn update_check(req: Request, proxy: String) {
    match fetch_remote_manifest(&proxy) {
        Some((j, _)) => json_resp(req, 200, &json!({"ok": true, "remote": j}), &[]),
        None => json_resp(req, 200, &json!({"ok": false, "error": "更新源都连不上，稍后再试"}), &[]),
    }
}
fn update_apply(app: Arc<App>, req: Request, proxy: String) {
    {
        let mut job = app.update_job.lock().unwrap();
        if job.state == "downloading" {
            return json_resp(req, 200, &json!({"ok": true, "started": false}), &[]);
        }
        *job = UpdateJob { state: "downloading".into(), ..Default::default() };
    }
    json_resp(req, 200, &json!({"ok": true, "started": true}), &[]);
    std::thread::spawn(move || {
        // 先拉 version.json 拿远程版本与 sha256 再下文件，不信任前端传参；
        // 拉不到清单就拒绝更新——没有清单就无从做哈希校验与防回滚，宁可不更。
        let Some((manifest, manifest_base)) = fetch_remote_manifest(&proxy) else {
            log_line("[热更新] 五路镜像都拉不到 version.json，拒绝更新（无法校验版本与哈希），本地文件未改动");
            return update_job_error(&app, "更新源都连不上，无法校验更新版本，本地文件未改动".into());
        };
        let remote_version = manifest.get("version").and_then(|v| v.as_str())
            .unwrap_or("").trim().to_string();
        if remote_version.is_empty() || version_groups(&remote_version).is_empty() {
            log_line("[热更新] version.json 缺少有效版本号，拒绝更新，本地文件未改动");
            return update_job_error(&app,
                "version.json 缺少有效版本号，已拒绝更新，本地文件未改动".into());
        }
        // 兼容旧版 version.json：没带 sha256 时保留原有校验放行，但日志明说未校验哈希；
        // 带了 sha256 就必须匹配，不匹配绝不落盘。发布侧应尽快让 version.json 带上 sha256。
        let expected_sha256: Option<String> = match manifest.get("sha256") {
            None => {
                log_line("[热更新] version.json 未提供 sha256，本次未校验哈希（兼容旧版更新源），仅做大小/标记/防回滚校验");
                None
            }
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_ascii_lowercase()),
            Some(_) => {
                log_line("[热更新] version.json 里的 sha256 字段格式异常，拒绝更新，本地文件未改动");
                return update_job_error(&app,
                    "version.json 里的 sha256 格式异常，已拒绝更新，本地文件未改动".into());
            }
        };
        let current_version = current_app_version(&app);
        match &current_version {
            Some(current) if cmp_version(&remote_version, current) != std::cmp::Ordering::Greater => {
                log_line(&format!(
                    "[热更新] 远程版本 {remote_version} 不高于当前版本 {current}，疑似镜像回滚，拒绝更新，本地文件未改动"));
                return update_job_error(&app, format!(
                    "远程版本（{remote_version}）不高于当前版本（{current}），疑似镜像回滚，已拒绝更新，本地文件未改动"));
            }
            Some(current) => log_line(&format!(
                "[热更新] 当前版本 {current}，远程版本 {remote_version}，开始下载")),
            None => log_line(
                "[热更新] 查不到本地当前版本（生效的 index.html 里解析不到 APP_VERSION），跳过版本回滚防护，仍做哈希/内容校验"),
        }
        // 优先从给出最高版本清单的镜像下文件，其余镜像作后备；
        // 某镜像文件校验不通过只拒绝该候选并换下一镜像，全部不通过才报错（报最后一个具体原因）。
        let mut bases: Vec<&str> = vec![manifest_base];
        bases.extend(UPDATE_BASES.iter().filter(|b| **b != manifest_base));
        let mut buf: Option<Vec<u8>> = None;
        let mut last_reject: Option<String> = None;
        'outer: for name in ["app-index.html.gz", "app-index.html"] {
            for base in &bases {
                let agent = agent_with_proxy(&proxy, Duration::from_secs(180));
                let url = format!("{base}/{name}?t={}", now_ms());
                let Ok(resp) = http_get(&agent, &url) else { continue };
                if resp.status() != 200 { continue; }
                let total: u64 = resp.header("content-length")
                    .and_then(|s| s.parse().ok()).unwrap_or(0);
                {
                    let mut job = app.update_job.lock().unwrap();
                    job.received = 0;
                    job.total = total;
                }
                let mut data = Vec::new();
                let mut reader = resp.into_reader();
                let mut chunk = [0u8; 65536];
                let mut ok = true;
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            data.extend_from_slice(&chunk[..n]);
                            app.update_job.lock().unwrap().received = data.len() as u64;
                            // 合法文件解压后 <2MB，原始下载超限即拒，防镜像塞大文件撑内存
                            if data.len() > 2_100_000 { ok = false; break; }
                        }
                        Err(_) => { ok = false; break; }
                    }
                }
                if !ok {
                    if data.len() > 2_100_000 {
                        last_reject = Some(format!(
                            "更新文件大小异常（超过 {} 字节），已拒绝，本地文件未改动", data.len()));
                        log_line(&format!("[热更新] 拒绝 {base}/{name}：下载体积超限"));
                    }
                    continue;
                }
                if name.ends_with(".gz") {
                    let mut out = Vec::new();
                    // 解压同样封顶，防 gzip 炸弹；合法界面 <2MB，截断后会被大小校验拒绝
                    if flate2::read::GzDecoder::new(&data[..]).take(2_000_000)
                        .read_to_end(&mut out).is_err() { continue; }
                    data = out;
                }
                match validate_update_payload(
                    &data, expected_sha256.as_deref(), current_version.as_deref()) {
                    Ok(info) => {
                        if info.sha_verified {
                            log_line(&format!("[热更新] SHA256 校验通过（远程版本 {remote_version}）"));
                        }
                        if info.version.as_deref() != Some(remote_version.as_str()) {
                            log_line(&format!(
                                "[热更新] 注意：下载文件版本 {:?} 与 version.json 版本 {remote_version} 不一致",
                                info.version));
                        }
                        buf = Some(data);
                        break 'outer;
                    }
                    Err(reason) => {
                        log_line(&format!("[热更新] 拒绝 {base}/{name}：{reason}"));
                        last_reject = Some(reason);
                        continue;
                    }
                }
            }
        }
        match buf {
            Some(data) => {
                let len = data.len() as u64;
                match write_update_atomically(&app.data, &data) {
                    Ok(()) => {
                        log_line(&format!("[热更新] 已更新到 {remote_version}（{len} 字节）"));
                        *app.update_job.lock().unwrap() = UpdateJob {
                            state: "done".into(), received: len, total: len, error: String::new(),
                        };
                    }
                    Err(e) => update_job_error(&app,
                        format!("写入更新文件失败（{e}），本地文件未改动")),
                }
            }
            None => update_job_error(&app,
                last_reject.unwrap_or_else(|| "更新源都下载失败，本地文件未改动".into())),
        }
    });
}

// ---------- 启动 ----------
fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let r = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW).spawn();
        if r.is_err() {
            let _ = std::process::Command::new("explorer").arg(url)
                .creation_flags(CREATE_NO_WINDOW).spawn();
        }
        log_line(&format!("已请求浏览器打开 {url}（若没弹出，手动打开这个地址）"));
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// 启动本地服务（阻塞）。Tauri 版在线程里调用，on_ready 回调拿到实际端口后开窗口。
pub fn serve(on_ready: Option<Box<dyn FnOnce(u16) + Send>>) {
    init_startup_log();
    let args: Vec<String> = std::env::args().collect();
    let no_open = on_ready.is_some()
        || args.iter().any(|a| a == "--no-open")
        || std::env::var("PML_NO_OPEN").is_ok();
    let data = data_dir();
    let exe_dir = std::env::current_exe().ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    // 插件注册表：内置网易云 + 外部 plugins/（exe 旁、data/、当前目录，开发用）
    let mut plugins: HashMap<String, Arc<dyn DataSource>> = HashMap::new();
    let netease: Arc<dyn DataSource> = Arc::new(pml_plugin_netease::NeteasePlugin::new());
    plugins.insert("netease".into(), netease);
    let spotify: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::SpotifyPlugin);
    plugins.insert("spotify".into(), spotify);
    let deezer: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::DeezerPlugin);
    plugins.insert("deezer".into(), deezer);
    let sc: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::SoundCloudPlugin);
    plugins.insert("soundcloud".into(), sc);
    let bili: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::BilibiliPlugin);
    plugins.insert("bilibili".into(), bili);
    let qq: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::QqMusicPlugin);
    plugins.insert("qqmusic".into(), qq);
    let kg: Arc<dyn DataSource> = Arc::new(pml_plugin_streaming::KugouPlugin);
    plugins.insert("kugou".into(), kg);
    let roots = vec![
        exe_dir.join("plugins"),
        data.join("plugins"),
        PathBuf::from("plugins"),
    ];
    for ext in external::discover(&roots) {
        let id = ext.manifest.id.clone();
        if plugins.contains_key(&id) {
            eprintln!("[插件] 跳过 {id}：与已有插件 id 冲突");
            continue;
        }
        let ext: Arc<dyn DataSource> = Arc::new(ext);
        plugins.insert(id, ext);
    }

    let sessions: HashMap<String, Session> = read_json(&data.join("sessions.json"))
        .and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();

    let app = Arc::new(App {
        data, plugins,
        sessions: Mutex::new(sessions),
        lib_cache: Mutex::new(None),
        lib_jobs: Mutex::new(HashMap::new()),
        stats_jobs: Mutex::new(HashMap::new()),
        update_job: Mutex::new(UpdateJob { state: "idle".into(), ..Default::default() }),
        verifying: Mutex::new(HashSet::new()),
    });

    let base_port: u16 = std::env::var("PORT").ok()
        .and_then(|s| s.parse().ok()).unwrap_or(8734);
    let mut server = None;
    let mut port = base_port;
    for p in base_port..base_port + 10 {
        match Server::http(("127.0.0.1", p)) {
            Ok(s) => { server = Some(s); port = p; break; }
            Err(_) => {
                // 已有 Rust 版在跑：直接打开已有实例，不起第二个
                let agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_millis(500))
                    .timeout_read(Duration::from_secs(1)).build();
                if let Ok(resp) = agent.get(&format!("http://127.0.0.1:{p}/api/ping")).call() {
                    if let Ok(j) = resp_json(resp) {
                        if j.get("serverBuild").and_then(|v| v.as_str())
                            .map(|s| s.starts_with("rust") || s.starts_with("tauri")).unwrap_or(false) {
                            log_line(&format!("私人音乐库已在运行：http://127.0.0.1:{p}"));
                            if let Some(cb) = on_ready { cb(p); }
                            else if !no_open { open_browser(&format!("http://127.0.0.1:{p}")); }
                            return;
                        }
                    }
                }
            }
        }
    }
    let server = match server {
        Some(s) => s,
        None => {
            log_line("启动失败：本地端口 8734-8743 全被占用，请关掉占用程序后重试");
            return;
        }
    };
    let url = format!("http://127.0.0.1:{port}");
    log_line(&format!("私人音乐库（Rust {SERVER_BUILD}）已启动：{url}"));
    log_line(&format!("数据目录：{}", app.data.display()));
    log_line(&format!("数据源插件：{}", app.plugins.keys().cloned().collect::<Vec<_>>().join(", ")));
    let _ = std::io::stdout().flush();
    if let Some(cb) = on_ready { cb(port); }
    else if !no_open { open_browser(&url); }

    for req in server.incoming_requests() {
        let app = app.clone();
        std::thread::spawn(move || {
            // 先读 body 的路由（discogs/stats/annotate）结果经 thread_local 带回，
            // 在这里统一 respond（tiny_http respond 消费 Request 所有权）。
            let (path, _) = parse_query(req.url());
            let needs_body = matches!(path.as_str(),
                "/api/discogs" | "/api/stats" | "/api/annotate" | "/api/ann" | "/api/my-ann" | "/api/album-meta"
                | "/api/ai/config" | "/api/ai/test" | "/api/ai/annotate" | "/api/ai/import"
                | "/api/plugin-token-login")
                && req.method() == &Method::Post;
            if needs_body {
                // 占位：handle 内部对这三条路由只填槽位、不 respond，
                // 真正的 respond 在 handle_body_route 里完成。
                handle_body_route(app, req);
            } else {
                handle(app, req);
            }
        });
    }
}

/// 需要读请求体的路由：读 body 与 respond 都在这里完成（所有权不冲突）。
fn handle_body_route(app: Arc<App>, mut req: Request) {
    let (path, _) = parse_query(req.url());
    let sid = get_sid(&req);
    let sess: Option<Session> = sid.as_ref()
        .and_then(|s| app.sessions.lock().unwrap().get(s).cloned());
    match path.as_str() {
        "/api/annotate" => {
            annotate(app.clone(), &mut req);
            let v = ANNOTATE_RESULT.with(|s| s.borrow_mut().take())
                .unwrap_or_else(|| json!({"ok": false, "error": "自动标注失败"}));
            json_resp(req, 200, &v, &[]);
        }
        "/api/ann" | "/api/my-ann" | "/api/album-meta" => {
            // 标注查询要求已登录：无账号什么都不给，标注只给本人收藏/按 id 查
            if sess.is_none() {
                return json_resp(req, 401, &json!({"error": "not logged in"}), &[]);
            }
            let body: Value = serde_json::from_str(&read_body(&mut req, 5_000_000))
                .unwrap_or(json!({}));
            let ids: Vec<u64> = body.get("ids").and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
            let result = match path.as_str() {
                "/api/ann" => ann_db::ann_by_ids(&app.data, &ids),
                "/api/album-meta" => ann_db::album_meta(&app.data, &ids),
                _ => {
                    let keys: Vec<(String, String)> = body.get("keys").and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|k| {
                            let arr = k.as_array()?;
                            Some((arr.first()?.as_str()?.to_string(),
                                  arr.get(1)?.as_str()?.to_string()))
                        }).collect()).unwrap_or_default();
                    ann_db::my_ann(&app.data, &ids, &keys)
                }
            };
            match result {
                Ok(v) => json_resp(req, 200, &v, &[]),
                Err(e) => err_resp(req, 500, &e),
            }
        }
        "/api/ai/config" | "/api/ai/test" | "/api/ai/annotate" | "/api/ai/import" => {
            if sess.is_none() {
                return json_resp(req, 401, &json!({"error": "not logged in"}), &[]);
            }
            let body: Value = serde_json::from_str(&read_body(&mut req, 5_000_000))
                .unwrap_or(json!({}));
            let result = match path.as_str() {
                "/api/ai/config" => Ok(ai::save_config(&app.data, &body)),
                "/api/ai/test" => ai::test(&app.data),
                "/api/ai/import" => ai::import_ann(&app.data, &body),
                _ => ai::annotate(&app.data, &body),
            };
            match result {
                Ok(v) => json_resp(req, 200, &v, &[]),
                Err(e) => err_resp(req, 502, &e),
            }
        }
        "/api/plugin-token-login" => {
            // cookie/UID 登录（B站填 UID，QQ/酷狗粘贴自己 cookie，只存本机）
            let body: Value = serde_json::from_str(&read_body(&mut req, 200_000))
                .unwrap_or(json!({}));
            let pid = body.get("plugin").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let token = body.get("token").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if token.is_empty() { return err_resp(req, 400, "没填登录信息"); }
            let cred = json!({"access_token": token}).to_string();
            match app.plugin(&pid).map(|p| p.account(&cred)) {
                Some(Ok(Some(account))) => {
                    if let Some(old) = &sid { app.sessions.lock().unwrap().remove(old); }
                    app.clear_user_caches();
                    let new_sid = rand_hex(16);
                    app.sessions.lock().unwrap().insert(new_sid.clone(), Session {
                        plugin_id: pid.clone(), credential: cred.clone(), uid: account.uid.clone(),
                        nickname: account.nickname.clone(), avatar: account.avatar,
                        verified_at: now_ms(),
                    });
                    app.save_plugin_cred(&pid, &cred);
                    app.save_sessions();
                    json_resp(req, 200, &json!({"ok": true, "nickname": account.nickname}),
                        &[("Set-Cookie", &format!("sid={new_sid}; HttpOnly; Path=/; Max-Age={}", 86400 * 30))]);
                }
                Some(Ok(None)) => err_resp(req, 401, "登录信息无效或已失效"),
                Some(Err(e)) => err_resp(req, 502, &e.0),
                None => err_resp(req, 400, "插件不存在"),
            }
        }
        "/api/discogs" | "/api/stats" => {
            let Some(sess) = sess else {
                return json_resp(req, 401, &json!({"error": "not logged in"}), &[]);
            };
            if path == "/api/discogs" {
                // unlink 也走 discogs_post，结果槽位为空时按 unlink 成功回
                let body_peek = DISCOGS_RESULT.with(|s| s.borrow_mut().take());
                drop(body_peek);
                discogs_post(app.clone(), &mut req, &sess);
                match DISCOGS_RESULT.with(|s| s.borrow_mut().take()) {
                    Some(Ok(v)) => json_resp(req, 200, &v, &[]),
                    Some(Err((status, msg))) => err_resp(req, status, &msg),
                    None => json_resp(req, 200, &json!({
                        "ok": true, "username": "", "items": Value::Null,
                        "serverBuild": server_build(),
                    }), &[]),
                }
            } else {
                let Some(plugin) = app.plugin(&sess.plugin_id) else {
                    return err_resp(req, 500, "数据源插件已卸载");
                };
                stats_post(app.clone(), &mut req, sess, plugin);
                let v = STATS_RESULT.with(|s| s.borrow_mut().take())
                    .unwrap_or_else(|| json!({"state": "none"}));
                json_resp(req, 200, &v, &[]);
            }
        }
        _ => err_resp(req, 404, "not found"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn norm_exact_match_rules() {
        assert_eq!(norm("Blue Monday '88"), norm("blue monday 88"));
        assert_eq!(norm("Song (Remastered)"), "song");
        assert_ne!(norm("Blue Monday"), norm("Blue Monday '88"));
    }
    #[test]
    fn cmp_version_orders_builds() {
        use std::cmp::Ordering::*;
        // 原 ver_key 的两条排序意图保留
        assert_eq!(cmp_version("2026-12-27-10000.44", "2026-12-27-10000.9"), Greater);
        assert_eq!(cmp_version("2026-12-28-10000.45-rust1", "2026-12-27-10000.44"), Greater);
        // 相等与降级
        assert_eq!(cmp_version("2026-12-29-61648.63", "2026-12-29-61648.63"), Equal);
        assert_eq!(cmp_version("2026-12-29-61648.60", "2026-12-29-61648.63"), Less);
        // 内嵌版 semver 与热更新版日期-build 跨格式：热更新版恒更高，semver 内部按段比
        assert_eq!(cmp_version("2026-12-29-61648.63", "1.0.2"), Greater);
        assert_eq!(cmp_version("1.1.0", "1.0.2"), Greater);
        assert_eq!(cmp_version("1.0.10", "1.0.2"), Greater);
        assert_eq!(cmp_version("1.0", "1.0.0"), Equal);
        // 无数字段的版本号排在正常版本之下
        assert_eq!(cmp_version("abc", "1.0.2"), Less);
        assert_eq!(cmp_version("1.0.2", ""), Greater);
    }
    #[test]
    fn parse_app_version_finds_assignment_only() {
        assert_eq!(
            parse_app_version(r#"<script>window.APP_VERSION="2026-12-29-61648.63";</script>"#).as_deref(),
            Some("2026-12-29-61648.63"));
        assert_eq!(parse_app_version("APP_VERSION='1.0.2'").as_deref(), Some("1.0.2"));
        // 用法不是赋值：跳过，继续找后面的真赋值
        assert_eq!(
            parse_app_version(r#"x===window.APP_VERSION; String(window.APP_VERSION||''); APP_VERSION = "2.0""#).as_deref(),
            Some("2.0"));
        assert_eq!(parse_app_version("没有版本号"), None);
        assert_eq!(parse_app_version(r#"APP_VERSION="""#), None);
    }
    fn update_payload(version: &str) -> Vec<u8> {
        let mut s = format!(
            "<title>私人音乐库</title><script>window.APP_VERSION=\"{version}\";</script>/api/ann");
        while s.len() < 210_000 { s.push_str("<!-- padding -->"); }
        s.into_bytes()
    }
    #[test]
    fn validate_payload_sha256_match_and_mismatch() {
        let data = update_payload("2026-12-29-61648.63");
        let good = sha256_hex(&data);
        // 已知向量锚定哈希实现本身
        assert_eq!(sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let ok = validate_update_payload(&data, Some(&good), Some("2026-12-29-61648.60")).unwrap();
        assert!(ok.sha_verified);
        assert_eq!(ok.version.as_deref(), Some("2026-12-29-61648.63"));
        // 大写 hex 也认
        assert!(validate_update_payload(&data, Some(&good.to_ascii_uppercase()), None).is_ok());
        // 不匹配直接拒绝
        let bad = "0".repeat(64);
        let err = validate_update_payload(&data, Some(&bad), None).unwrap_err();
        assert!(err.contains("SHA256"), "{err}");
        // sha256 字段格式异常也拒绝
        let err = validate_update_payload(&data, Some("xyz"), None).unwrap_err();
        assert!(err.contains("sha256"), "{err}");
        // 旧版 version.json 无 sha256：兼容放行，但明确标记未校验哈希
        let legacy = validate_update_payload(&data, None, Some("1.0.2")).unwrap();
        assert!(!legacy.sha_verified);
    }
    #[test]
    fn validate_payload_rejects_rollback_and_bad_content() {
        // 文件自身版本 <= 当前版本：拒绝（相等也不重装）
        let same = update_payload("2026-12-29-61648.63");
        let err = validate_update_payload(&same, None, Some("2026-12-29-61648.63")).unwrap_err();
        assert!(err.contains("回滚"), "{err}");
        let older = update_payload("2026-12-29-61648.60");
        assert!(validate_update_payload(&older, None, Some("2026-12-29-61648.63")).is_err());
        // 查不到当前版本时不因版本被拒（其余校验仍在）
        assert!(validate_update_payload(&older, None, None).is_ok());
        // 旧校验仍生效：太小、缺标记、过大
        let small = "<title>私人音乐库</title>APP_VERSION=\"9\"/api/ann".as_bytes();
        assert!(validate_update_payload(small, None, None).unwrap_err().contains("大小"));
        let no_marker = String::from_utf8(update_payload("2026-12-29-61648.64")).unwrap()
            .replace("/api/ann", "/api/xyz").into_bytes(); // 破坏 /api/ann 标记
        assert!(validate_update_payload(&no_marker, None, None).unwrap_err().contains("标记"));
        let mut huge = update_payload("2026-12-29-61648.64");
        huge.resize(2_000_000, b'x');
        assert!(validate_update_payload(&huge, None, None).unwrap_err().contains("大小"));
    }
    #[test]
    fn write_update_atomically_replaces_and_keeps_bak() {
        let dir = std::env::temp_dir().join(format!("pml-update-test-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), b"old").unwrap();
        write_update_atomically(&dir, b"new-content").unwrap();
        assert_eq!(std::fs::read(dir.join("index.html")).unwrap(), b"new-content");
        assert_eq!(std::fs::read(dir.join("index.html.bak")).unwrap(), b"old");
        // 不留临时文件
        let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        // 失败不留半截：target 是目录时 rename 必失败，目录与临时文件都应干净
        let dir2 = std::env::temp_dir().join(format!("pml-update-test2-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(dir2.join("index.html")).unwrap();
        assert!(write_update_atomically(&dir2, b"new-content").is_err());
        assert!(dir2.join("index.html").is_dir());
        let leftovers: Vec<_> = std::fs::read_dir(&dir2).unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }
}
