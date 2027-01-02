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


def scenario(browser, base, action, delayed=False, plugin='netease', coexist=False, slow_poll=False, stale_poll=False, ping_failures=0, verified_guest=False):
    ctx = browser.new_context(viewport={'width': 1280, 'height': 840}, reduced_motion='reduce')
    ctx.add_init_script(INIT)
    state = {'uid': 101, 'plugin': 'netease', 'ping_count': 0, 'fail_ping': 0, 'failed_pings': 0}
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
            state['ping_count'] += 1
            if state['fail_ping']:
                state['fail_ping'] -= 1
                state['failed_pings'] += 1
                return r.fulfill(status=503, json={'error': 'synthetic temporary ping failure'})
            result = {'loggedIn': bool(state['uid']), 'uid': state['uid'], 'plugin': state['plugin'],
                      'nickname': f'Synthetic {state["uid"]}', 'savedPlugins': ['netease', 'fixture'] if stale_poll else ['netease']}
        elif path == '/api/switch-plugin':
            state.update(uid=202, plugin='fixture')
            result = {'ok': True}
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
        if stale_poll:
            page.locator('#platGrid [data-plat="fixture"] .platAct').click()
            page.locator('#platSwitch').click()
            page.wait_for_function("S.uid===202 && S.logged && !authEntryPending && $('#gate').style.display==='none'", timeout=6000)
            page.evaluate("api('/api/synthetic-expired').catch(()=>{})")
            # Old QR remains outstanding here: the first real current 401 must work.
            page.wait_for_function("!S.logged && $('#gate').style.display==='grid'", timeout=3500)
            polls[0].fulfill(status=200, json={'code': 801})
            page.wait_for_timeout(150)
            assert not page.evaluate('S.logged')
            assert not errors, errors
            print(json.dumps({'scenario':'old_cancelled_poll_new_session_401','result':'pass'}),flush=True)
            return
        def dismiss():
            if action == 'escape':
                page.keyboard.press('Escape')
            else:
                page.locator('#gateBack' if action == 'return' else '#gateEnterBtn').click()
        def finish():
            if not coexist:
                state.update(uid=0 if verified_guest else 202, plugin='' if verified_guest else plugin)
            polls[0].fulfill(status=200, json={'code': 803, 'uid': 202, 'nickname': 'Synthetic 202', 'coexist': coexist})
        if delayed:
            dismiss()
            page.wait_for_function("$('#gate').style.display==='none'")
            state['fail_ping']=ping_failures
            finish()
        else:
            prior_ping_count=state['ping_count']
            finish()
            page.wait_for_function("$('#qrstate')?.textContent==='登录成功，点进入软件'")
            assert page.evaluate("$('#gate').style.display")=='grid', 'explicit entry UX changed'
            if ping_failures:
                # Let the QR-success icon refresh use its normal ping; inject only
                # the following explicit session-entry ping(s).
                for _ in range(60):
                    if state['ping_count']>prior_ping_count:
                        break
                    page.wait_for_timeout(100)
                assert state['ping_count']>prior_ping_count
                page.wait_for_timeout(100)
                state['fail_ping']=ping_failures
            dismiss()
        if ping_failures>1:
            page.wait_for_function("authEntryPending && !authEntryInFlight && $('#gate').style.display==='grid' && $('#qrstate')?.textContent.includes('synthetic temporary ping failure')", timeout=6000)
            assert page.evaluate("$('#shell').style.visibility")=='hidden'
            page.locator('#gateEnterBtn').click()
        if verified_guest:
            page.wait_for_function("!S.logged && !authEntryPending && S.view==='plugins' && $('#plgBody [data-plat]')", timeout=6000)
            assert not errors, errors
            print(json.dumps({'scenario':'verified_guest_plugin_render','result':'pass'}),flush=True)
            return
        expected = 101 if coexist else 202
        page.wait_for_function("uid=>S.uid===uid && S.logged && !authEntryPending && $('#gate').style.display==='none' && $('#main').childElementCount>0", arg=expected, timeout=6000)
        assert page.evaluate("S.name")==f'Synthetic {expected}'
        assert state['failed_pings']==ping_failures
        # Authentic current-session 401 must still work after handoff.
        page.evaluate("api('/api/synthetic-expired').catch(()=>{})")
        page.wait_for_function("!S.logged && !authEntryPending && $('#gate').style.display==='grid'", timeout=6000)
        assert not errors, errors
        print(json.dumps({'scenario': action, 'delayed': delayed, 'plugin': plugin, 'coexist': coexist, 'slow_poll': slow_poll, 'ping_failures':ping_failures, 'result':'pass'}), flush=True)
    finally:
        ctx.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path, default=ROOT / 'app-index.html')
    parser.add_argument('--executable')
    parser.add_argument('--new-only', action='store_true', help='Run only current session-recovery regressions')
    args = parser.parse_args()
    from playwright.sync_api import sync_playwright
    failures=[]
    with local_server(args.candidate, None) as base, sync_playwright() as p:
        browser=p.chromium.launch(headless=True, executable_path=args.executable, args=['--mute-audio'])
        try:
            for action, delayed, plugin, coexist, slow_poll, stale_poll, ping_failures, verified_guest in [
                ('return', False, 'netease', False, False, False, 0, False), ('escape', False, 'netease', False, False, False, 0, False),
                ('return', True, 'netease', False, False, False, 0, False), ('escape', True, 'netease', False, False, False, 0, False),
                ('enter', False, 'netease', False, False, False, 0, False), ('return', False, 'bilibili', True, False, False, 0, False),
                ('return', False, 'fixture', False, False, False, 0, False), ('escape', True, 'fixture', False, False, False, 0, False),
                ('return', True, 'netease', False, True, False, 0, False),
                ('return', False, 'netease', False, False, True, 0, False),
                ('return', False, 'netease', False, False, False, 1, False),
                ('escape', True, 'netease', False, False, False, 1, False),
                ('return', False, 'netease', False, False, False, 2, False),
                ('return', False, 'netease', False, False, False, 0, True),
            ]:
                if args.new_only and not (stale_poll or ping_failures or verified_guest):
                    continue
                try:
                    scenario(browser,base,action,delayed,plugin,coexist,slow_poll,stale_poll,ping_failures,verified_guest)
                except Exception as e:
                    failures.append((action,delayed,plugin,coexist,str(e)))
                    print(json.dumps({'scenario': action,'delayed':delayed,'plugin':plugin,'coexist':coexist,'slow_poll':slow_poll,'stale_poll':stale_poll,'ping_failures':ping_failures,'verified_guest':verified_guest,'result':'FAIL','error':str(e)}),flush=True)
        finally:
            browser.close()
    if failures:
        raise SystemExit(f'{len(failures)} browser regression(s) failed')


if __name__=='__main__':
    main()
