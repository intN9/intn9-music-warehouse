#!/usr/bin/env python3
"""Muted headless full-app regressions for pause/retry/repeat/lyrics.
Run: python tools/playback_async_browser.py --executable /path/to/chromium
Uses only synthetic silent WAVs and delayed loopback HTTP fixture responses.
No real account, music, desktop window, or external service requests.
"""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import threading
import time
from urllib.parse import parse_qs, urlsplit
from playback_browser import ROOT, app_page, silence


@contextmanager
def fixture(candidate):
    html = candidate.read_bytes()
    qr = (ROOT / "private-music-library-rust/assets/qrcode.min.js").read_bytes()
    wav, short = silence(12), silence(1.25)
    requests = []
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def body(self, data, typ, ranged=False, status=200):
            start, end = 0, len(data) - 1
            m = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
            if ranged and m:
                start = int(m.group(1))
                end = min(end, int(m.group(2))) if m.group(2) else end
                if start > end:
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{len(data)}")
                    self.end_headers()
                    return
                status = 206
            self.send_response(status)
            self.send_header("Content-Type", typ)
            self.send_header("Content-Length", str(end - start + 1))
            self.send_header("Cache-Control", "no-store")
            if ranged:
                self.send_header("Accept-Ranges", "bytes")
            if status == 206:
                self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
            self.end_headers()
            try:
                self.wfile.write(data[start:end + 1])
            except (BrokenPipeError, ConnectionResetError):
                pass

        def do_GET(self):
            url = urlsplit(self.path)
            q = parse_qs(url.query)
            track_id = q.get("id", [""])[0]
            if url.path == "/candidate":
                self.body(html, "text/html; charset=utf-8")
            elif url.path == "/qrcode.min.js":
                self.body(qr, "text/javascript")
            elif url.path == "/api/stream":
                br = q.get("br", [""])[0]
                rng = self.headers.get("Range", "")
                with lock:
                    requests.append({"id": track_id, "br": br, "range": rng})
                if track_id == "slow" and br == "320000" and rng != "bytes=0-0":
                    time.sleep(2.5)
                if track_id == "reloadSlow" and br == "320000" and rng != "bytes=0-0":
                    time.sleep(4)
                if track_id == "repeatNext" and br == "320000" and rng != "bytes=0-0":
                    time.sleep(.7)
                if track_id.startswith("bad") or (track_id == "lyricRetry" and br == "320000"):
                    self.body(b'{"error":"Synthetic failure"}', "application/json", status=404)
                else:
                    self.body(short if track_id == "repeatA" else wav, "audio/wav", ranged=True)
            elif url.path == "/api/lyric" and track_id == "lyricRetry":
                time.sleep(1.5)
                self.body(b'{"ok":true,"lyric":"[00:00.00]Synthetic fixture line"}', "application/json")
            else:
                self.body(json.dumps({"ok": True, "loggedIn": False, "uid": 0,
                                      "plugins": [], "savedPlugins": [], "lyric": "",
                                      "remote": {}}).encode(), "application/json")

        def do_POST(self):
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
            self.body(b'{"ok":true}', "application/json")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_port}", requests
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


STATE = """()=>{
 const q=new URL(audio.currentSrc||audio.src||location.href).searchParams;
 return {id:S.cur?.id, mediaId:q.get('id'),mediaBr:q.get('br'),
    bitrate:curBr,paused:audio.paused,wanted:wantsPlayback,time:audio.currentTime,ready:audio.readyState};
}"""


def track(id):
    return {"id": id, "name": id, "artist": "Synthetic silent fixture", "plugin": "netease"}


def start(page, ids):
    page.evaluate("""tracks=>{
      audioEls.forEach(el=>el.muted=true);
      S.mode='seq';playList(tracks,0);
    }""", [track(id) for id in ids])


def pause_pending(browser, base, requests):
    with app_page(browser, base, "/candidate") as page:
        offset = len(requests)
        start(page, ["slow"])
        page.wait_for_function("!audio.paused && audio.readyState<3")
        before = page.evaluate(STATE)
        # Actual user pointer clicks on the bottom player control.
        page.locator("#pbPlay").click(timeout=5000)
        page.wait_for_function("audio.paused")
        page.wait_for_timeout(3000)
        after = page.evaluate(STATE)
        records = requests[offset:]
        assert after["paused"] and after["time"] < .05 and after["bitrate"] == 320000, after
        assert not any(r["br"] == "128000" or r["range"] == "bytes=0-0" for r in records), records
        page.locator("#pbPlay").click(timeout=5000)
        page.wait_for_function("!audio.paused && audio.currentTime>0", timeout=10000)
        resumed = page.evaluate(STATE)
        assert resumed["id"] == resumed["mediaId"] == "slow" and resumed["bitrate"] == 320000
        return {"before": before, "paused_after_3s": after, "explicit_resume": resumed,
                "requests": records}


