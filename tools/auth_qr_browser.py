#!/usr/bin/env python3
"""Muted real Chromium QR handoff regressions with synthetic local host responses.

Run: python tools/auth_qr_browser.py --executable /usr/bin/chromium
No real account, credential, external network or audio. --candidate overrides HTML.
"""
import argparse
import json
from pathlib import Path
from urllib.parse import urlsplit

from playback_browser import ROOT, INIT, local_server


def scenario(browser, base, action, delayed=False, plugin='netease', coexist=False, slow_poll=False):
    ctx = browser.new_context(viewport={'width': 1280, 'height': 840}, reduced_motion='reduce')
    ctx.add_init_script(INIT)
    state = {'uid': 101, 'plugin': 'netease'}
    polls, errors = [], []
    plugins = [{'id': p, 'name': p, 'capabilities': ['qr-login', 'library']}
               for p in ('netease', 'bilibili', 'fixture')]

    def route(r):
        url = r.request.url
        if not url.startswith(base + '/'):
            if url.startswith('data:'):
                return r.continue_()
            return r.abort()
        path = urlsplit(url).path
        if not path.startswith('/api/'):
            return r.continue_()
        if path == '/api/qr/check':
            polls.append(r)
            return  # test controls when the host's session replacement completes
        if path == '/api/ping':
            result = {'loggedIn': True, 'uid': state['uid'], 'plugin': state['plugin'],
                      'nickname': f'Synthetic {state["uid"]}', 'savedPlugins': ['netease']}
        elif path == '/api/plugins':
            result = {'plugins': plugins}
        elif path == '/api/qr/key':
            result = {'unikey': 'synthetic-qr-key'}
        elif path == '/api/synthetic-expired':
            return r.fulfill(status=401, json={'error': 'synthetic expired'})
        else:
            result = {'ok': True, 'albums': [], 'playlists': [], 'ann': {}, 'rows': []}
        return r.fulfill(status=200, json=result)

    ctx.route('**/*', route)
    page = ctx.new_page()
    page.on('pageerror', lambda exc: errors.append(str(exc)))
    try:
        page.goto(base + '/candidate', wait_until='domcontentloaded')
        page.wait_for_function("typeof S!=='undefined' && S.uid===101 && S.libState==='ready' && $('#main').childElementCount>0", timeout=12000)
        page.locator('[data-view="plugins"]').click()
        page.locator(f'#plgBody [data-plat="{plugin}"] .logoBox').click()
        page.wait_for_function("$('#qrstate')?.textContent==='等待扫码'", timeout=12000)
        for _ in range(70):
            if polls:
                break
            page.wait_for_timeout(100)
        assert polls, 'actual QR polling never sent request'
        if slow_poll:
            # Demands a single outstanding poll while its response is held.
            page.wait_for_timeout(2100)
            assert len(polls)==1, f'overlapping polls {len(polls)}'
        def dismiss():
            if action == 'escape':
                page.keyboard.press('Escape')
            else:
                page.locator('#gateBack' if action == 'return' else '#gateEnterBtn').click()
        def finish():
            if not coexist:
                state.update(uid=202, plugin=plugin)
            polls[0].fulfill(status=200, json={'code': 803, 'uid': 202, 'nickname': 'Synthetic 202', 'coexist': coexist})
        if delayed:
            dismiss()
            page.wait_for_function("$('#gate').style.display==='none'")
            finish()
        else:
            finish()
            page.wait_for_function("$('#qrstate')?.textContent==='登录成功，点进入软件'")
            assert page.evaluate("$('#gate').style.display")=='grid', 'explicit entry UX changed'
            dismiss()
        expected = 101 if coexist else 202
        page.wait_for_function("uid=>S.uid===uid && S.logged && !authEntryPending && $('#gate').style.display==='none' && $('#main').childElementCount>0", arg=expected, timeout=6000)
        assert page.evaluate("S.name")==f'Synthetic {expected}'
        # Authentic current-session 401 must still work after handoff.
        page.evaluate("api('/api/synthetic-expired').catch(()=>{})")
        page.wait_for_function("!S.logged && !authEntryPending && $('#gate').style.display==='grid'", timeout=6000)
        assert not errors, errors
        print(json.dumps({'scenario': action, 'delayed': delayed, 'plugin': plugin, 'coexist': coexist, 'slow_poll': slow_poll, 'result':'pass'}), flush=True)
    finally:
        ctx.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path, default=ROOT / 'app-index.html')
    parser.add_argument('--executable')
    args = parser.parse_args()
    from playwright.sync_api import sync_playwright
    failures=[]
    with local_server(args.candidate, None) as base, sync_playwright() as p:
        browser=p.chromium.launch(headless=True, executable_path=args.executable, args=['--mute-audio'])
        try:
            for action, delayed, plugin, coexist, slow_poll in [
                ('return', False, 'netease', False, False), ('escape', False, 'netease', False, False),
                ('return', True, 'netease', False, False), ('escape', True, 'netease', False, False),
                ('enter', False, 'netease', False, False), ('return', False, 'bilibili', True, False),
                ('return', False, 'fixture', False, False), ('escape', True, 'fixture', False, False),
                ('return', True, 'netease', False, True),
            ]:
                try:
                    scenario(browser,base,action,delayed,plugin,coexist,slow_poll)
                except Exception as e:
                    failures.append((action,delayed,plugin,coexist,str(e)))
                    print(json.dumps({'scenario': action,'delayed':delayed,'plugin':plugin,'coexist':coexist,'slow_poll':slow_poll,'result':'FAIL','error':str(e)}),flush=True)
        finally:
            browser.close()
    if failures:
        raise SystemExit(f'{len(failures)} browser regression(s) failed')


if __name__=='__main__':
    main()
