// Run: node --test tools/auth_update_regression.test.cjs
// Execute the real hot-update auth and update handlers in an isolated VM.
// No real accounts, requests, files, media, browser, or subprocesses.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {test} = require('node:test');
const vm = require('node:vm');

const html = readFileSync(join(__dirname, '..', 'app-index.html'), 'utf8').replace(/\r\n/g, '\n');
function sourceBetween(start,end) {
  const a=html.indexOf(start), b=html.indexOf(end,a+start.length);
  assert.ok(a>=0&&b>a,'real HTML source markers must remain present');
  return html.slice(a,b);
}
function deferred() {
  let resolve,reject;
  const promise=new Promise((res,rej)=>{resolve=res;reject=rej});
  return {promise,resolve,reject};
}
const ns=()=>{};
const quiet={warn:ns,error:ns,log:ns};

function authHarness() {
  const requests=[], els=new Map([['#gate',{style:{display:'grid'}}]]);
  let resets=0,gates=0,clock=100000;
  const ctx=vm.createContext({
    S:{logged:true,plugin:'netease',uid:'A',name:'Account A',avatar:'A'},
    userGen:0,AbortController,Date:{now:()=>clock},console:quiet,
    setTimeout:()=>1,clearTimeout:ns,clearInterval:ns,qrTimer:null,
    fetch:path=>{const req=deferred();req.path=path;requests.push(req);return req.promise},
    $:id=>{if(!els.has(id))els.set(id,{});return els.get(id)},
    platCache:[],savedPlats:['netease','bilibili'],esc:String,
    window:{},performance:{now:()=>0},hideGate:ns,go:ns,loadLibrary:()=>Promise.resolve(),
    annLibSig:()=>'',annCacheGet:()=>Promise.resolve(null),loadAnnList:()=>Promise.resolve(true),refreshAnnViews:ns,pollStats:ns,
    resetUserState:()=>{resets++;ctx.userGen++},buildNav:ns,
    gateShell:()=>{gates++},stepsHtml:()=>'',toast:ns,
  });
  vm.runInContext(sourceBetween('let authGateAt=', 'function cover(url,'),ctx);
  vm.runInContext('globalThis.testPost=post',ctx);
  vm.runInContext(sourceBetween('async function enterWithSession(force)', 'function enterSoftware()'),ctx);
  vm.runInContext(sourceBetween('function platformLogin(pid,', 'function qrContent('),ctx);
  function setAccount(plugin,uid,advance=true) {
    Object.assign(ctx.S,{logged:true,plugin,uid,name:uid,avatar:uid});
    if(advance)ctx.userGen++;
  }
  function start() {
    return ctx.apiFetch('/synthetic/account-only',{},1000).then(
      value=>value.status,error=>error.code
    );
  }
  return {ctx,requests,setAccount,start,els,
    get resets(){return resets},get gates(){return gates},tick:ms=>{clock+=ms}};
}

test('late 401 from A cannot reset new account B',async()=>{
  const h=authHarness(),p=h.start();
  h.setAccount('bilibili','B');
  h.requests[0].resolve({status:401});
  assert.equal(await p,401,'caller must still receive 401');
  assert.equal(h.ctx.S.logged,true);
  assert.equal(h.ctx.S.uid,'B');
  assert.equal(h.resets,0);assert.equal(h.gates,0);
});

test('late guest 401 cannot reset a subsequently signed-in account',async()=>{
  const h=authHarness();
  Object.assign(h.ctx.S,{logged:false,plugin:'',uid:0});
  const p=h.start();h.setAccount('netease','B');
  h.requests[0].resolve({status:401});
  assert.equal(await p,401);
  assert.equal(h.ctx.S.uid,'B');assert.equal(h.resets,0);
});

function response(status,body={}){return {status,ok:status>=200&&status<300,json:async()=>body}}
const flush=async()=>{for(let i=0;i<12;i++)await Promise.resolve()};

