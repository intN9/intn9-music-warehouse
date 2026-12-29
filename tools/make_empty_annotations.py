#!/usr/bin/env python3
"""生成空标注库占位文件 assets/annotations.db.gz（只有表结构、零行数据）。

公开源码不包含任何人的标注数据。软件首次运行时把这个空库解到数据目录；
之后靠自动分析（BPM/调性/能量）与可选的 AI 导入逐步补齐标注，
见 ANNOTATIONS.md。已有 annotations.db 时软件不会覆盖它。
"""
import gzip, os, sqlite3, tempfile

SCHEMA = """
CREATE TABLE annotations(
  id INTEGER PRIMARY KEY, name TEXT, artist TEXT, album TEXT,
  bpm INTEGER, key TEXT, energy INTEGER, moods TEXT, genres TEXT,
  album_norm TEXT, artist_norm TEXT);
CREATE INDEX idx_ann_album_artist ON annotations(album_norm, artist_norm);
CREATE TABLE album_tracks(album_id INTEGER, song_id INTEGER);
CREATE INDEX idx_album_tracks_album ON album_tracks(album_id);
CREATE TABLE albums(
  id INTEGER PRIMARY KEY, name TEXT, desc TEXT, color TEXT,
  color_name TEXT, cover TEXT);
CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT);
INSERT INTO meta(k,v) VALUES('annotated','0'),('empty','true');
"""

def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out = os.path.join(root, "private-music-library-rust", "assets", "annotations.db.gz")
    with tempfile.TemporaryDirectory() as td:
        db = os.path.join(td, "annotations.db")
        conn = sqlite3.connect(db)
        conn.executescript(SCHEMA)
        conn.commit(); conn.close()
        data = open(db, "rb").read()
    with open(out, "wb") as f:
        f.write(gzip.compress(data, compresslevel=9, mtime=0))
    print(f"wrote {out} ({os.path.getsize(out)} bytes, 0 annotation rows)")

if __name__ == "__main__":
    main()
