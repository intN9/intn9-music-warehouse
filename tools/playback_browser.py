#!/usr/bin/env python3
"""Real Chromium playback regression using the app HTML and LOCAL silent WAVs.

Optional timing baseline: git show 0ba5f74:app-index.html > /tmp/pml-baseline.html
Then: python tools/playback_browser.py --baseline /tmp/pml-baseline.html --runs 3
Requires Playwright and a Chromium runtime: python -m playwright install --only-shell chromium.
All browsers launch HEADLESS and MUTED; the local server has no real user data or service access.
Reports browser media-event timing, not the user's Windows/WebView2 audio-device latency.
"""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
from pathlib import Path
import re
import statistics
import threading
from urllib.parse import parse_qs, urlsplit
import wave

ROOT = Path(__file__).resolve().parent.parent


def silence(seconds):
    out = io.BytesIO()
    with wave.open(out, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(48000)
        wf.writeframes(bytes(int(seconds * 48000) * 2))
    return out.getvalue()


@contextmanager
def local_server(candidate, baseline):
    timing_wav, edits_wav = silence(1.5), silence(4)
    pages = {"/candidate": candidate.read_bytes()}
    if baseline:
        pages["/baseline"] = baseline.read_bytes()
    qr = (ROOT / "private-music-library-rust/assets/qrcode.min.js").read_bytes()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def body(self, data, content_type, range_enabled=False):
            start, end, status = 0, len(data) - 1, 200
            raw_range = self.headers.get("Range", "")
            if range_enabled and raw_range:
                match = re.fullmatch(r"bytes=(\d+)-(\d*)", raw_range)
                if not match or int(match.group(1)) >= len(data):
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{len(data)}")
                    self.end_headers()
                    return
                start = int(match.group(1))
                end = min(end, int(match.group(2))) if match.group(2) else end
                status = 206
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(end - start + 1))
            self.send_header("Cache-Control", "no-store")
            if range_enabled:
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
            if url.path in pages:
                self.body(pages[url.path], "text/html; charset=utf-8")
            elif url.path == "/qrcode.min.js":
                self.body(qr, "text/javascript")
            elif url.path == "/api/stream":
                track_id = parse_qs(url.query).get("id", [""])[0]
                self.body(edits_wav if track_id.startswith("edit") else timing_wav,
                          "audio/wav", range_enabled=True)
            else:
                # Isolated guest mode: no user library, account, update, or real music calls.
                result = {"ok": True, "loggedIn": False, "uid": 0, "plugins": [],
                          "savedPlugins": [], "lyric": "", "remote": {}}
                self.body(json.dumps(result).encode("utf-8"), "application/json")

        def do_POST(self):
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
            self.body(b'{"ok":true}', "application/json")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


INIT = """
window.__playbackTestEvents=[];
try {
  localStorage.setItem('v2_asciiOn','false');
  localStorage.setItem('v2_flowOn','false');
} catch (_) {}
for (const kind of ['ended','playing','waiting','seeking']) {
  document.addEventListener(kind,e=>{
    const el=e.target;
    if (!(el instanceof HTMLMediaElement)) return;
    const q=new URL(el.currentSrc||el.src||location.href,location.href).searchParams;
    window.__playbackTestEvents.push({kind,time:performance.now(),source:q.get('id'),
      ui:typeof S!=='undefined'&&S.cur?String(S.cur.id):null,element:el.id,
      readyState:el.readyState,currentTime:el.currentTime});
  }, true);
}
"""


@contextmanager
def app_page(browser, base, path):
    context = browser.new_context(viewport={"width": 1280, "height": 840},
                                  reduced_motion="reduce")
    # No external access even if future HTML changes introduce external requests.
    context.route("**/*", lambda route: route.continue_() if route.request.url.startswith(base + "/")
                  or route.request.url.startswith("data:") else route.abort())
    context.add_init_script(INIT)
    page = context.new_page()
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    try:
        page.goto(base + path, wait_until="domcontentloaded")
        page.wait_for_function("typeof playList==='function' && document.getElementById('gateEnterBtn')", timeout=20000)
        page.evaluate("document.getElementById('gateEnterBtn').click()")
        page.wait_for_function("S.libState==='guest'", timeout=15000)
        yield page
        if errors:
            raise AssertionError(f"App JavaScript exceptions: {errors}")
    finally:
        context.close()


