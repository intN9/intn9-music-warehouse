//! 标注库 SQLite 按需查询：标注不进 JS 内存，前端只拿当前页需要的行。
//! 公开源码内嵌的是空库占位（只有表结构、零行，见 ANNOTATIONS.md 与
//! tools/make_empty_annotations.py）；标注靠自动分析与可选 AI 导入在本机
//! 逐步补齐。数据目录里已有 annotations.db 时绝不覆盖——用户自己放的
//! 标注库、或旧版本留下的库，都原样保留。
use rusqlite::{params_from_iter, Connection};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

const DB_GZ: &[u8] = include_bytes!("../../../assets/annotations.db.gz");

pub fn db_path(data: &Path) -> PathBuf { data.join("annotations.db") }

pub fn ensure_db(data: &Path) -> Result<PathBuf, String> {
    let path = db_path(data);
    if !path.exists() {
        let mut dec = flate2::read::GzDecoder::new(DB_GZ);
        let mut buf = Vec::new();
        dec.read_to_end(&mut buf).map_err(|e| format!("标注库解压失败：{e}"))?;
        let tmp = data.join("annotations.db.tmp");
        std::fs::write(&tmp, &buf).map_err(|e| format!("标注库写入失败：{e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("标注库落盘失败：{e}"))?;
    }
    Ok(path)
}

fn open(data: &Path) -> Result<Connection, String> {
    let path = ensure_db(data)?;
    let conn = Connection::open_with_flags(
        &path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("标注库打开失败：{e}"))?;
    // 内存上限：页缓存 2MB、不 mmap，SQLite 本身不吃内存
    let _ = conn.execute_batch("PRAGMA cache_size=-2000; PRAGMA mmap_size=0; PRAGMA temp_store=FILE;");
    Ok(conn)
}

fn row_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    let moods: Value = serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or(json!([]));
    let genres: Value = serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or(json!([]));
    Ok(json!([
        r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?,
        r.get::<_, String>(3)?, r.get::<_, Option<i64>>(4)?, r.get::<_, Option<String>>(5)?,
        r.get::<_, Option<i64>>(6)?, moods, genres, r.get::<_, Option<String>>(9)?.unwrap_or_default()
    ]))
}

const ANN_COLS: &str = "a.id,a.name,a.artist,a.album,a.bpm,a.key,a.energy,a.moods,a.genres,\
    (SELECT cover FROM albums WHERE albums.name=a.album LIMIT 1)";

/// 按歌曲 id 批量查标注（当前页/播放队列用）
pub fn ann_by_ids(data: &Path, ids: &[u64]) -> Result<Value, String> {
    let conn = open(data)?;
    let mut out = serde_json::Map::new();
    for chunk in ids.chunks(500) {
        let ph = vec!["?"; chunk.len()].join(",");
        let sql = format!("SELECT {ANN_COLS} FROM annotations a WHERE a.id IN ({ph})");
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), row_json)
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            out.insert(r[0].to_string(), r);
        }
    }
    Ok(json!({"ok": true, "ann": out}))
}

/// 按收藏查标注：专辑 id -> 曲目 id 精确匹配，或专辑名+艺人规范化匹配。
/// 只返回匹配到的行，其余标注不进前端。
pub fn my_ann(data: &Path, album_ids: &[u64], keys: &[(String, String)]) -> Result<Value, String> {
    let conn = open(data)?;
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Value> = Vec::new();
    for chunk in album_ids.chunks(500) {
        let ph = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT {ANN_COLS} FROM annotations a WHERE a.id IN \
             (SELECT song_id FROM album_tracks WHERE album_id IN ({ph}))");
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), row_json)
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            if seen.insert(r[0].as_i64().unwrap_or(0)) { out.push(r); }
        }
    }
    for chunk in keys.chunks(250) {
        let vals = vec!["(?,?)"; chunk.len()].join(",");
        let sql = format!(
            "SELECT {ANN_COLS} FROM annotations a WHERE (a.album_norm,a.artist_norm) IN (VALUES {vals})");
        let params: Vec<&String> = chunk.iter().flat_map(|(a, b)| [a, b]).collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt.query_map(params_from_iter(params.iter()), row_json)
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            if seen.insert(r[0].as_i64().unwrap_or(0)) { out.push(r); }
        }
    }
    Ok(json!({"ok": true, "ann": out, "total": out.len()}))
}

/// 专辑封面描述/主色（按本人专辑 id 批量）
pub fn album_meta(data: &Path, ids: &[u64]) -> Result<Value, String> {
    let conn = open(data)?;
    let mut out = serde_json::Map::new();
    for chunk in ids.chunks(500) {
        let ph = vec!["?"; chunk.len()].join(",");
        let sql = format!("SELECT id,desc,color,color_name,cover FROM albums WHERE id IN ({ph})");
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, json!([
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            ])))
        }).map_err(|e| e.to_string())?;
        for (id, v) in rows.flatten() { out.insert(id.to_string(), v); }
    }
    Ok(json!({"ok": true, "meta": out}))
}

pub fn meta(data: &Path) -> Result<Value, String> {
    let conn = open(data)?;
    let mut stmt = conn.prepare("SELECT k,v FROM meta").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    for (k, v) in rows.flatten() {
        out.insert(k, serde_json::from_str(&v).unwrap_or(json!(v)));
    }
    Ok(Value::Object(out))
}

pub fn ann_id_set(data: &Path) -> std::collections::HashSet<u64> {
    let Ok(conn) = open(data) else { return Default::default() };
    let Ok(mut stmt) = conn.prepare("SELECT id FROM annotations") else { return Default::default() };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, i64>(0)) else { return Default::default() };
    rows.flatten().map(|i| i as u64).collect()
}