def pause_during_resume_reload(browser, base, requests):
    with app_page(browser, base, "/candidate") as page:
        offset = len(requests)
        start(page, ["reloadSlow"])
        page.wait_for_function("!audio.paused && audio.readyState<3")
        control = page.locator("#pbPlay")
        # Pause then resume while the first response is still blocked.
        control.click(timeout=5000)
        page.wait_for_function("audio.paused && !wantsPlayback")
        control.click(timeout=5000)
        page.wait_for_function("!audio.paused && wantsPlayback && audio.readyState<3")
        # Real 1.8s resume watchdog calls load(). It sets media.paused=true
        # even though the requested state remains playing.
        page.wait_for_function("audio.paused && wantsPlayback && audio.readyState<3", timeout=4000)
        waiting = page.evaluate(STATE)
        def icon_shown(name):
            return page.evaluate("""name=>{
              const mock=document.createElement('div');mock.innerHTML=icon(name);
              const expected=mock.firstElementChild?.innerHTML;
              return !!expected&&[...document.getElementById('pbPlay').querySelectorAll('svg')]
                .some(svg=>svg.innerHTML===expected)
            }""", name)
        assert icon_shown("pause"), "The buffering reload's active intent must offer Pause"
        control.click(timeout=5000)
        paused = page.evaluate(STATE)
        # Wait for the delayed reload and metadata, including the original 1.8s timer.
        page.wait_for_timeout(6500)
        after = page.evaluate(STATE)
        records = requests[offset:]
        print(json.dumps({"case": "pause_during_resume_reload_observed", "waiting": waiting,
                          "immediate": paused, "after_delay": after}, ensure_ascii=False), flush=True)
        assert not paused["wanted"] and paused["paused"], paused
        assert not after["wanted"] and after["paused"] and after["time"] < .05, after
        assert icon_shown("play"), "Paused intent must offer Play"
        assert not any(r["br"] == "128000" or r["range"] == "bytes=0-0" for r in records), records
        control.click(timeout=5000)
        page.wait_for_function("wantsPlayback && !audio.paused && audio.currentTime>0", timeout=10000)
        resumed = page.evaluate(STATE)
        assert resumed["id"] == resumed["mediaId"] == "reloadSlow" and resumed["bitrate"] == 320000
        assert icon_shown("pause"), "Resumed intent must offer Pause"
        return {"waiting": waiting, "paused_after_delay": after, "explicit_resume": resumed,
                "requests": records}


def same_track_lyric(browser, base, requests):
    with app_page(browser, base, "/candidate") as page:
        offset = len(requests)
        start(page, ["lyricRetry"])
        page.evaluate("openNp()")
        page.wait_for_function("curBr===128000 && !audio.paused && audio.currentTime>0", timeout=10000)
        page.wait_for_function("lyricCache.has('netease:lyricRetry')", timeout=10000)
        page.wait_for_function("lyricState==='ready'", timeout=3000)
        current = page.evaluate(STATE)
        visible = page.locator("#lyrics").inner_text()
        assert current["id"] == current["mediaId"] == "lyricRetry"
        assert "Synthetic fixture line" in visible and "歌词加载中" not in visible, visible
        return {"media": current, "visible_lyric": visible, "requests": requests[offset:]}


def repeat_switch(browser, base, requests):
    with app_page(browser, base, "/candidate") as page:
        offset = len(requests)
        # Drive the real Next button handler immediately after the natural media
        # ended event to reproduce the narrow single-repeat play-promise race.
        page.evaluate("""tracks=>{
          audioEls.forEach(el=>el.muted=true);S.mode='one';playList(tracks,0);
          audio.addEventListener('ended',()=>{if(S.cur.id==='repeatA')
            document.getElementById('pbNext').click()},{once:true});
        }""", [track("repeatA"), track("repeatNext")])
        page.wait_for_function("S.cur?.id==='repeatNext' && !audio.paused && audio.currentTime>0", timeout=10000)
        page.wait_for_timeout(1000)
        current, records = page.evaluate(STATE), requests[offset:]
        assert current["id"] == current["mediaId"] == "repeatNext" and current["bitrate"] == 320000, current
        assert not any(r["id"] == "repeatNext" and (r["br"] == "128000" or r["range"] == "bytes=0-0")
                       for r in records), records
        return {"media": current, "requests": records}


def genuine_failure(browser, base, requests):
    with app_page(browser, base, "/candidate") as page:
        offset = len(requests)
        start(page, ["bad1", "good2"])
        page.wait_for_function("S.cur?.id==='good2' && !audio.paused && audio.currentTime>0", timeout=10000)
        current, records = page.evaluate(STATE), requests[offset:]
        assert current["id"] == current["mediaId"] == "good2" and current["bitrate"] == 320000
        assert any(r["id"] == "bad1" and r["br"] == "128000" for r in records)
        return {"media": current, "requests": records}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT / "app-index.html")
    parser.add_argument("--executable", help="Optional explicit Chromium executable")
    parser.add_argument("--case", choices=["pause_pending", "pause_during_resume_reload", "same_track_lyric", "repeat_switch", "genuine_failure"])
    args = parser.parse_args()
    from playwright.sync_api import sync_playwright
    cases = [pause_pending, pause_during_resume_reload, same_track_lyric, repeat_switch, genuine_failure]
    if args.case:
        cases = [case for case in cases if case.__name__ == args.case]
    with fixture(args.candidate) as (base, requests), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, executable_path=args.executable,
            args=["--mute-audio", "--autoplay-policy=no-user-gesture-required"])
        try:
            for case in cases:
                result = case(browser, base, requests)
                print(json.dumps({"case": case.__name__, "browser": browser.version,
                                  "result": "pass", **result}, ensure_ascii=False), flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
