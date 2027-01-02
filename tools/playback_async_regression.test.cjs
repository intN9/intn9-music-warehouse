// Run: node --test tools/playback_async_regression.test.cjs
// Uses the real hot-update engine with controllable media promises and mock requests.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {test} = require('node:test');
const vm = require('node:vm');
const html=readFileSync(join(__dirname,'..','app-index.html'),'utf8').replace(/\r\n/g,'\n');
function between(a,b) {
  const start=html.indexOf(a),end=html.indexOf(b,start+a.length);
  assert.ok(start>=0&&end>start,'playback source markers must remain present');
  return html.slice(start,end);
}
function deferred(){let resolve,reject;const promise=new Promise((r,j)=>{resolve=r;reject=j;});return{promise,resolve,reject}}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
const track=id=>({id,name:id,plugin:'netease'});
const error=(name='NotSupportedError')=>Object.assign(new Error(name),{name});
const failureResponse={status:404,headers:{get:()=> 'application/json'},json:async()=>({error:'Synthetic unavailable'})};

class Media {
  constructor(){this.src='';this.paused=true;this.error=null;this.currentTime=0;this.readyState=0;this.plays=[];this.events={};this.loads=0}
  play(){const d=deferred();this.paused=false;this.plays.push({src:this.src,...d});return d.promise}
  pause(){this.paused=true}
  load(){this.paused=true;this.currentTime=0;this.error=null;this.readyState=0;this.loads++}
  addEventListener(name,fn,options){(this.events[name]||=[]).push({fn,once:options?.once})}
  emit(name){for(const handler of [...(this.events[name]||[])]){if(handler.once)this.events[name]=this.events[name].filter(x=>x!==handler);handler.fn({target:this})}}
  getAttribute(name){return this[name]||null}
  removeAttribute(name){this[name]=''}
}

function harness(){
  const S={queue:[],qi:-1,cur:null,mode:'seq'};
  const media=[new Media(),new Media()],probes=[],lyrics=[],toasts=[],timers=new Map(),box={innerHTML:''};
  let nextTimer=0,clock=0;
  const noop=()=>{};
  const context=vm.createContext({
    S,audioEls:media,console,AbortController,lyricState:'none',
    $:selector=>selector==='#lyrics'?box:null,
    syncBar:noop,syncNp:noop,syncSeekUI:noop,reportNow:noop,updateLyric:noop,
    lyricHTML:()=>context.lyricState,
    toast:msg=>toasts.push(msg),
    api:url=>{const d=deferred();lyrics.push({url,...d});return d.promise},
    fetch:url=>{const d=deferred();probes.push({url,...d});return d.promise},
    setTimeout:(fn,ms)=>{const id=++nextTimer;timers.set(id,{fn,at:clock+ms});return id},
    clearTimeout:id=>timers.delete(id)
  });
  vm.runInContext(
    'let audio=audioEls[0];const otherAudio=()=>audio===audioEls[0]?audioEls[1]:audioEls[0];\n'+
    between('let scrobbled=false,lyricLines=','function reportNow(){')+'\n'+
    between('const lyricCache=new Map();','let lyricFollowPause=0;')+
    '\n globalThis.h={playList,step,togglePlay,stopAllAudio,active:()=>audio,seq:()=>playSeq,bitrate:()=>curBr,lines:()=>lyricLines,wanted:()=>wantsPlayback};',context
  );
  const h=context.h;
  return{...h,S,media,probes,lyrics,toasts,context,
    play:ids=>h.playList(ids.map(track),0),
    pendingPlay:()=>h.active().plays.at(-1),
    finishLyric:(id,text)=>{const l=lyrics.find(x=>new URL(x.url,'http://local').searchParams.get('id')===id);assert.ok(l);l.resolve({lyric:'[00:00.00]'+text})},
    end:()=>{h.active().paused=true;h.active().emit('ended')},
    tick(ms){const end=clock+ms;for(;;){const next=[...timers.entries()].filter(([,t])=>t.at<=end).sort((a,b)=>a[1].at-b[1].at)[0];
      if(!next)break;timers.delete(next[0]);clock=next[1].at;next[1].fn()}clock=end}
  };
}

test('pause while initial media play is pending ignores AbortError and stays paused until explicit resume',async()=>{
  const h=harness();h.play(['A']);const pending=h.pendingPlay();h.togglePlay();assert.equal(h.active().paused,true);
  pending.reject(error('AbortError'));await flush();
  assert.equal(h.probes.length,0);assert.equal(h.bitrate(),320000);assert.equal(h.active().plays.length,1);assert.equal(h.active().paused,true);
  h.togglePlay();h.pendingPlay().resolve();await flush();
  assert.equal(h.active().paused,false);assert.equal(h.active().plays.length,2);assert.equal(h.bitrate(),320000);
});

