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
  const requests=[];
  let resets=0,gates=0,clock=100000;
  const ctx=vm.createContext({
    S:{logged:true,plugin:'netease',uid:'A',name:'Account A',avatar:'A'},
    userGen:0,AbortController,Date:{now:()=>clock},console:quiet,
    setTimeout:()=>1,clearTimeout:ns,
    fetch:()=>{const req=deferred();requests.push(req);return req.promise},
    resetUserState:()=>{resets++;ctx.userGen++},buildNav:ns,
    gateShell:()=>{gates++},stepsHtml:()=>'',toast:ns,
  });
  vm.runInContext(sourceBetween('let authGateAt=', 'async function api(path,opt,'),ctx);
  function setAccount(plugin,uid,advance=true) {
    Object.assign(ctx.S,{logged:true,plugin,uid,name:uid,avatar:uid});
    if(advance)ctx.userGen++;
  }
  function start() {
    return ctx.apiFetch('/synthetic/account-only',{},1000).then(
      value=>value.status,error=>error.code
    );
  }
  return {ctx,requests,setAccount,start,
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

test('same-account re-login has a new generation; old 401 is ignored',async()=>{
  const h=authHarness(),p=h.start();
  h.setAccount('netease','A');
  h.requests[0].resolve({status:401});
  assert.equal(await p,401);assert.equal(h.ctx.S.logged,true);
  assert.equal(h.resets,0);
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
function updateHarness({audit,quarantine,onCheck,onApply,onProgress,version=current}={}) {
  const state=new Map(), button={}, el={textContent:''};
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
  const first=h.click();await h.click();
  check.resolve({ok:true,remote});await first;
  assert.equal(h.applies,1);
  assert.equal(h.state.get('patchAudit').state,'retryable');
});