test('actual saved same-account re-login advances generation before ping; late old 401 ignored',async()=>{
  const h=authHarness(),p=h.start();
  h.ctx.platformLogin('netease');const login=h.els.get('#platSwitch').onclick();
  assert.match(h.requests[1].path,/switch-plugin/);
  h.requests[1].resolve(response(200,{ok:true}));await flush();
  assert.equal(h.ctx.userGen,1);assert.equal(h.resets,1);
  assert.equal(h.requests[2].path,'/api/ping');
  h.requests[0].resolve(response(401));assert.equal(await p,401);
  const during=h.start(),duringReq=h.requests.at(-1);
  h.requests[2].resolve(response(200,{loggedIn:true,plugin:'netease',uid:'A'}));await login;
  assert.equal(h.ctx.S.logged,true);assert.equal(h.ctx.S.uid,'A');assert.equal(h.resets,2);
  duringReq.resolve(response(401));assert.equal(await during,401);assert.equal(h.ctx.S.logged,true);
  const now=h.start();h.requests.at(-1).resolve(response(401));assert.equal(await now,401);
  assert.equal(h.ctx.S.logged,false);assert.equal(h.resets,3);
});

test('actual expired saved target B does not kick valid active A; subsequent active 401 still does',async()=>{
  const h=authHarness();h.ctx.platformLogin('bilibili');const login=h.els.get('#platSwitch').onclick();
  h.requests[0].resolve(response(401,{error:'这个平台登录已失效，请重新扫码'}));await login;
  assert.equal(h.els.get('#qrstate').textContent,'这个平台登录已失效，请重新扫码');
  assert.equal(h.ctx.S.logged,true);assert.equal(h.ctx.S.plugin,'netease');assert.equal(h.resets,0);
  const p=h.start();h.requests.at(-1).resolve(response(401));assert.equal(await p,401);
  assert.equal(h.resets,1);
});

test('QR success replaces session generation, coexisting Bilibili scan does not',async()=>{
  const h=authHarness(),p=h.start();
  const coexist=h.ctx.api('/api/qr/check?plugin=bilibili');h.requests.at(-1).resolve(response(200,{code:803,coexist:true}));await coexist;
  assert.equal(h.ctx.userGen,0);
  const login=h.ctx.api('/api/qr/check?plugin=netease');h.requests.at(-1).resolve(response(200,{code:803}));await login;
  assert.equal(h.ctx.userGen,1);
  h.requests[0].resolve(response(401));assert.equal(await p,401);assert.equal(h.ctx.S.logged,true);
});

test('successful QR login followed by actual go navigation refreshes new account even on same view',async()=>{
  const h=authHarness(),p=h.ctx.api('/api/qr/check?plugin=netease');
  h.requests[0].resolve(response(200,{code:803,uid:'B'}));await p;
  assert.equal(h.requests.length,1,'visible QR retains explicit entry flow');
  h.els.get('#gate').style.display='none';
  const normalGo=h.ctx.go;
  vm.runInContext(sourceBetween('function go(view){','/* ===== 标注 ===== */'),h.ctx);
  const navigating=h.ctx.go('home');h.ctx.go=normalGo;
  assert.equal(h.requests.at(-1).path,'/api/ping');
  h.requests.at(-1).resolve(response(200,{loggedIn:true,uid:'B',plugin:'netease'}));await navigating;
  assert.equal(h.ctx.S.uid,'B');assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
  const expired=h.start();h.requests.at(-1).resolve(response(401));await expired;assert.equal(h.ctx.S.logged,false);
});

test('late QR 803 after gate dismissal automatically reconciles and ignores old 401',async()=>{
  const h=authHarness(),old=h.start();
  const pending=h.ctx.api('/api/qr/check?plugin=netease');
  h.els.get('#gate').style.display='none';
  h.requests[1].resolve(response(200,{code:803,uid:'B'}));await pending;
  assert.equal(h.requests.at(-1).path,'/api/ping');
  h.requests[0].resolve(response(401));await old;
  h.requests.at(-1).resolve(response(200,{loggedIn:true,uid:'B',plugin:'netease'}));await flush();
  assert.equal(h.ctx.S.uid,'B');assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
  const expired=h.start();h.requests.at(-1).resolve(response(401));await expired;assert.equal(h.ctx.S.logged,false);
});

test('QR 803 during explicit entry ping supersedes stale ping even with gate still visible',async()=>{
  const h=authHarness(),poll=h.ctx.api('/api/qr/check?plugin=netease');
  const oldEntry=h.ctx.enterWithSession();const oldPing=h.requests.at(-1);
  h.requests[0].resolve(response(200,{code:803,uid:'B'}));await poll;
  const newPing=h.requests.at(-1);assert.notEqual(newPing,oldPing);assert.equal(newPing.path,'/api/ping');
  oldPing.resolve(response(200,{loggedIn:true,uid:'A',plugin:'netease'}));await oldEntry;
  newPing.resolve(response(200,{loggedIn:true,uid:'B',plugin:'netease'}));await flush();
  assert.equal(h.ctx.S.uid,'B');assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
});