def start(page, ids):
    page.evaluate("""ids=>{
      audioEls.forEach(el=>el.muted=true); // Also launch with --mute-audio below.
      window.__playbackTestEvents=[];
      S.mode='seq';
      playList(ids.map(id=>({id,name:id,artist:'Synthetic silent fixture',plugin:'netease'})),0);
    }""", ids)
    page.wait_for_function("!audio.paused && audio.readyState>=3 && otherAudio().readyState>=3", timeout=15000)


def measure(browser, base, path, run):
    with app_page(browser, base, path) as page:
        ids = ["T1", "T2", "T3", "T4"]
        start(page, ids)
        page.wait_for_function("S.qi===3 && audio.ended", timeout=25000)
        events = page.evaluate("window.__playbackTestEvents")
    playing = [ev for ev in events if ev["kind"] == "playing"]
    ended = [ev for ev in events if ev["kind"] == "ended"]
    assert len(ended) == 4, ended
    assert [ev["source"] for ev in playing] == ids, playing
    assert [ev["ui"] for ev in playing] == ids, playing
    gaps = []
    for i in range(3):
        old, new = ended[i], playing[i + 1]
        assert old["source"] == ids[i]
        assert new["time"] >= old["time"]
        gap = new["time"] - old["time"]
        gaps.append(round(gap, 2))
    print(json.dumps({"path": path, "trial": run, "gap_ms": gaps,
                      "seeking_events": sum(ev["kind"] == "seeking" for ev in events),
                      "waiting_events": sum(ev["kind"] == "waiting" for ev in events)}, ensure_ascii=False), flush=True)
    return gaps


def queue_edit(browser, base, undo):
    with app_page(browser, base, "/candidate") as page:
        start(page, ["editA", "editB", "editC"])
        # Exercise actual queue drawer DOM event handlers, not a copied removal function.
        page.evaluate("document.getElementById('pbQueue').click()")
        page.wait_for_selector("#queueList .qrm", state="attached")
        page.evaluate("document.querySelectorAll('#queueList .qrm')[1].click()")
        page.wait_for_function("S.queue.length===2 && otherAudio().src.includes('id=editC')")
        if undo:
            page.evaluate("document.getElementById('toastAct').click()")
            page.wait_for_function("S.queue.length===3 && otherAudio().src.includes('id=editB')")
        target = "editB" if undo else "editC"
        page.wait_for_function("(id)=>S.cur?.id===id && !audio.paused && audio.currentTime>0", arg=target, timeout=10000)
        actual = page.evaluate("new URL(audio.currentSrc).searchParams.get('id')")
        assert actual == target, (target, actual)
        print(json.dumps({"queue_test": "delete_then_undo" if undo else "delete_next",
                          "expected": target, "actual": actual, "result":"pass"}), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT / "app-index.html")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--executable", help="Optional explicit Chromium executable")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    from playwright.sync_api import sync_playwright
    with local_server(args.candidate, args.baseline) as base, sync_playwright() as p:
        browser = p.chromium.launch(headless=True, executable_path=args.executable,
                                    args=["--mute-audio", "--autoplay-policy=no-user-gesture-required"])
        try:
            samples = {"candidate": []}
            if args.baseline:
                samples["baseline"] = []
            for run in range(1, args.runs + 1):
                # Alternate baseline/candidate to reduce order/thermal effects.
                if args.baseline:
                    samples["baseline"].extend(measure(browser, base, "/baseline", run))
                samples["candidate"].extend(measure(browser, base, "/candidate", run))
            for label, data in samples.items():
                print(json.dumps({"summary": label, "browser": browser.version, "samples": len(data),
                                  "median_ms": round(statistics.median(data), 2),
                                  "min_ms": min(data), "max_ms": max(data)}), flush=True)
            queue_edit(browser, base, undo=False)
            queue_edit(browser, base, undo=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
