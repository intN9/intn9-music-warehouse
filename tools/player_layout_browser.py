#!/usr/bin/env python3
"""Real muted Chromium geometry regression for mixed queues and bottom controls.

Run: python tools/player_layout_browser.py [--executable /path/to/chromium]
Use --candidate older.html for baseline evidence; --screenshots DIR is optional.
Only synthetic silent media and local fixture data; no real service access.
"""
import argparse
import json
from pathlib import Path

from playback_browser import ROOT, app_page, local_server

SKINS = ("apple", "spotify", "ytm", "wmp")
# 1180 is the native host's minimum width; 1024 covers web/constraint stress.
WIDTHS = (1024, 1180, 1300)

BAR = """() => {
 const bar=$('#playerBar'), info=$('#pbInfo'), title=info.querySelector('b');
 const rect=e=>e.getBoundingClientRect();
 const b=rect(bar), shel=rect($('#side')), tr=rect(title), art=rect(info.querySelector('span'));
 const nodes=[...bar.querySelectorAll('button,input,#pbRight .volIco,#pbTime')];
 const viable=nodes.filter(e=>getComputedStyle(e).display!=='none');
 const errors=[], controls=[];
 for(const e of viable){
   const r=rect(e), key=e.id||e.dataset.seekjump||e.className;
   controls.push({key,r:[r.x,r.y,r.width,r.height].map(x=>Math.round(x))});
   if(r.width<1||r.height<1||r.left<b.left-1||r.right>b.right+1)errors.push('outside:'+key);
   if(e.matches('button,input')&&document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)?.closest('button,input')!==e)
     errors.push('blocked:'+key);
 }
 for(let i=0;i<viable.length;i++)for(let j=i+1;j<viable.length;j++){
   const a=rect(viable[i]),c=rect(viable[j]),x=Math.min(a.right,c.right)-Math.max(a.left,c.left),y=Math.min(a.bottom,c.bottom)-Math.max(a.top,c.top);
   if(x>1&&y>1)errors.push('overlap:'+(viable[i].id||viable[i].dataset.seekjump)+'/'+(viable[j].id||viable[j].dataset.seekjump)+':'+Math.round(x)+'x'+Math.round(y));
 }
 if(b.left<shel.right-1)errors.push('sidebar overlap');
 if(tr.width<Math.min(70,title.scrollWidth)-1)errors.push('title too narrow');
 if(art.width<Math.min(70,info.querySelector('span').scrollWidth)-1)errors.push('artist too narrow');
 // All prior controls remain in the bar, including the 10/30 second jumps.
 if(viable.filter(e=>e.matches('button')).length!==13)errors.push('missing button');
 return {title_width:Math.round(tr.width),artist_width:Math.round(art.width),
  bar:[b.x,b.y,b.width,b.height].map(Math.round),errors,controls};
}"""

QUEUE = """selector=>{
 const q=$(selector), rows=[...q.querySelectorAll('.row')], errors=[];
 const rect=e=>e.getBoundingClientRect(), qr=rect(q), fullscreen=selector==='#npQueueList';
 const nodes=rows.map(row=>{
  const r=rect(row), title=row.querySelector('.rowmain'), fav=row.querySelector('[data-act=fav]'),
    play=row.querySelector('[data-act=play]'), ctl=fullname=>row.querySelector(fullname);
  const f=rect(fav),t=rect(title),p=rect(play), dur=ctl('.qdur'), rm=ctl('.qrm');
  for(const e of [fav,play,...(dur?[dur]:[]),...(rm?[rm]:[])]){
   const b=rect(e), key=e.dataset.act||e.className;
   if(b.left<qr.left-1||b.right>qr.right+1||b.top<r.top-1||b.bottom>r.bottom+1)errors.push('clipped:'+key);
   if(e===fav||e===rm){if(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2)?.closest('button')!==e)errors.push('blocked:'+key)}
  }
  if(t.width<100)errors.push('row title too narrow');
  if(fullscreen&&!dur)errors.push('missing duration slot');
  if(fullscreen&&dur&&row.dataset.row.endsWith(':1')&&dur.textContent!=='3:57')errors.push('missing Bili duration');
  if(fullscreen&&dur&&row.dataset.row.endsWith(':2')&&dur.textContent!=='')errors.push('fabricated unknown duration');
  return {row:row.dataset.row,title:Math.round(t.width),fav_x:Math.round(f.x),duration:dur?.textContent??null};
 });
 if(q.scrollWidth>q.clientWidth+1)errors.push('horizontal overflow '+(q.scrollWidth-q.clientWidth));
 if(new Set(nodes.map(x=>x.fav_x)).size!==1)errors.push('favorite columns not aligned');
 return {overflow:q.scrollWidth-q.clientWidth,rows:nodes,errors};
}"""