test('cancelled old QR in flight cannot suppress first genuine 401 after saved account switch',async()=>{
  const h=authHarness(),oldPoll=h.ctx.api('/api/qr/check?plugin=netease');
  h.ctx.platformLogin('bilibili');const login=h.els.get('#platSwitch').onclick();
  h.requests[1].resolve(response(200,{ok:true}));await flush();
  h.requests[2].resolve(response(200,{loggedIn:true,uid:'B',plugin:'bilibili'}));await login;
  const current=h.start();h.requests.at(-1).resolve(response(401));await current;
  assert.equal(h.ctx.S.logged,false,'first genuine new generation 401 must expire immediately');
  h.requests[0].resolve(response(200,{code:801}));await oldPoll;
  assert.equal(h.ctx.S.logged,false);assert.equal(h.gates,2); // saved login gate + expiry gate
});

test('after QR replacement transient ping 503 retries without becoming guest',async()=>{
  const h=authHarness(),qr=h.ctx.api('/api/qr/check?plugin=netease');
  h.requests[0].resolve(response(200,{code:803,uid:'B'}));await qr;
  const entry=h.ctx.enterWithSession();h.requests.at(-1).resolve(response(503,{error:'temporary'}));await flush();
  assert.equal(h.requests.length,3,'one immediate retry must happen');
  h.requests.at(-1).resolve(response(200,{loggedIn:true,uid:'B',plugin:'netease'}));await entry;
  assert.equal(h.ctx.S.uid,'B');assert.equal(h.ctx.S.logged,true);assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
});

test('after QR replacement persistent ping failure remains recoverable and does not expose old account',async()=>{
  const h=authHarness(),qr=h.ctx.api('/api/qr/check?plugin=netease');
  h.requests[0].resolve(response(200,{code:803,uid:'B'}));await qr;
  const entry=h.ctx.enterWithSession();h.requests.at(-1).resolve(response(503,{error:'temporary'}));await flush();
  const retry=h.requests.at(-1);assert.equal(h.requests.length,3);retry.resolve(response(503,{error:'still unavailable'}));await entry;
  assert.equal(vm.runInContext('authEntryPending',h.ctx),true);assert.equal(h.gates,1);
  const recover=h.ctx.enterWithSession();h.requests.at(-1).resolve(response(200,{loggedIn:true,uid:'B',plugin:'netease'}));await recover;
  assert.equal(h.ctx.S.uid,'B');assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
});

test('verified guest ping after QR replacement clears old view and forces plugin render',async()=>{
  const h=authHarness(),qr=h.ctx.api('/api/qr/check?plugin=netease');
  h.requests[0].resolve(response(200,{code:803,uid:'B'}));await qr;
  h.ctx.S.view='plugins';let rendered=false;h.ctx.go=view=>{assert.equal(h.ctx.S.view,'');assert.equal(view,'plugins');rendered=true};
  const entry=h.ctx.enterWithSession();h.requests.at(-1).resolve(response(200,{loggedIn:false,uid:0}));await entry;
  assert.equal(h.ctx.S.logged,false);assert.equal(rendered,true);assert.equal(vm.runInContext('authEntryPending',h.ctx),false);
});

test('token login success advances session generation and target token refusal preserves active account',async()=>{
  const h=authHarness(),old=h.start();
  const bad=h.ctx.testPost('/api/plugin-token-login',{plugin:'qq',token:'synthetic'});h.requests.at(-1).resolve(response(401,{error:'expired'}));await assert.rejects(bad,/expired/);
  assert.equal(h.ctx.userGen,0);assert.equal(h.ctx.S.logged,true);
  const login=h.ctx.testPost('/api/plugin-token-login',{plugin:'qq',token:'synthetic'});h.requests.at(-1).resolve(response(200,{ok:true}));await login;
  assert.equal(h.ctx.userGen,1);h.requests[0].resolve(response(401));assert.equal(await old,401);assert.equal(h.ctx.S.logged,true);
});

test('identity must match even if a generation change was missed',async()=>{
  const h=authHarness(),p=h.start();
  h.setAccount('bilibili','A',false);
  h.requests[0].resolve({status:401});
  assert.equal(await p,401);assert.equal(h.ctx.S.plugin,'bilibili');
  assert.equal(h.resets,0);
});

