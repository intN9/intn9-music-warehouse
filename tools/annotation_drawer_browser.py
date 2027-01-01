#!/usr/bin/env python3
"""Muted, headless browser regression for the Apple fullscreen annotation toggle.

Run: python tools/annotation_drawer_browser.py --executable /path/to/chromium
Uses the playback browser fixture (local synthetic data only; no real account/audio/network).
"""
import argparse
import json
from pathlib import Path
from playback_browser import ROOT, app_page, local_server


def test_annotation_toggle(browser, base):
    with app_page(browser, base, "/candidate") as page:
        page.evaluate("""()=>{
          // Seed a synthetic in-memory track and cached annotation; do not play audio.
          audioEls.forEach(el=>el.muted=true);
          const t={id:99001,name:'Synthetic annotation test',artist:'Fixture',plugin:'netease'};
          S.queue=[t];S.qi=0;S.cur=t;
          S.ann.set(99001,{i:99001,b:120,m:[],g:[]});
          setSkin('apple');openNp();
          window.__drawerPointer=[];
          document.addEventListener('pointerdown',e=>{
            if(e.target.closest('#npAirBtn'))window.__drawerPointer.push({before:document.getElementById('annDrawer').style.display,seq:annSeq})
          },true);
        }""")
        air = page.locator("#npAirBtn")
        drawer = page.locator("#annDrawer")
        air.click(timeout=10000)  # real pointerdown/up/click, not JS click()
        drawer.wait_for(state="visible")
        opened = page.evaluate("({display:$('#annDrawer').style.display,seq:annSeq})")
        air.click(timeout=10000)
        second = page.evaluate("({display:$('#annDrawer').style.display,seq:annSeq,events:window.__drawerPointer})")
        print(json.dumps({"first_click":opened, "second_click":second}, ensure_ascii=False), flush=True)
        assert second["display"]=="none", "Second Apple corner click must close the annotation drawer, not reopen it"
        assert second["seq"]==opened["seq"]+1, "Closing must invalidate the annotation request exactly once"
        assert len(second["events"])==2, "Both clicks must include a real pointerdown event"
        # The existing Apple title action still toggles the same drawer, and escape
        # still dismisses it, rather than changing unrelated controls.
        page.locator("#npAnnBtn").click(timeout=10000)
        drawer.wait_for(state="visible")
        page.keyboard.press("Escape")
        drawer.wait_for(state="hidden")
        print(json.dumps({"apple_title_toggle":"pass","Escape":"pass","result":"pass"}),flush=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT/"app-index.html")
    parser.add_argument("--executable", help="Optional explicit Chromium executable")
    args=parser.parse_args()
    from playwright.sync_api import sync_playwright
    with local_server(args.candidate, None) as base, sync_playwright() as p:
        browser=p.chromium.launch(headless=True, executable_path=args.executable,
            args=["--mute-audio","--autoplay-policy=no-user-gesture-required"])
        try:
            test_annotation_toggle(browser,base)
        finally:
            browser.close()


if __name__=="__main__":
    main()
