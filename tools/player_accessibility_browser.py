#!/usr/bin/env python3
"""Muted Chromium: responsive bottom bar and actual lyric-follow motion.

Run: python tools/player_accessibility_browser.py [--executable /path/to/chromium]
Optional --candidate older.html for baseline; --screenshots captures synthetic evidence.
Long timestamps are injected as media metadata getters, not hours of copied audio.
Lyrics and audio are generated silent local fixtures; no real service access.
"""
import argparse
import json
from pathlib import Path

from playback_browser import ROOT, app_page, local_server, start
from player_layout_browser import BAR, SKINS, screenshot

WIDTHS = (1024, 1050, 1051, 1120, 1121, 1180, 1279, 1280, 1300)
EVIDENCE_WIDTHS = (1024, 1120, 1121, 1180, 1300)


def responsive(browser, base, directory):
    errors = []
    for skin in SKINS:
        with app_page(browser, base, "/candidate") as page:
            page.evaluate("""skin=>{
                audioEls.forEach(e=>e.muted=true);S.mode='seq';setSkin(skin);
                playList([{id:'editA',name:'Synthetic title with deliberately long words repeated repeated repeated',
                    artist:'Synthetic artist with deliberately long words repeated repeated repeated'}],0);
                pauseCurrent();
            }""", skin)
            page.wait_for_function("audio.readyState>=3")
            # Keep the real media element and UI event handler, only substitute
            # reported metadata so no two-hour media artifact is required.
            page.evaluate("""()=>{
              window.__timeFixture=0;window.__durationFixture=4;
              Object.defineProperty(audio,'currentTime',{configurable:true,get:()=>__timeFixture});
              Object.defineProperty(audio,'duration',{configurable:true,get:()=>__durationFixture});
            }""")
            for long_time in (False, True):
                page.evaluate("""long=>{
                    window.__timeFixture=long?7304:0;window.__durationFixture=long?7304:4;
                    audio.dispatchEvent(new Event('timeupdate'));
                }""", long_time)
                last = None
                for width in WIDTHS:
                    page.set_viewport_size({"width":width,"height":800})
                    page.wait_for_timeout(80)
                    result=page.evaluate(BAR)
                    time = page.locator("#pbTime").inner_text() if skin=="ytm" else ""
                    if skin=="ytm":
                        expected="121:44 / 121:44" if long_time else "0:00 / 0:04"
                        if time!=expected:
                            result["errors"].append(f"wrong visible time: {time}")
                    # Across both old and new breakpoints a 1px resize cannot
                    # suddenly consume the readable title/artist region.
                    if last and width-last[0]==1:
                        if result["title_width"]<last[1]-4 or result["artist_width"]<last[2]-4:
                            result["errors"].append("one-pixel resize starved metadata")
                    last=(width,result["title_width"],result["artist_width"])
                    print(json.dumps({"case":"responsive","skin":skin,"width":width,
                          "long_time":long_time,"time":time,**result}),flush=True)
                    errors.extend(f"{skin}/{width}/long={long_time}: {e}" for e in result["errors"])
                    if directory and width in EVIDENCE_WIDTHS and (long_time or skin=="ytm"):
                        screenshot(page,directory,f"{skin}-{width}-{'long' if long_time else 'short'}")
    return errors


def lyrics(browser, base, directory):
    errors = []
    for preference in ("reduce", "no-preference"):
        with app_page(browser, base, "/candidate") as page:
            page.emulate_media(reduced_motion=preference)
            lines="\n".join(f"[00:{i*.16:05.2f}]Synthetic fixture line {i:02d}" for i in range(24))
            page.route("**/api/lyric?**",lambda route:route.fulfill(json={"ok":True,"lyric":lines}))
            start(page,["editLyrics","editNext"])
            page.evaluate("pauseCurrent();setSkin('apple')")
            page.locator("#pbInfo").click()
            page.locator('[data-npmode="lyrics"]').click()
            page.wait_for_function("lyricState==='ready' && $('#lyrics').children.length===24")
            # Wrap the actual native scrollTo, don't replace or emulate scrolling.
            page.evaluate("""()=>{
              const box=$('#lyrics'),native=box.scrollTo.bind(box);window.__scrolls=[];
              box.scrollTo=options=>{
                const before=box.scrollTop;native(options);
                __scrolls.push({behavior:options.behavior,target:options.top,
                  before,after:box.scrollTop,index:lyricIdx});
              };
            }""")
            page.locator("#mPlay").click()
            page.wait_for_function("__scrolls.some(x=>x.index>=3&&Math.abs(x.target-x.before)>10)",timeout=3000)
            records=page.evaluate("__scrolls.filter(x=>Math.abs(x.target-x.before)>10)")
            expected="auto" if preference=="reduce" else "smooth"
            for record in records:
                if record["behavior"]!=expected:
                    errors.append(f"{preference}: {record['behavior']} instead of {expected}")
                if preference=="reduce" and abs(record["after"]-record["target"])>2:
                    errors.append("reduced motion did not reach lyric anchor immediately")
                if preference=="no-preference" and abs(record["after"]-record["before"])>2:
                    errors.append("normal motion lost smooth transition")
            page.locator("#mPlay").click()
            page.wait_for_timeout(400)
            anchor=page.evaluate("""()=>{
              const box=$('#lyrics'),line=box.querySelector('.on'),b=box.getBoundingClientRect(),r=line.getBoundingClientRect();
              return (r.y+r.height/2-b.y)/b.height;
            }""")
            if abs(anchor-.45)>.02: errors.append(f"{preference}: lyric anchor drift to {anchor}")
            screenshot(page,directory,f"lyrics-{preference}")
            print(json.dumps({"case":"lyrics","preference":preference,"records":records,
                              "anchor_fraction":anchor}),flush=True)
    return errors


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate",type=Path,default=ROOT/"app-index.html")
    parser.add_argument("--executable")
    parser.add_argument("--screenshots",type=Path)
    args=parser.parse_args()
    if args.screenshots: args.screenshots.mkdir(parents=True,exist_ok=True)
    from playwright.sync_api import sync_playwright
    with local_server(args.candidate,None) as base,sync_playwright() as p:
        browser=p.chromium.launch(headless=True,executable_path=args.executable,
            args=["--mute-audio","--autoplay-policy=no-user-gesture-required"])
        try:
            errors=responsive(browser,base,args.screenshots)+lyrics(browser,base,args.screenshots)
        finally: browser.close()
    assert not errors,"\n".join(errors)


if __name__=="__main__":
    main()
