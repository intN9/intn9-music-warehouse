#!/usr/bin/env python3
"""Muted Chromium regression for modal close hit targets and account expiry."""
import argparse
import json
from pathlib import Path

from playback_browser import ROOT, app_page, local_server
from collect_modal_browser import playlist, open_collect, capture, wait_requests, escape, visible_beta


def close_hit_targets(page):
    playlist(page);failures=[]
    for width in (1180,1280,1440):
        page.set_viewport_size({"width":width,"height":800})
        open_collect(page,0)
        box=page.locator("#collectX").bounding_box()
        x,y=box["x"]+box["width"]/2,box["y"]+box["height"]/2
        hit=page.evaluate("([x,y])=>{const e=document.elementFromPoint(x,y);return {tag:e?.tagName,id:e?.id}}",[x,y])
        if hit["id"]!="collectX": failures.append(f"{width}px center hit {hit} instead of close")
        page.mouse.click(x,y)
        if page.locator("#collectModal").count():
            failures.append(f"{width}px actual X click did not close")
            escape(page)
        open_collect(page,0)
        page.mouse.click(70,350)
        assert page.locator("#collectModal").count()==0, f"{width}px backdrop did not close"
        open_collect(page,0);escape(page)
        assert page.locator("#collectModal").count()==0
    assert not failures,failures


def signed_fixture(page):
    page.evaluate("S.logged=true;S.plugin='netease';S.uid=101;S.name='Fixture account'")
    playlist(page)


def expired_current_modal(page, hidden):
    signed_fixture(page);pending=capture(page)
    open_collect(page,0);page.locator("#newPlName").fill("Old session draft")
    page.locator("#collectQ").fill("Fixture target")
    page.locator("#newPlGo").click();wait_requests(page,pending,1)
    if hidden:
        # A concurrent gate transition obscures the old modal before its real
        # in-flight current-session HTTP 401 completes.
        page.evaluate("showGate('<p>Synthetic login gate</p>')")
    page.evaluate("window.__expiredModal=$('#collectModal')")
    pending[0].fulfill(status=401,json={"ok":False,"error":"Fixture expired session"})
    page.wait_for_function("!S.logged&&$('#gate').style.display==='grid'")
    assert page.locator("#collectModal").count()==0, "expired collect DOM remains behind login gate"
    assert page.evaluate("!document.contains(__expiredModal)"),"old instance still attached"
    assert page.evaluate("store.get('collectDraft','')")==""


def expiry_preserves_new_session(page):
    signed_fixture(page);pending=capture(page)
    open_collect(page,0);page.locator("#newPlName").fill("Old pending draft")
    page.locator("#newPlGo").click();wait_requests(page,pending,1);escape(page)
    open_collect(page,1);page.locator("#newPlName").fill("Expiring current draft")
    page.locator("#newPlGo").click();wait_requests(page,pending,2)
    pending[1].fulfill(status=401,json={"ok":False,"error":"Fixture expired session"})
    page.wait_for_function("!S.logged&&$('#gate').style.display==='grid'")
    assert page.locator("#collectModal").count()==0, "current 401 left modal DOM attached"
    # Use the existing gate cleanup and a synthetic new session; no real login.
    page.evaluate("hideGate();S.logged=true;S.uid=202;S.plugin='netease';S.view='plugins'")
    playlist(page);open_collect(page,1)
    page.locator("#newPlName").fill("New session draft")
    pending[0].fulfill(json={"ok":True});page.wait_for_timeout(150)
    visible_beta(page)
    assert page.locator("#newPlName").input_value()=="New session draft"
    assert page.evaluate("store.get('collectDraft','')")=="New session draft"
    page.locator("#newPlGo").click();wait_requests(page,pending,3)
    assert pending[2].request.post_data_json=={"action":"createPlaylist","name":"New session draft","songId":992,"plugin":""}
    pending[2].fulfill(json={"ok":True})
    page.locator("#collectModal").wait_for(state="detached")
    assert page.evaluate("store.get('collectDraft','')")==""


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate",type=Path,default=ROOT/"app-index.html")
    parser.add_argument("--executable")
    args=parser.parse_args()
    from playwright.sync_api import sync_playwright
    failures=[]
    tests=(("close_hit_targets",close_hit_targets),
           ("expired_visible_modal",lambda page:expired_current_modal(page,False)),
           ("expired_hidden_modal",lambda page:expired_current_modal(page,True)),
           ("expiry_preserves_new_session",expiry_preserves_new_session))
    with local_server(args.candidate,None) as base,sync_playwright() as p:
        browser=p.chromium.launch(headless=True,executable_path=args.executable,
            args=["--mute-audio","--autoplay-policy=no-user-gesture-required"])
        try:
            for name,test in tests:
                try:
                    with app_page(browser,base,"/candidate") as page:
                        page.set_default_timeout(3000);test(page)
                    print(json.dumps({"case":name,"result":"pass"}),flush=True)
                except Exception as exc:
                    failures.append(f"{name}: {exc}")
                    print(json.dumps({"case":name,"result":"fail","error":str(exc)}),flush=True)
        finally:browser.close()
    assert not failures,"\n".join(failures)


if __name__=="__main__":
    main()
