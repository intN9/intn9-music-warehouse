#!/usr/bin/env python3
"""Real Chromium playlist-collection modal lifecycle regressions.

Run: python tools/collect_modal_browser.py [--executable /path/to/chromium]
Optional --candidate older.html for baseline red. Only local synthetic data;
all mutation requests are intercepted and explicitly fulfilled by the fixture.
"""
import argparse
import json
from pathlib import Path

from playback_browser import ROOT, app_page, local_server


def playlist(page):
    page.evaluate("""()=>{
      audioEls.forEach(e=>e.muted=true);S.mode='seq';
      S.playlists=[{id:101,name:'Fixture source',count:2},{id:102,name:'Fixture target',count:0}];
      applyAnnRows([[991,'Synthetic Alpha','Fixture Artist A','Fixture Album',110,'C',5,[],[]],
                    [992,'Synthetic Beta','Fixture Artist B','Fixture Album',120,'D',6,[],[]]]);
    }""")
    page.route("**/api/playlist?**",lambda route:route.fulfill(json={"ok":True,"tracks":[
        {"id":991,"name":"Synthetic Alpha","artists":"Fixture Artist A","album":"Fixture Album"},
        {"id":992,"name":"Synthetic Beta","artists":"Fixture Artist B","album":"Fixture Album"}
    ]}))
    page.locator("[data-view=playlists]").click()
    page.locator('[data-plcard="0"]').click()
    page.locator('[data-row="pl:1"]').wait_for()


def open_collect(page, index):
    page.locator(f'[data-row="pl:{index}"] [data-act=collect]').click()
    page.locator("#collectModal").wait_for()


def capture(page):
    pending=[]
    page.route("**/api/collect",lambda route:pending.append(route))
    return pending


def wait_requests(page,pending,n):
    for _ in range(50):
        if len(pending)>=n: return
        page.wait_for_timeout(20)
    raise AssertionError(f"expected {n} fixture requests, got {len(pending)}")


def duplicate_click(page, selector):
    box=page.locator(selector).bounding_box()
    x,y=box["x"]+box["width"]/2,box["y"]+box["height"]/2
    page.mouse.click(x,y);page.mouse.click(x,y)


def escape(page):
    page.keyboard.press("Escape")
    page.locator("#collectModal").wait_for(state="detached")


def add_payload(song):
    return {"action":"addToPlaylist","pid":102,"songId":song,"plugin":""}


def create_payload(song,name):
    return {"action":"createPlaylist","name":name,"songId":song,"plugin":""}


def visible_beta(page):
    assert page.locator("#collectModal").count()==1, "old response dismissed the new Beta modal"
    assert "Synthetic Beta" in page.locator("#collectModal").inner_text(timeout=1500), "wrong modal visible"


def old_add_success(page):
    playlist(page);pending=capture(page)
    open_collect(page,0)
    page.locator('#collectModal [data-collect="1"]').click()
    wait_requests(page,pending,1)
    assert pending[0].request.post_data_json==add_payload(991)
    escape(page);open_collect(page,1)
    page.locator('#collectModal [data-collect="1"]').click()
    wait_requests(page,pending,2)
    assert pending[1].request.post_data_json==add_payload(992)
    pending[0].fulfill(json={"ok":True});page.wait_for_timeout(100)
    visible_beta(page)
    assert page.locator("#collectState").inner_text()=="", page.locator("#collectState").inner_text()
    assert "Synthetic Alpha" in page.locator("#toast").inner_text()
    pending[1].fulfill(json={"ok":True})
    page.locator("#collectModal").wait_for(state="detached")
    assert "Synthetic Beta" in page.locator("#toast").inner_text()


def old_failure_and_current_retry(page):
    playlist(page);pending=capture(page)
    open_collect(page,0);page.locator('#collectModal [data-collect="1"]').click()
    wait_requests(page,pending,1);escape(page);open_collect(page,1)
    pending[0].fulfill(json={"ok":False,"error":"Old A failure fixture"})
    page.wait_for_timeout(100);visible_beta(page)
    assert page.locator("#collectState").inner_text()=="", page.locator("#collectState").inner_text()
    assert "Synthetic Alpha" in page.locator("#toast").inner_text()
    page.locator('#collectModal [data-collect="1"]').click();wait_requests(page,pending,2)
    pending[1].fulfill(json={"ok":False,"error":"Current B failure fixture"})
    page.wait_for_function("$('#collectState').textContent==='Current B failure fixture'")
    page.locator('#collectModal [data-collect="1"]').click();wait_requests(page,pending,3)
    assert pending[1].request.post_data_json==pending[2].request.post_data_json==add_payload(992)
    pending[2].fulfill(json={"ok":True});page.locator("#collectModal").wait_for(state="detached")


