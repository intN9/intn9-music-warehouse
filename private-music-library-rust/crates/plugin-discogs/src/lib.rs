//! Discogs 实体收藏：引导页填用户名 + 个人 token（2026-12 起 API 全部要求鉴权）。
//! token 只由本体按账号隔离存本机，本插件不落盘、不回传、不打日志。

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use pml_plugin_api::*;
use serde_json::{json, Value};
use std::time::Duration;

fn discogs_type(formats: &Value) -> String {
    let names: Vec<String> = formats.as_array()
        .map(|a| a.iter().filter_map(|f| f.get("name").and_then(|n| n.as_str()).map(|s| s.to_string())).collect())
        .unwrap_or_default();
    if names.iter().any(|n| n.to_lowercase().contains("vinyl")) { return "黑胶".into(); }
    if names.iter().any(|n| n.to_lowercase().starts_with("cd")) { return "CD".into(); }
    if names.iter().any(|n| n.to_lowercase().contains("cassette")) { return "磁带".into(); }
    names.first().cloned().unwrap_or_else(|| "实体".into())
}

/// 拉取公开收藏（上限 5000 张）。错误文案与旧版一致，明确告诉用户怎么办。
pub fn fetch_collection(username: &str, token: &str) -> Result<Vec<Value>> {
    let mut b = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(20));
    if let Ok(p) = std::env::var("https_proxy").or_else(|_| std::env::var("HTTPS_PROXY")) {
        if let Ok(proxy) = ureq::Proxy::new(&p) { b = b.proxy(proxy); }
    }
    let agent = b.build();
    let mut items = Vec::new();
    let (mut page, mut pages) = (1u64, 1u64);
    while page <= pages && page <= 50 {
        let url = format!(
            "https://api.discogs.com/users/{}/collection/folders/0/releases?per_page=100&page={page}&sort=added&sort_order=desc",
            utf8_percent_encode(username, NON_ALPHANUMERIC));
        let resp = agent.get(&url)
            .set("User-Agent", "PrivateMusicLibrary/0.1 +https://github.com/intN9/intn9-music-warehouse")
            .set("Accept", "application/vnd.discogs.v2.discogs+json")
            .set("Authorization", &format!("Discogs token={token}"))
            .call();
        let resp = match resp {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                return err(match code {
                    404 => "Discogs 用户不存在，或该用户的收藏未设为公开".to_string(),
                    401 | 403 => "Discogs token 无效或已失效，请到 discogs.com/settings/developers 重新生成 token 后再试（收藏也要设为公开）".to_string(),
                    429 => "Discogs 请求太频繁，请等一分钟再试".to_string(),
                    _ => { let _ = r; format!("Discogs 返回 {code}，请稍后重试") }
                });
            }
            Err(e) => {
                let s = e.to_string();
                return err(if s.contains("timed out") || s.contains("timeout") {
                    "连接 Discogs 超时，请检查网络后重试".to_string()
                } else { "连不上 Discogs，请检查网络后重试".to_string() });
            }
        };
        let text = resp.into_string().map_err(|_| PluginError("Discogs 返回数据异常，请稍后重试".into()))?;
        let j: Value = serde_json::from_str(&text).map_err(|_| PluginError("Discogs 返回数据异常，请稍后重试".into()))?;
        let releases = j.get("releases").and_then(|v| v.as_array())
            .ok_or_else(|| PluginError("Discogs 返回数据异常，请稍后重试".into()))?;
        pages = j.get("pagination").and_then(|p| p.get("pages")).and_then(|v| v.as_u64()).unwrap_or(1);
        for rel in releases {
            let bi = rel.get("basic_information").cloned().unwrap_or(Value::Null);
            let artist = bi.get("artists").and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                    .map(|n| {
                        // 去掉 "Artist (2)" 式消歧后缀
                        if let Some(p) = n.rfind(" (") {
                            if n.ends_with(')') && n[p + 2..n.len() - 1].chars().all(|c| c.is_ascii_digit()) {
                                return n[..p].to_string();
                            }
                        }
                        n.to_string()
                    })
                    .filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/"))
                .unwrap_or_default();
            items.push(json!({
                "artist": artist,
                "album": bi.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                "type": discogs_type(bi.get("formats").unwrap_or(&Value::Null)),
                "year": bi.get("year").cloned().unwrap_or(json!("")),
                "label": bi.get("labels").and_then(|v| v.as_array()).and_then(|a| a.first())
                    .and_then(|l| l.get("name")).and_then(|v| v.as_str()).unwrap_or(""),
                "pic": bi.get("cover_image").and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| bi.get("thumb").and_then(|v| v.as_str())).unwrap_or(""),
                "discogsId": rel.get("id").cloned()
                    .unwrap_or_else(|| bi.get("id").cloned().unwrap_or(json!(0))),
            }));
        }
        page += 1;
        if page <= pages { std::thread::sleep(Duration::from_millis(400)); } // 避开限流
    }
    Ok(items)
}
