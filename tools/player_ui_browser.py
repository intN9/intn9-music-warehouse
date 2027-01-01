#!/usr/bin/env python3
"""Muted real-Chromium UI regression, using only local synthetic silent tracks.

Run: python tools/player_ui_browser.py [--executable /path/to/chromium]
Optional: --candidate /path/to/app-index.html to prove regressions on older HTML.
Requires Python Playwright + Chromium; no real accounts or music services.
"""
import argparse
import json
from pathlib import Path

from playback_browser import ROOT, app_page, local_server, start


def state(page):
    return page.evaluate("""() => ({
      np: $('#np').style.display,
      open: document.body.classList.contains('np-open'),
      bar: getComputedStyle($('#playerBar')).display
    })""")


def close_reopen(browser, base):
    with app_page(browser, base, "/candidate") as page:
        page.set_viewport_size({"width": 1180, "height": 760})
        page.emulate_media(reduced_motion="no-preference")
        start(page, ["editA", "editB"])
        page.evaluate("audio.pause()")
        page.locator("#pbInfo").click()
        page.wait_for_timeout(350)
        assert state(page) == {"np": "block", "open": True, "bar": "none"}
        page.keyboard.press("Escape")
        page.wait_for_timeout(160)
        page.keyboard.press("Escape")
        page.wait_for_function("$('#np').style.display==='none'", polling=10, timeout=1000)
        assert state(page) == {"np": "none", "open": False, "bar": "grid"}
        # A real pointer click before an incorrectly queued second close expires.
        box = page.locator("#pbInfo").bounding_box()
        page.mouse.click(box["x"] + 30, box["y"] + 30)
        assert state(page) == {"np": "block", "open": True, "bar": "none"}
        page.wait_for_timeout(350)
        assert state(page) == {"np": "block", "open": True, "bar": "none"}, state(page)
        # Normal single close must still complete.
        page.keyboard.press("Escape")
        page.wait_for_function("$('#np').style.display==='none'")
        assert state(page) == {"np": "none", "open": False, "bar": "grid"}
        print(json.dumps({"ui_test": "double_escape_reopen", "result": "pass"}), flush=True)


def queue_state(page, selector):
    result = page.evaluate("""sel => ({
      qi: S.qi, plugin: S.cur.plugin || 'netease', paused: audio.paused,
      source: new URL(audio.currentSrc).searchParams.get('plugin'),
      playing: [...document.querySelectorAll(sel + ' .row.playing')]
          .map(e => Number(e.dataset.row.split(':')[1]))
    })""", selector)
    return result


def queue_cross_provider(browser, base, fullscreen):
    with app_page(browser, base, "/candidate") as page:
        page.evaluate("""() => {
          audioEls.forEach(el => el.muted=true);
          S.mode='seq';
          playList([
            {id:'edit123',name:'Synthetic same title',artist:'Fixture A'},
            {id:'edit123',name:'Synthetic same title',artist:'Fixture B',plugin:'bilibili'},
            {id:'edit123',name:'Synthetic same title',artist:'Fixture B',plugin:'bilibili'}
          ],0);
        }""")
        page.wait_for_function("!audio.paused && audio.readyState>=3")
        if fullscreen:
            page.locator("#pbInfo").click()
            page.locator('[data-npmode="queue"]').click()
            selector, prefix = "#npQueueList", "npq"
        else:
            page.locator("#pbQueue").click()
            selector, prefix = "#queueList", "que"

        def select(index):
            row = page.locator(f'{selector} [data-row="{prefix}:{index}"]')
            row.hover()
            row.locator('[data-act="play"]').click()

        def expect(index, plugin, paused=False):
            page.wait_for_function("""([qi, plugin, paused]) =>
              S.qi===qi && (S.cur.plugin||'netease')===plugin &&
              new URL(audio.currentSrc).searchParams.get('plugin')===plugin &&
              audio.paused===paused && (paused||audio.readyState>=3)
            """, arg=[index, plugin, paused], timeout=3000)
            actual = queue_state(page, selector)
            assert actual == {"qi": index, "plugin": plugin, "paused": paused,
                              "source": plugin, "playing": [index]}, actual

        expect(0, "netease")
        select(1)
        expect(1, "bilibili")
        select(2)
        expect(2, "bilibili")
        select(2)
        expect(2, "bilibili", paused=True)
        select(0)
        expect(0, "netease")
        print(json.dumps({"ui_test": f"{prefix}_cross_provider_and_duplicate",
                          "result": "pass"}), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT / "app-index.html")
    parser.add_argument("--executable")
    args = parser.parse_args()
    from playwright.sync_api import sync_playwright
    with local_server(args.candidate, None) as base, sync_playwright() as p:
        browser = p.chromium.launch(headless=True, executable_path=args.executable,
                                    args=["--mute-audio", "--autoplay-policy=no-user-gesture-required"])
        try:
            close_reopen(browser, base)
            queue_cross_provider(browser, base, fullscreen=True)
            queue_cross_provider(browser, base, fullscreen=False)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