def old_create_success_and_new_draft(page):
    playlist(page);pending=capture(page)
    open_collect(page,0);page.locator("#newPlName").fill("Old fixture playlist")
    page.locator("#newPlGo").click()
    wait_requests(page,pending,1)
    assert pending[0].request.post_data_json==create_payload(991,"Old fixture playlist")
    escape(page);open_collect(page,1)
    page.locator("#newPlName").fill("New fixture draft")
    pending[0].fulfill(json={"ok":True});page.wait_for_timeout(100)
    visible_beta(page)
    assert page.locator("#newPlName").input_value()=="New fixture draft"
    assert page.evaluate("store.get('collectDraft','')")=="New fixture draft"
    assert "Old fixture playlist" in page.locator("#toast").inner_text()
    page.locator("#newPlGo").click();wait_requests(page,pending,2)
    assert pending[1].request.post_data_json==create_payload(992,"New fixture draft")
    pending[1].fulfill(json={"ok":False,"error":"Create B retry fixture"})
    page.wait_for_function("$('#collectState').textContent==='Create B retry fixture'")
    page.locator("#newPlGo").click();wait_requests(page,pending,3)
    assert pending[2].request.post_data_json==create_payload(992,"New fixture draft")
    pending[2].fulfill(json={"ok":True})
    page.locator("#collectModal").wait_for(state="detached")
    assert page.evaluate("store.get('collectDraft','')")==""
    assert "New fixture draft" in page.locator("#toast").inner_text()



def duplicate_add_submit(page):
    playlist(page);pending=capture(page)
    open_collect(page,0)
    duplicate_click(page,'#collectModal [data-collect="1"]')
    wait_requests(page,pending,1);page.wait_for_timeout(120)
    assert len(pending)==1,[r.request.post_data_json for r in pending]
    assert pending[0].request.post_data_json==add_payload(991)
    pending[0].fulfill(json={"ok":True});page.locator("#collectModal").wait_for(state="detached")


def duplicate_create_submit(page):
    playlist(page);pending=capture(page)
    open_collect(page,1);page.locator("#newPlName").fill("Independent fixture")
    duplicate_click(page,"#newPlGo")
    wait_requests(page,pending,1);page.wait_for_timeout(120)
    assert len(pending)==1,[r.request.post_data_json for r in pending]
    assert pending[0].request.post_data_json==create_payload(992,"Independent fixture")
    pending[0].fulfill(json={"ok":True});page.locator("#collectModal").wait_for(state="detached")


def filter_timer_lifecycle(page):
    playlist(page);errors=[]
    page.on("pageerror",lambda exc:errors.append(str(exc)))
    open_collect(page,0);page.locator("#collectQ").fill("Fixture target");escape(page)
    page.wait_for_timeout(250)
    assert not errors, errors
    open_collect(page,0);page.locator("#collectQ").fill("Fixture target");escape(page)
    open_collect(page,1);page.wait_for_timeout(250);visible_beta(page)
    assert page.locator("#collectList [data-collect]").count()==2
    page.locator("#collectQ").fill("Fixture target")
    page.wait_for_function("$('#collectList').querySelectorAll('[data-collect]').length===1")
    assert "Fixture target" in page.locator("#collectList").inner_text()


def session_supersedes_old_collect(page):
    playlist(page);pending=capture(page)
    open_collect(page,0);page.locator("#newPlName").fill("Old account draft")
    page.locator("#newPlGo").click();wait_requests(page,pending,1)
    # Exercise the existing session-reset + overlay-cleanup functions. No real
    # login, cookie or account: this isolates a late request from the new UI.
    page.evaluate("resetUserState();hideGate();S.uid=202;S.plugin='netease';S.view='plugins'")
    playlist(page);open_collect(page,1)
    page.locator("#newPlName").fill("New account draft")
    pending[0].fulfill(json={"ok":True});page.wait_for_timeout(150)
    visible_beta(page)
    assert page.locator("#newPlName").input_value()=="New account draft"
    assert page.evaluate("store.get('collectDraft','')")=="New account draft"
    assert "Old account draft" not in page.locator("#toast").inner_text()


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
            for test in (old_add_success,old_failure_and_current_retry,old_create_success_and_new_draft,duplicate_add_submit,duplicate_create_submit,
                         filter_timer_lifecycle,session_supersedes_old_collect):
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
