//! AI 标注接入口：用户自带任意 OpenAI 兼容接口（DeepSeek/通义/Kimi/GLM/
//! OpenAI/Ollama 本地等），软件把缺情绪/曲风/发行信息的歌曲发给用户自己的 AI 标注，
//! 结果存本机 ai-ann.json，不覆盖内置标注，标「AI」来源。
//! API Key 只存本机 data/ai-config.json，只发往用户填的接口地址，不回传前端。
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use crate::{now_ms, read_json, write_private};

fn cfg_path(data: &Path) -> std::path::PathBuf { data.join("ai-config.json") }
fn ann_path(data: &Path) -> std::path::PathBuf { data.join("ai-ann.json") }

pub fn get_config(data: &Path) -> Value {
    let c = read_json(&cfg_path(data)).unwrap_or(json!({}));
    json!({
        "ok": true,
        "baseUrl": c.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("https://api.deepseek.com/v1"),
        "model": c.get("model").and_then(|v| v.as_str()).unwrap_or("deepseek-chat"),
        "hasKey": c.get("apiKey").and_then(|v| v.as_str()).map(|k| !k.is_empty()).unwrap_or(false),
    })
}

pub fn save_config(data: &Path, body: &Value) -> Value {
    let mut c = read_json(&cfg_path(data)).unwrap_or(json!({}));
    if let Some(v) = body.get("baseUrl").and_then(|v| v.as_str()) {
        c["baseUrl"] = json!(v.trim().trim_end_matches('/'));
    }
    if let Some(v) = body.get("model").and_then(|v| v.as_str()) {
        c["model"] = json!(v.trim());
    }
    // 空 key 表示不改（前端不回显已存 key）
    if let Some(v) = body.get("apiKey").and_then(|v| v.as_str()) {
        if !v.trim().is_empty() { c["apiKey"] = json!(v.trim()); }
    }
    write_private(&cfg_path(data), c.to_string().as_bytes());
    get_config(data)
}

fn load_cfg(data: &Path) -> Result<(String, String, String), String> {
    let c = read_json(&cfg_path(data)).unwrap_or(json!({}));
    let base = c.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("").trim_end_matches('/').to_string();
    let model = c.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let key = c.get("apiKey").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if base.is_empty() || model.is_empty() {
        return Err("先在设置里填 AI 接口地址和模型名".into());
    }
    if key.is_empty() && !base.contains("localhost") && !base.contains("127.0.0.1") {
        return Err("先在设置里填你自己的 AI API Key（只存本机）".into());
    }
    Ok((base, model, key))
}

