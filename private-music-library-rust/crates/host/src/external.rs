//! 外部数据源插件：独立可执行程序 + stdio JSON-RPC（协议见 PLUGIN.md）。
//! 本体每次调用 spawn 一次插件进程：stdin 写一行请求、stdout 读一行响应，
//! stderr 透传到本体日志。凭据只出现在发给该插件自己的请求里。

use pml_plugin_api::rpc::{Request, Response};
use pml_plugin_api::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

pub struct ExternalPlugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
}

impl ExternalPlugin {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let cmd = self.manifest.command.clone()
            .ok_or_else(|| PluginError(format!("插件 {} 未声明 command", self.manifest.id)))?;
        // command 带路径或插件目录里有同名文件 -> 相对插件目录；否则按 PATH 查找（如 python3）
        let in_dir = self.dir.join(&cmd);
        let exe = if in_dir.exists() || cmd.contains('/') || cmd.contains('\\') { in_dir } else { PathBuf::from(&cmd) };
        let mut child: Child = Command::new(&exe)
            .args(&self.manifest.args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| PluginError(format!("启动插件 {} 失败（{}）：{e}", self.manifest.id, exe.display())))?;
        let req = Request { id: 1, method: method.into(), params };
        {
            let stdin = child.stdin.as_mut().unwrap();
            let _ = writeln!(stdin, "{}", serde_json::to_string(&req).unwrap());
        }
        child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = tx.send(line);
        });
        let line = match rx.recv_timeout(timeout) {
            Ok(l) => l,
            Err(_) => {
                let _ = child.kill();
                return err(format!("插件 {} 响应超时（{} 秒）", self.manifest.id, timeout.as_secs()));
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        if line.trim().is_empty() {
            return err(format!("插件 {} 无响应（method={method}），请看插件 stderr 输出", self.manifest.id));
        }
        let resp: Response = serde_json::from_str(line.trim())
            .map_err(|e| PluginError(format!("插件 {} 返回不是合法 JSON-RPC：{e}", self.manifest.id)))?;
        if let Some(e) = resp.error { return err(e); }
        Ok(resp.result.unwrap_or(Value::Null))
    }
}

impl DataSource for ExternalPlugin {
    fn manifest(&self) -> Manifest { self.manifest.clone() }