test('current 401 resets exactly once and duplicate in-flight 401 cannot reset again',async()=>{
  const h=authHarness(),a=h.start(),b=h.start();
  h.requests[0].resolve({status:401});assert.equal(await a,401);
  h.requests[1].resolve({status:401});assert.equal(await b,401);
  assert.equal(h.ctx.S.logged,false);assert.equal(h.ctx.S.uid,0);
  assert.equal(h.resets,1);assert.equal(h.gates,1);
});

test('new account genuine 401 within old account debounce is not suppressed',async()=>{
  const h=authHarness(),a=h.start();
  h.requests[0].resolve({status:401});assert.equal(await a,401);
  h.tick(100);h.setAccount('bilibili','B');
  const b=h.start();h.requests[1].resolve({status:401});assert.equal(await b,401);
  assert.equal(h.ctx.S.logged,false);assert.equal(h.resets,2);assert.equal(h.gates,2);
});

const current='20270101.163';
const remote={version:'20270101.164',patch_id:'20270101.164',min_app_version:'20261231.118',max_app_version:'20991231.999',sha256:'a'.repeat(64)};
function updateHarness({audit,quarantine,onCheck,onApply,onProgress,version=current,sharedState}={}) {
  const state=sharedState||new Map(), button={}, el={textContent:''};
  let applies=0,progressCalls=0,clock=100000;
  if(audit)state.set('patchAudit',structuredClone(audit));
  if(quarantine)state.set('patchQuarantine',[...quarantine]);
  const ctx=vm.createContext({
    window:{APP_VERSION:version,PATCH_ID:version},console:quiet,
    Date:{now:()=>++clock},
    store:{get:(k,d)=>state.has(k)?structuredClone(state.get(k)):d,set:(k,v)=>state.set(k,structuredClone(v))},
    localStorage:{length:0,key:()=>null,removeItem:ns},
    $:q=>q==='#updCheck'?button:el,
    api:async path=>path==='/api/update/check'
      ?(onCheck?onCheck():{ok:true,remote})
      :(progressCalls++,onProgress?onProgress():{job:{state:'error',error:'synthetic failure, no write'}}),
    post:async()=>{applies++;return onApply?onApply():{ok:true,started:true}},
    setTimeout:fn=>{queueMicrotask(fn);return 1},clearTimeout:ns,
    requestAnimationFrame:fn=>queueMicrotask(fn),
  });
  vm.runInContext(sourceBetween('function verKey(', 'let toastT;'),ctx);
  vm.runInContext(sourceBetween(" $('#updCheck').onclick=async()=>{", " enhanceSelects($('#main'));"),ctx);
  function boot(nextVersion=version) {
    ctx.window.APP_VERSION=nextVersion;ctx.window.PATCH_ID=nextVersion;
    vm.runInContext(sourceBetween('(function initPatchAudit(){','let toastT;'),ctx);
  }
  return {click:()=>button.onclick(),boot,state,el,
    gate:()=>ctx.patchGate(remote,ctx.window.APP_VERSION,ctx.readPatchQuarantine()),
    get applies(){return applies},get progressCalls(){return progressCalls}};
}

test('download failed without disk write is retryable after three restarts',async()=>{
  const h=updateHarness();await h.click();
  assert.equal(h.state.get('patchAudit').state,'retryable');
  assert.equal(h.state.get('patchAudit').downloadConfirmed,false);
  for(let i=0;i<3;i++)h.boot();
  assert.equal(h.state.get('patchAudit').bootAttempts,0);
  assert.equal(h.gate().ok,true);
});

test('apply refusal and progress transport errors remain retryable',async()=>{
  for(const h of [
    updateHarness({onApply:()=>({ok:false})}),
    updateHarness({onApply:()=>{throw Error('synthetic start timeout')}}),
    updateHarness({onProgress:()=>{throw Error('synthetic polling timeout')}}),
    updateHarness({onProgress:()=>({job:{state:'idle'}})}),
  ]) {
    await h.click();for(let i=0;i<3;i++)h.boot();
    assert.equal(h.state.get('patchAudit').state,'retryable');
    assert.equal(h.gate().ok,true);
  }
});

test('another active host download is not falsely marked as ours',async()=>{
  const h=updateHarness({onApply:()=>({ok:true,started:false})});
  await h.click();
  assert.equal(h.progressCalls,0);
  assert.equal(h.state.get('patchAudit').state,'retryable');
});

