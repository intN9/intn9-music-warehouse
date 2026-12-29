#!/usr/bin/env python3
"""QQ 音乐数据源插件骨架（示例，未实现真实接口）。

照 PLUGIN.md 的协议：stdin 读一行 JSON-RPC 请求，stdout 回一行响应。
把每个 method 的 TODO 换成真实平台接口即可；Windows 分发时把 command
换成打包好的 exe（如 PyInstaller），plugin.json 其余字段不变。
"""
import json
import sys


def handle(method, params):
    if method == "qr_key":
        # TODO: 调平台接口申请扫码 key
        raise NotImplementedError("示例骨架：qr_key 未实现")
    if method == "qr_check":
        # TODO: 轮询扫码状态；803 时必须同时返回 credential 与已确认的 account
        raise NotImplementedError("示例骨架：qr_check 未实现")
    if method == "account":
        # TODO: 用 credential 核对账号，失效返回 None
        return None
    if method == "library":
        # TODO: 返回 {"albums": [[名,艺人,曲目数,封面URL,"",id],...],
        #              "playlists": [{"id":..,"name":..,"count":..,"cover":..}]}
        raise NotImplementedError("示例骨架：library 未实现")
    if method == "album_tracks":
        raise NotImplementedError("示例骨架：album_tracks 未实现")
    if method == "playlist_tracks":
        raise NotImplementedError("示例骨架：playlist_tracks 未实现")
    if method == "song_url":
        # 无音源时返回 {"url": "", "type": "", "br": 0, "size": 0}，不要给试听冒充
        raise NotImplementedError("示例骨架：song_url 未实现")
    if method == "search_online":
        # TODO: 返回 {"songs":[{id,name,artists,album,albumId,pic}],"albums":[...]}
        raise NotImplementedError("示例骨架：search_online 未实现")
    if method == "search_song":
        # TODO: 按歌名+艺人精确匹配，返回 {"id": "..."}，没有返回 None
        return None
    if method == "lyric":
        # TODO: 返回 {"lrc": "..."}，没有歌词返回 {"lrc": ""}
        return {"lrc": ""}
    if method == "favorite":
        # TODO: kind=song-like|song-playlist|album；只动自己创建的歌单
        raise NotImplementedError("示例骨架：favorite 未实现")
    if method == "oauth_url":
        raise NotImplementedError("示例骨架：oauth_url 未实现")
    if method == "oauth_exchange":
        # TODO: 返回 {"credential": "...", "account": {"uid","nickname","avatar"}}
        raise NotImplementedError("示例骨架：oauth_exchange 未实现")
    if method == "album_ids":
        # 可选：不实现本体从 library 推导；这里明确报错触发推导
        raise NotImplementedError("示例骨架：album_ids 未实现，本体从 library 推导")
    raise NotImplementedError(f"未知 method: {method}")


def main():
    line = sys.stdin.readline()
    if not line.strip():
        return
    req = json.loads(line)
    try:
        result = handle(req.get("method", ""), req.get("params") or {})
        print(json.dumps({"id": req.get("id", 1), "result": result}, ensure_ascii=False))
    except Exception as e:  # error 文案直接给用户看，要说清怎么办
        print(json.dumps({"id": req.get("id", 1), "error": str(e)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