test('pause/resume cancels a genuine pending failure probe even within the same track session',async()=>{
  const h=harness();h.play(['A']);h.pendingPlay().reject(error());await flush();assert.equal(h.probes.length,1);
  const seq=h.seq();h.togglePlay();h.togglePlay();assert.equal(h.seq(),seq);
  h.pendingPlay().resolve();h.probes[0].resolve(failureResponse);await flush();
  assert.equal(h.bitrate(),320000);assert.equal(h.active().plays.length,2);assert.equal(h.active().paused,false);
});

test('obsolete resume reload metadata and timeout cannot restart after stop',async()=>{
  const h=harness();h.play(['A']);h.pendingPlay().resolve();h.togglePlay();h.togglePlay();
  h.pendingPlay().reject(error('NetworkError'));await flush(); // existing resume recovery reloads
  const loads=h.active().loads;assert.ok(loads>=2);
  h.stopAllAudio();h.active().emit('loadedmetadata');h.tick(2000);await flush();
  assert.equal(h.active().paused,true);assert.equal(h.active().plays.length,2);
  assert.equal(h.probes.length,0);assert.equal(h.active().src,'');
});

test('single-repeat play rejection cannot act on the next track session',async()=>{
  const h=harness();h.play(['A','B']);h.pendingPlay().resolve();h.S.mode='one';h.end();
  const old=h.pendingPlay();assert.match(old.src,/id=A&/);h.step(1);const next=h.pendingPlay();
  assert.match(next.src,/id=B&/);old.reject(error());await flush();
  assert.equal(h.probes.length,0);assert.equal(h.S.cur.id,'B');assert.equal(h.bitrate(),320000);
  next.resolve();await flush();assert.equal(h.active().paused,false);
});

test('same-track cold lyric response is accepted after successful bitrate fallback',async()=>{
  const h=harness();h.play(['A']);assert.equal(h.context.lyricState,'loading');
  h.pendingPlay().reject(error());await flush();
  h.probes[0].resolve(failureResponse);await flush();assert.equal(h.bitrate(),128000);
  h.pendingPlay().resolve();h.finishLyric('A','Synthetic A line');await flush();
  assert.equal(h.context.lyricState,'ready');assert.equal(h.lines()[0].s,'Synthetic A line');
  assert.equal(h.S.cur.id,'A');
});

test('late old-track lyrics remain rejected after a genuine track change',async()=>{
  const h=harness();h.play(['A']);h.play(['B']);
  h.finishLyric('B','Synthetic B line');await flush();assert.equal(h.lines()[0].s,'Synthetic B line');
  h.finishLyric('A','Synthetic stale A line');await flush();
  assert.equal(h.context.lyricState,'ready');assert.equal(h.lines()[0].s,'Synthetic B line');
});

test('genuine high/low bitrate failures still retry and skip to the next track',async()=>{
  const h=harness();h.play(['A','B']);h.pendingPlay().reject(error());await flush();
  h.probes[0].resolve(failureResponse);await flush();assert.equal(h.bitrate(),128000);
  h.pendingPlay().reject(error());await flush();
  h.probes[1].resolve(failureResponse);await flush();
  assert.equal(h.S.cur.id,'B');assert.equal(h.bitrate(),320000);assert.match(h.pendingPlay().src,/id=B&/);
  h.pendingPlay().resolve();await flush();assert.equal(h.active().paused,false);
});


test('pause click during resume watchdog reload cancels intent despite media.paused',async()=>{
  const h=harness();h.play(['A']);h.togglePlay();h.togglePlay();
  h.tick(1800); // resume watchdog invokes load(); browser is paused while waiting for metadata
  assert.equal(h.active().paused,true,'fixture must be inside the real reload wait');
  assert.equal(h.wanted(),true,'resume intent is still active before the next user click');
  const attempts=h.active().plays.length;
  h.togglePlay(); // this is Pause, not a new Resume
  assert.equal(h.wanted(),false);assert.equal(h.active().paused,true);
  h.active().emit('loadedmetadata');h.tick(2000);await flush();
  assert.equal(h.active().paused,true);assert.equal(h.active().plays.length,attempts);
  assert.equal(h.probes.length,0);
  h.togglePlay();assert.equal(h.wanted(),true);assert.equal(h.active().paused,false);
  h.pendingPlay().resolve();await flush();assert.equal(h.active().plays.length,attempts+1);
});