test('interrupted and legacy unconfirmed pending audits do not quarantine',()=>{
  for(const oldState of ['pending','downloading']){
    const h=updateHarness({audit:{patch_id:remote.patch_id,from:current,to:remote.version,ts:1,state:oldState,bootAttempts:2}});
    for(let i=0;i<3;i++)h.boot();
    assert.equal(h.state.get('patchAudit').state,'retryable');
    assert.equal(h.state.get('patchAudit').bootAttempts,0);
    assert.equal(h.gate().ok,true);
  }
  const knownQuarantine=updateHarness({quarantine:[remote.patch_id]});
  assert.equal(knownQuarantine.gate().reason,'quarantined','do not clear existing quarantine automatically');
});

test('only actual host done leads to pending; confirmed failed activation still quarantines',async()=>{
  const h=updateHarness({onProgress:()=>({job:{state:'done'}})});
  await h.click();
  assert.equal(h.state.get('patchAudit').state,'pending');
  assert.equal(h.state.get('patchAudit').downloadConfirmed,true);
  h.boot();h.boot();assert.equal(h.gate().ok,true);
  h.boot();assert.equal(h.state.get('patchAudit').state,'not-applied');
  assert.equal(h.gate().reason,'quarantined');
});

test('host done followed by target-version boot preserves existing successful confirmation behavior',async()=>{
  const h=updateHarness({onProgress:()=>({job:{state:'done'}})});
  await h.click();h.boot(remote.version);
  await Promise.resolve();await Promise.resolve();
  assert.equal(h.state.get('patchAudit').state,'confirmed');
  assert.equal(h.state.get('patchAudit').bootAttempts,0);
});

test('duplicate clicks during an active check do not start a second apply',async()=>{
  const check=deferred(),h=updateHarness({onCheck:()=>check.promise});
  const first=h.click(),second=h.click();
  check.resolve({ok:true,remote});await Promise.all([first,second]);
  assert.equal(h.applies,1);
  assert.equal(h.state.get('patchAudit').state,'retryable');
});


test('same-version recheck cannot overwrite a downloaded pending audit or its boot count',async()=>{
  const h=updateHarness({onProgress:()=>({job:{state:'done'}})});
  await h.click();h.boot();const before=structuredClone(h.state.get('patchAudit'));
  await h.click();assert.deepEqual(h.state.get('patchAudit'),before);assert.equal(h.applies,1);
});

test('concurrent page refusal cannot overwrite accepted owner before completion',async()=>{
  const state=new Map(),one=deferred(),two=deferred(),progress=deferred();
  const a=updateHarness({sharedState:state,onApply:()=>one.promise,onProgress:()=>progress.promise});
  const b=updateHarness({sharedState:state,onApply:()=>two.promise});
  const first=a.click(),second=b.click();await flush();
  assert.equal(a.applies,1);assert.equal(b.applies,1);
  one.resolve({ok:true,started:true});await flush();const owner=state.get('patchAudit').attemptId;
  two.resolve({ok:true,started:false});await second;
  assert.equal(state.get('patchAudit').attemptId,owner);
  progress.resolve({job:{state:'done'}});await first;
  assert.equal(state.get('patchAudit').attemptId,owner);assert.equal(state.get('patchAudit').downloadConfirmed,true);
});

test('late refusal after another page completes cannot downgrade pending audit',async()=>{
  const state=new Map(),one=deferred(),two=deferred();
  const a=updateHarness({sharedState:state,onApply:()=>one.promise,onProgress:()=>({job:{state:'done'}})});
  const b=updateHarness({sharedState:state,onApply:()=>two.promise});
  const first=a.click(),second=b.click();await flush();
  one.resolve({ok:true,started:true});await first;
  const before=structuredClone(state.get('patchAudit'));
  two.resolve({ok:true,started:false});await second;
  assert.deepEqual(state.get('patchAudit'),before);
});

test('new page initialization during accepted download does not discard later host done',async()=>{
  const state=new Map(),progress=deferred();
  const a=updateHarness({sharedState:state,onProgress:()=>progress.promise});const first=a.click();await flush();
  assert.equal(state.get('patchAudit').state,'downloading');
  const b=updateHarness({sharedState:state,onApply:()=>({ok:true,started:false})});assert.equal(state.get('patchAudit').state,'retryable');
  await b.click();assert.equal(state.get('patchAudit').downloadResult,'unconfirmed-download');
  progress.resolve({job:{state:'done'}});await first;
  assert.equal(state.get('patchAudit').state,'pending');assert.equal(state.get('patchAudit').downloadConfirmed,true);
});