    fn qr_key(&self) -> Result<String> {
        let v = self.call("qr_key", json!({}), Duration::from_secs(20))?;
        v.get("key").and_then(|k| k.as_str()).map(|s| s.to_string())
            .ok_or_else(|| PluginError("插件 qr_key 未返回 key".into()))
    }
    fn qr_check(&self, key: &str) -> Result<QrCheck> {
        let v = self.call("qr_check", json!({"key": key}), Duration::from_secs(20))?;
        serde_json::from_value(v).map_err(|e| PluginError(format!("插件 qr_check 返回形状不对：{e}")))
    }
    fn account(&self, credential: &str) -> Result<Option<Account>> {
        let v = self.call("account", json!({"credential": credential}), Duration::from_secs(20))?;
        if v.is_null() { return Ok(None); }
        serde_json::from_value(v).map(Some)
            .map_err(|e| PluginError(format!("插件 account 返回形状不对：{e}")))
    }
    fn library(&self, credential: &str, uid: &str,
               on_progress: &(dyn Fn(LibraryProgress, Option<Library>) + Sync)) -> Result<Library> {
        on_progress(LibraryProgress { stage: format!("通过插件 {} 拉取收藏…", self.manifest.name),
            page: 0, albums: 0, total: 0 }, None);
        let v = self.call("library", json!({"credential": credential, "uid": uid}), Duration::from_secs(120))?;
        serde_json::from_value(v).map_err(|e| PluginError(format!("插件 library 返回形状不对：{e}")))
    }
    fn album_tracks(&self, credential: &str, album_id: &str) -> Result<Vec<Value>> {
        let v = self.call("album_tracks", json!({"credential": credential, "albumId": album_id}), Duration::from_secs(30))?;
        Ok(v.as_array().cloned().unwrap_or_default())
    }
    fn playlist_tracks(&self, credential: &str, playlist_id: &str) -> Result<Vec<Value>> {
        let v = self.call("playlist_tracks", json!({"credential": credential, "playlistId": playlist_id}), Duration::from_secs(60))?;
        Ok(v.as_array().cloned().unwrap_or_default())
    }
    fn song_url(&self, credential: &str, song_id: &str, br: u64) -> Result<SongUrl> {
        let v = self.call("song_url", json!({"credential": credential, "songId": song_id, "br": br}), Duration::from_secs(30))?;
        serde_json::from_value(v).map_err(|e| PluginError(format!("插件 song_url 返回形状不对：{e}")))
    }
    // 可选能力同样走 JSON-RPC 转发：插件不实现就返回 error，
    // 本体把 error 原样给用户，绝不冒充支持（见 PLUGIN.md 方法一览）。
    fn search_song(&self, credential: &str, name: &str, artist: &str) -> Result<Option<String>> {
        let v = self.call("search_song",
            json!({"credential": credential, "name": name, "artist": artist}),
            Duration::from_secs(30))?;
        if v.is_null() { return Ok(None); }
        Ok(v.get("id").map(|x| x.as_str().map(|s| s.to_string())
            .unwrap_or_else(|| x.to_string())).filter(|s| !s.is_empty()))
    }
    fn lyric(&self, credential: &str, song_id: &str) -> Result<String> {
        let v = self.call("lyric",
            json!({"credential": credential, "songId": song_id}), Duration::from_secs(30))?;
        Ok(v.as_str().map(|s| s.to_string())
            .or_else(|| v.get("lrc").and_then(|x| x.as_str()).map(|s| s.to_string()))
            .unwrap_or_default())
    }
    fn search_online(&self, credential: &str, q: &str) -> Result<Value> {
        self.call("search_online", json!({"credential": credential, "q": q}),
            Duration::from_secs(30))
    }
    fn favorite(&self, credential: &str, kind: &str, id: &str, target: &str) -> Result<()> {
        self.call("favorite",
            json!({"credential": credential, "kind": kind, "id": id, "target": target}),
            Duration::from_secs(30))?;
        Ok(())
    }
    fn oauth_url(&self, client_id: &str, redirect: &str, state: &str) -> Result<String> {
        let v = self.call("oauth_url",
            json!({"clientId": client_id, "redirect": redirect, "state": state}),
            Duration::from_secs(20))?;
        v.as_str().map(|s| s.to_string())
            .or_else(|| v.get("url").and_then(|x| x.as_str()).map(|s| s.to_string()))
            .ok_or_else(|| PluginError("插件 oauth_url 未返回 url".into()))
    }
    fn oauth_exchange(&self, code: &str, client_id: &str, client_secret: &str,
                      redirect: &str) -> Result<(String, Account)> {
        let v = self.call("oauth_exchange",
            json!({"code": code, "clientId": client_id,
                   "clientSecret": client_secret, "redirect": redirect}),
            Duration::from_secs(30))?;
        let credential = v.get("credential").and_then(|x| x.as_str())
            .ok_or_else(|| PluginError("插件 oauth_exchange 未返回 credential".into()))?
            .to_string();
        let account: Account = serde_json::from_value(
            v.get("account").cloned().unwrap_or(Value::Null))
            .map_err(|e| PluginError(format!("插件 oauth_exchange account 形状不对：{e}")))?;
        Ok((credential, account))
    }
    fn album_ids(&self, credential: &str, uid: &str) -> Result<Vec<String>> {
        // 外部插件可不实现 album_ids：走默认 library() 推导
        match self.call("album_ids", json!({"credential": credential, "uid": uid}), Duration::from_secs(60)) {
            Ok(v) => Ok(v.as_array().map(|a| a.iter()
                .map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_else(|| x.to_string()))
                .collect()).unwrap_or_default()),
            Err(_) => {
                let lib = self.library(credential, uid, &|_, _| {})?;
                Ok(lib.albums.iter().filter_map(|a| a.get(5).map(|v| match v {
                    Value::Number(n) => n.to_string(),
                    Value::String(s) => s.clone(),
                    _ => String::new(),
                })).filter(|s| !s.is_empty()).collect())
            }
        }
    }
}

/// 扫描插件目录：`<dir>/*/plugin.json`。坏清单跳过并打日志，不阻断启动。
pub fn discover(roots: &[PathBuf]) -> Vec<ExternalPlugin> {
    let mut out = Vec::new();
    let mut seen_dirs = std::collections::HashSet::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        for e in entries.flatten() {
            let dir = e.path();
            let canon = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            if !seen_dirs.insert(canon) { continue; } // exe 旁与 cwd 同目录时不重复发现
            let manifest_path = dir.join("plugin.json");
            let Ok(text) = std::fs::read_to_string(&manifest_path) else { continue };
            match serde_json::from_str::<Manifest>(&text) {
                Ok(mut m) => {
                    if m.id.is_empty() || m.command.is_none() {
                        eprintln!("[插件] 跳过 {}：id/command 缺失", manifest_path.display());
                        continue;
                    }
                    m.builtin = false;
                    crate::log_line(&format!("[插件] 发现外部数据源：{}（{} v{}）", m.name, m.id, m.version));
                    out.push(ExternalPlugin { manifest: m, dir });
                }
                Err(e) => eprintln!("[插件] 跳过 {}：清单解析失败 {e}", manifest_path.display()),
            }
        }
    }
    out
}