fn chat(data: &Path, system: &str, user: &str) -> Result<String, String> {
    let (base, model, key) = load_cfg(data)?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(120))
        .build();
    let mut req = agent.post(&format!("{base}/chat/completions"))
        .set("Content-Type", "application/json");
    if !key.is_empty() { req = req.set("Authorization", &format!("Bearer {key}")); }
    let body = json!({
        "model": model, "temperature": 0.2,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
    });
    let resp = req.send_json(body).map_err(|e| match e {
        ureq::Error::Status(code, r) => {
            let t = r.into_string().unwrap_or_default();
            format!("AI 接口返回 {code}：{}", t.chars().take(200).collect::<String>())
        }
        other => format!("连不上 AI 接口：{other}"),
    })?;
    let text = resp.into_string().map_err(|e| format!("AI 接口响应读取失败：{e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "AI 接口返回不是 JSON".to_string())?;
    v.pointer("/choices/0/message/content").and_then(|c| c.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "AI 接口返回里没有内容（检查接口地址/模型名）".to_string())
}

pub fn test(data: &Path) -> Result<Value, String> {
    let out = chat(data, "只回复两个字：正常", "ping")?;
    Ok(json!({"ok": true, "reply": out.chars().take(50).collect::<String>()}))
}

const MOODS: [&str; 14] = ["开心","忧郁","愤怒","平静","梦幻","怀旧","热血","孤独","浪漫","神秘","治愈","压抑","兴奋","慵懒"];

const SYSTEM: &str = "你是音乐标注员。输入按专辑分组：先按专辑查一次发行时间、发行公司/厂牌、简短介绍和曲风依据，同专辑曲目共用这三项，不要逐首重复查；再逐首定情绪、能量和曲风微调，同一专辑内情绪/能量可以不同，不要整张专辑套同一个值。只输出 JSON 数组，不要解释。\
每项格式 {\"id\":歌曲id,\"moods\":[\"情绪1\",\"情绪2\"],\"genres\":[\"曲风1\"],\"energy\":1到10整数,\"rd\":\"发行时间或null\",\"lb\":\"发行公司/厂牌或null\",\"intro\":\"简短介绍或null\"}。\
情绪从：开心 忧郁 愤怒 平静 梦幻 怀旧 热血 孤独 浪漫 神秘 治愈 压抑 兴奋 慵懒 中选 1-3 个。\
曲风用通行英文或中文风格名 1-2 个。rd 精确到能查证的程度（年或年月日），lb 写发行公司/厂牌（自发行无厂牌给 null），intro 只写一句可查证的事实，如谁的第几张录音室专辑/EP/单曲收录曲，序数查不到就不写序数，不要背景故事、不要评价。\
不认识的歌 moods/genres 给空数组、energy/rd/lb/intro 给 null，唯一可信数据源：Discogs、Rate Your Music、Pitchfork、MusicBrainz、Bandcamp、Beatport、AllMusic、Wikipedia、艺人官网/厂牌页；各站标签互相对比，一致才采信，冲突以多数和更专的站为准；能联网就先查再标，不能联网或查不到就给空，空标签在全部可标注的标注完后再次搜索重试；绝不编造。";

fn clean_list(v: Option<&Value>, max: usize, allowed: Option<&[&str]>) -> Value {
    let mut out: Vec<Value> = Vec::new();
    if let Some(arr) = v.and_then(|x| x.as_array()) {
        for it in arr {
            if let Some(t) = it.as_str() {
                let t = t.trim();
                if t.is_empty() || out.iter().any(|x| x.as_str() == Some(t)) { continue; }
                if let Some(a) = allowed { if !a.contains(&t) { continue; } }
                out.push(json!(t.chars().take(40).collect::<String>()));
                if out.len() >= max { break; }
            }
        }
    }
    Value::Array(out)
}

fn clean_text(v: Option<&Value>, max: usize) -> Value {
    match v.and_then(|x| x.as_str()).map(|t| t.trim()).filter(|t| !t.is_empty()) {
        Some(t) => json!(t.chars().take(max).collect::<String>()),
        None => Value::Null,
    }
}

fn clean_energy(v: Option<&Value>) -> Value {
    match v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f.round() as i64))) {
        Some(e) if (1..=10).contains(&e) => json!(e),
        _ => Value::Null,
    }
}

/// 把一批歌曲按专辑+艺人分组，同专辑只查一次发行信息。
fn group_by_album(songs: &[Value]) -> Vec<Value> {
    let mut groups: Vec<Value> = Vec::new();
    for s in songs {
        let album = s.get("album").and_then(|v| v.as_str()).unwrap_or("");
        let artist = s.get("artist").and_then(|v| v.as_str()).unwrap_or("");
        let track = json!({"id": s.get("id"), "name": s.get("name"), "artist": s.get("artist")});
        if let Some(g) = groups.iter_mut().find(|g| {
            g.get("album").and_then(|v| v.as_str()) == Some(album)
                && g.get("artist").and_then(|v| v.as_str()) == Some(artist)
        }) {
            g["tracks"].as_array_mut().unwrap().push(track);
        } else {
            groups.push(json!({"album": album, "artist": artist, "tracks": [track]}));
        }
    }
    groups
}

