#!/usr/bin/env python3
import argparse,json
from pathlib import Path
from playback_browser import ROOT,app_page,local_server
SKINS=['apple','spotify','ytm','wmp']
WIDTHS=[1180,1280,1440]
def check(page,skin,w):
 page.set_viewport_size({'width':w,'height':800})
 page.evaluate("""skin=>{localStorage.setItem('v2_sideW','64');localStorage.setItem('v2_sideCollapsed','false');localStorage.removeItem('v2_navClosedGroups');setSkin(skin);location.reload()}""",skin)
 page.wait_for_function("typeof S!=='undefined'&&document.querySelector('#nav .navgroup')")
 page.wait_for_timeout(350)
 d=page.evaluate("""()=>{const side=$('#side'),main=$('#main'),groups=[...document.querySelectorAll('.navgroup')],btns=[...document.querySelectorAll('.navbtn')];const R=e=>{const r=e.getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height,right:r.right,bottom:r.bottom}};return {side:R(side),main:R(main),groups:groups.map(e=>({text:e.textContent.trim(),r:R(e),scroll:e.scrollWidth,client:e.clientWidth,writing:getComputedStyle(e).writingMode})),buttons:btns.slice(0,6).map(e=>({label:e.dataset.label||e.textContent.trim(),r:R(e),hit:document.elementFromPoint(R(e).x+R(e).w/2,R(e).y+R(e).h/2)?.closest('.navbtn')===e}))}}""")
 errs=[]
 if d['side']['w']<190: errs.append('sidebar width '+str(d['side']['w']))
 for g in d['groups']:
  if g['scroll']>g['client']+1: errs.append('group clipped '+g['text'])
  if g['writing']!='horizontal-tb': errs.append('vertical writing '+g['text'])
 for b in d['buttons']:
  if not b['hit']: errs.append('button not hit '+b['label'])
 if d['main']['x']<d['side']['right']-1: errs.append('main overlap')
 nav=page.locator('[data-view="plugins"]')
 if page.locator('body.side-collapsed').count():
  toggle=page.locator('#sideToggle')
  if toggle.is_visible(): toggle.click()
 if not nav.is_visible():
  group=page.locator('#nav .navgroup',has_text='系统')
  if group.is_visible(): group.click()
 nav.wait_for(state='visible')
 nav.click()
 page.wait_for_function("S.view==='plugins'")
 return d,errs
def main():
 p=argparse.ArgumentParser();p.add_argument('--candidate',type=Path,default=ROOT/'app-index.html');p.add_argument('--executable');a=p.parse_args()
 from playwright.sync_api import sync_playwright
 errs=[]
 with local_server(a.candidate,None) as base,sync_playwright() as pw:
  b=pw.chromium.launch(headless=True,executable_path=a.executable,args=['--mute-audio'])
  try:
   for skin in SKINS:
    for w in WIDTHS:
     with app_page(b,base,'/candidate') as pg:
      d,e=check(pg,skin,w);print(json.dumps({'skin':skin,'width':w,'side':d['side'],'groups':d['groups'],'errors':e}),flush=True);errs += [f'{skin}/{w}:{x}' for x in e]
  finally:b.close()
 assert not errs,'\n'.join(errs)
if __name__=='__main__':main()