def screenshot(page, directory, name):
    if directory:
        page.screenshot(path=str(directory / (name + ".png")), animations="disabled")


def scene(browser, base, skin, width, directory):
    with app_page(browser, base, "/candidate") as page:
        page.set_viewport_size({"width": width, "height": 800})
        page.evaluate("""skin=>{
          audioEls.forEach(e=>e.muted=true);S.mode='seq';setSkin(skin);
          playList([
            {id:'editA',name:'Synthetic title with deliberately long text repeated repeated repeated',
             artist:'Synthetic artist with deliberately long text repeated repeated',duration:236000},
            {id:'editB',name:'Synthetic Bilibili track with long title repeated repeated',
             artist:'Synthetic Bili artist',duration:237000,plugin:'bilibili'},
            {id:'editC',name:'Synthetic Bilibili unknown duration',artist:'Fixture C',plugin:'bilibili'},
            {id:'editD',name:'Synthetic standard track',artist:'Fixture D',duration:239000}
          ],0);
          pauseCurrent();syncBar();syncNp();
        }""", skin)
        page.wait_for_timeout(100)
        bar = page.evaluate(BAR)
        screenshot(page, directory, f"{skin}-{width}-bar")
        page.evaluate("""()=>{
          window.__longMeta=[S.cur.name,S.cur.artist];S.cur.name='Test';S.cur.artist='QA';syncBar();
        }""")
        short = page.evaluate(BAR)
        page.evaluate("""()=>{[S.cur.name,S.cur.artist]=window.__longMeta;syncBar()}""")
        page.locator("#pbInfo").click()
        page.locator('[data-npmode="queue"]').click()
        queue = page.evaluate(QUEUE, "#npQueueList")
        screenshot(page, directory, f"{skin}-{width}-queue")
        page.locator("#npClose").click()
        page.locator("#pbQueue").click()
        page.wait_for_timeout(300)  # Allow the drawer's entrance to complete before hit testing.
        drawer = page.evaluate(QUEUE, "#queueList")
        screenshot(page, directory, f"{skin}-{width}-drawer")
        return {"skin":skin,"width":width,"bar":bar,"short_bar":short,"queue":queue,"drawer":drawer}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, default=ROOT / "app-index.html")
    parser.add_argument("--executable")
    parser.add_argument("--screenshots", type=Path)
    args = parser.parse_args()
    if args.screenshots:
        args.screenshots.mkdir(parents=True, exist_ok=True)
    from playwright.sync_api import sync_playwright
    errors = []
    with local_server(args.candidate,None) as base,sync_playwright() as p:
        browser = p.chromium.launch(headless=True,executable_path=args.executable,
                                    args=["--mute-audio","--autoplay-policy=no-user-gesture-required"])
        try:
            for skin in SKINS:
                for width in WIDTHS:
                    result=scene(browser,base,skin,width,args.screenshots)
                    print(json.dumps(result,ensure_ascii=False),flush=True)
                    for part in ("bar","short_bar","queue","drawer"):
                        errors.extend(f"{skin}/{width}/{part}: {e}" for e in result[part]["errors"])
        finally:
            browser.close()
    assert not errors,"\n".join(errors)


if __name__=="__main__":
    main()