/// 批量标注：songs=[{id,name,artist,album}]，按专辑分组发给 AI，
/// 结果合并进 ai-ann.json。空结果也留一条 tried 记录，前端据此
/// 在全部可标注的标完后才重试，不反复刷同一批空标签。
pub fn annotate(data: &Path, body: &Value) -> Result<Value, String> {
    let songs = body.get("songs").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if songs.is_empty() { return Err("没有要标注的歌曲".into()); }
    if songs.len() > 50 { return Err("一批最多 50 首（前端按 300 首分 6 次发）".into()); }
    let groups = group_by_album(&songs);
    let out = chat(data, SYSTEM, &format!("按专辑分组标注这些歌（专辑数 {}）：{}",
        groups.len(), Value::Array(groups)))?;
    let start = out.find('[').ok_or("AI 返回里没有 JSON 数组")?;
    let end = out.rfind(']').ok_or("AI 返回 JSON 不完整")?;
    let arr: Vec<Value> = serde_json::from_str(&out[start..=end])
        .map_err(|e| format!("AI 返回 JSON 解析失败：{e}"))?;
    let (_, model, _) = load_cfg(data)?;
    let mut store = read_json(&ann_path(data)).unwrap_or(json!({}));
    let want: std::collections::HashSet<u64> = songs.iter()
        .filter_map(|s| s.get("id").and_then(|v| v.as_u64()
            .or_else(|| v.as_str().and_then(|x| x.parse().ok())))).collect();
    let mut saved = 0;
    let mut empty: Vec<u64> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in &arr {
        let Some(id) = item.get("id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok()))) else { continue };
        if !want.contains(&id) || !seen.insert(id) { continue; }
        let moods = clean_list(item.get("moods"), 3, Some(&MOODS));
        let genres = clean_list(item.get("genres"), 2, None);
        let energy = clean_energy(item.get("energy"));
        let rd = clean_text(item.get("rd"), 32);
        let lb = clean_text(item.get("lb"), 80);
        let intro = clean_text(item.get("intro"), 120);
        let has = !moods.as_array().unwrap().is_empty() || !genres.as_array().unwrap().is_empty()
            || !energy.is_null() || !rd.is_null() || !lb.is_null() || !intro.is_null();
        // 合并时不冲掉本机已有的 AI 标注字段（空值不覆盖有值）
        let prev = store.get(&id.to_string()).cloned().unwrap_or(json!({}));
        let pick = |new: Value, key: &str| if new.is_null()
            || new.as_array().map(|a| a.is_empty()).unwrap_or(false) {
            prev.get(key).cloned().unwrap_or(new) } else { new };
        store[id.to_string()] = json!({
            "m": pick(moods, "m"), "g": pick(genres, "g"), "e": pick(energy, "e"),
            "rd": pick(rd, "rd"), "lb": pick(lb, "lb"), "intro": pick(intro, "intro"),
            "model": model, "at": now_ms(), "src": "ai", "tried": true,
        });
        if has { saved += 1; } else { empty.push(id); }
    }
    // AI 没返回的歌也算空，进待重试（不编造）
    for id in &want {
        if !seen.contains(id) {
            empty.push(*id);
            if store.get(&id.to_string()).is_none() {
                store[id.to_string()] = json!({"m": [], "g": [], "e": null, "rd": null,
                    "lb": null, "intro": null, "model": model, "at": now_ms(),
                    "src": "ai", "tried": true});
            }
        }
    }
    write_private(&ann_path(data), store.to_string().as_bytes());
    Ok(json!({"ok": true, "saved": saved, "total": songs.len(),
        "empty": empty, "ann": store}))
}

pub fn all_ann(data: &Path) -> Value {
    json!({"ok": true, "ann": read_json(&ann_path(data)).unwrap_or(json!({}))})
}

/// 外部 AI 工具（Claude Code/Codex/脚本）导入标注：同格式 JSON 直接合并。
pub fn import_ann(data: &Path, body: &Value) -> Result<Value, String> {
    let items = body.get("ann").and_then(|v| v.as_object())
        .ok_or("格式应为 {\"ann\":{\"<歌曲id>\":{\"m\":[情绪],\"g\":[曲风],\"e\":能量,\"rd\":发行时间,\"lb\":发行公司,\"intro\":简短介绍}}}")?;
    let mut store = read_json(&ann_path(data)).unwrap_or(json!({}));
    let mut saved = 0;
    for (id, v) in items {
        if id.parse::<u64>().is_err() { continue; }
        store[id] = json!({
            "m": clean_list(v.get("m"), 3, Some(&MOODS)),
            "g": clean_list(v.get("g"), 2, None),
            "e": clean_energy(v.get("e")),
            "rd": clean_text(v.get("rd").or_else(|| v.get("releaseDate")), 32),
            "lb": clean_text(v.get("lb").or_else(|| v.get("label")), 80),
            "intro": clean_text(v.get("intro"), 120),
            "tried": true,
            "model": v.get("model").and_then(|x| x.as_str()).unwrap_or("external-ai"),
            "at": now_ms(), "src": "ai-import",
        });
        saved += 1;
    }
    write_private(&ann_path(data), store.to_string().as_bytes());
    Ok(json!({"ok": true, "saved": saved}))
}
