#!/usr/bin/env python3
"""Real Chromium regression for plugin-page loads completing after navigation.

Run: python tools/plugin_navigation_browser.py [--executable /path/to/chromium].
Optional --candidate older.html for baseline. The local fixture intercepts
ping and controls completion order; no actual account/service access.
"""
import argparse
import json
from pathlib import Path
from playback_browser import ROOT, app_page, local_server


def nav(page, view):
    page.locator(f'[data-view="{view}"]').click()
    page.wait_for_function("v=>S.view===v",arg=view)


def delay_ping(page):
    # Leave the initial guest plugin view before intercepting future pings.
    nav(page,"playlists")
    page.wait_for_timeout(250)
    pending=[]
    page.route("**/api/ping",lambda route:pending.append(route))
    return pending


def wait_for_pings(page,pending,count):
    for _ in range(100):
        if len(pending)>=count:return
        page.wait_for_timeout(20)
    raise AssertionError(f"expected {count} held ping, got {len(pending)}")


def leave_plugin_view(page):
    pending=delay_ping(page);errors=[]
    page.on("pageerror",lambda exc:errors.append(str(exc)))
    nav(page,"plugins");wait_for_pings(page,pending,1)
    page.evaluate("window.__oldPluginBody=$('#plgBody')")
    nav(page,"playlists")
    before=page.locator("#main").inner_text()
    pending[0].fulfill(json={"ok":True,"savedPlugins":["old-fixture"]})
    page.wait_for_timeout(200)
    assert not errors,errors
    assert page.locator("#main").inner_text()==before
    assert page.locator("#aiPreset").count()==0
    assert page.evaluate("!__oldPluginBody.querySelector('#aiPreset')"), "stale detached plugin page was rendered"


def replace_plugin_view(page):
    pending=delay_ping(page)
    nav(page,"plugins");wait_for_pings(page,pending,1)
    page.evaluate("window.__oldPluginBody=$('#plgBody')")
    nav(page,"playlists")
    nav(page,"plugins");wait_for_pings(page,pending,2)
    page.evaluate("window.__newPluginBody=$('#plgBody')")
    pending[1].fulfill(json={"ok":True,"savedPlugins":["new-fixture"]})
    page.locator("#aiPresetBtn").wait_for()
    assert page.evaluate("savedPlats.includes('new-fixture')")
    pending[0].fulfill(json={"ok":True,"savedPlugins":["old-fixture"]})
    page.wait_for_timeout(200)
    assert page.evaluate("$('#plgBody')===__newPluginBody")
    assert page.evaluate("savedPlats.includes('new-fixture')&&!savedPlats.includes('old-fixture')"), "old ping overwrote newer platform list"
    assert page.evaluate("!__oldPluginBody.querySelector('#aiPreset')")
    # The live page's bindings must still work after the stale response.
    page.locator("#aiPresetBtn").click()
    page.locator('.glass-select-opt[data-value="https://api.openai.com/v1|gpt-4o-mini"]').click()
    assert page.locator("#aiBase").input_value()=="https://api.openai.com/v1"
    assert page.locator("#aiModel").input_value()=="gpt-4o-mini"


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate",type=Path,default=ROOT/"app-index.html")
    parser.add_argument("--executable")
    args=parser.parse_args()
    from playwright.sync_api import sync_playwright
    failures=[]
    with local_server(args.candidate,None) as base,sync_playwright() as p:
        browser=p.chromium.launch(headless=True,executable_path=args.executable,
            args=["--mute-audio","--autoplay-policy=no-user-gesture-required"])
        try:
            for test in (leave_plugin_view,replace_plugin_view):
                try:
                    with app_page(browser,base,"/candidate") as page:
                        page.set_default_timeout(3000);test(page)
                    print(json.dumps({"case":test.__name__,"result":"pass"}),flush=True)
                except Exception as exc:
                    failures.append(f"{test.__name__}: {exc}")
                    print(json.dumps({"case":test.__name__,"result":"fail","error":str(exc)}),flush=True)
        finally:browser.close()
    assert not failures,"\n".join(failures)


if __name__=="__main__":
    main()
