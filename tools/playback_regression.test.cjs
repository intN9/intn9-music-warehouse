// Run: node --test tools/playback_regression.test.cjs
// Execute the real hot-update playback engine and queue handlers with deterministic
// media elements and timers. No network, audio output, browser, or UI subprocess.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {test} = require('node:test');
const vm = require('node:vm');
// Git can check out HTML as CRLF on Windows; source markers are defined with LF.
const html = readFileSync(join(__dirname, '..', 'app-index.html'), 'utf8').replace(/\r\n/g, '\n');

function sourceBetween(start, end) {
  const a = html.indexOf(start), b = html.indexOf(end, a + start.length);
  assert.ok(a >= 0 && b > a, 'playback source markers must remain present');
  return html.slice(a, b);
}

class Media {
  constructor() {
    this.src = '';
    this.error = null;
    this.paused = true;
    this.time = 0;
    this.seekWrites = 0;
    this.loads = 0;
    this.plays = [];
    this.events = {};
  }
  get currentTime() { return this.time; }
  set currentTime(v) { this.seekWrites++; this.time = v; }
  addEventListener(name, fn) {(this.events[name] ||= []).push(fn);}
  emit(name) {for (const fn of this.events[name] || []) fn({target: this});}
  getAttribute(name) {return this[name] || null;}
  removeAttribute(name) {this[name] = '';}
  load() {this.loads++; this.time = 0; this.error = null; this.paused = true;}
  pause() {this.paused = true;}
  play() {this.plays.push(this.src); this.paused = false; return Promise.resolve();}
}

const track = (id, plugin = 'netease') => ({id, name: id, plugin});
const url = (t) => '/api/stream?id=' + encodeURIComponent(t.id) + '&br=320000&plugin=' + t.plugin;

function harness() {
  const noop = () => {};
  const S = {queue: [], qi: -1, cur: null, mode: 'seq'};
  const audioEls = [new Media(), new Media()];
  const drawer = {style: {display: 'flex'}, scrollTop: 0, classList: {remove: noop, add: noop}};
  const ann = {style: {display: 'none'}}, close = {};
  let buttons = [], undo = null, clock = 0, nextTimer = 0;
  const timers = new Map();
  const context = vm.createContext({
    S, audioEls, console,
    setTimeout: (cb, ms) => {const id=++nextTimer;timers.set(id,{cb, at:clock+ms});return id;},
    clearTimeout: id => timers.delete(id),
    syncBar: noop, syncNp: noop, loadLyric: noop, preloadNextLyric: noop,
    reportNow: noop, hideMiniBar: noop, syncSeekUI: noop, updateLyric: noop,
    toast: (msg, label, cb) => {undo = cb;},
    songRow: () => '', icon: () => '', bindRows: noop,
    $: sel => ({'#queueDrawer': drawer, '#qClose': close, '#annDrawer': ann}[sel]),
    $$: sel => {buttons = [];return S.queue.map((_, i) => ({appendChild: button => {buttons[i] = button;}}));},
    document: {createElement: () => ({setAttribute: noop})},
    annSeq: 0
  });
  vm.runInContext(
    'let audio=audioEls[0];const otherAudio=()=>audio===audioEls[0]?audioEls[1]:audioEls[0];\n' +
    sourceBetween('let scrobbled=false,lyricLines=', 'function reportNow(){') +
    '\n' + sourceBetween('function renderQueueDrawer(){', '/* ===== 自定义玻璃下拉') +
    '\n globalThis.api={playList,step,renderQueueDrawer,stopAllAudio,active:()=>audio,standby:otherAudio,session:()=>playSeq,advanceSession:()=>{playSeq++}};',
    context
  );
  const {api} = context;
  return {
    S, audioEls, ...api,
    play(tracks) {api.playList(tracks, 0);api.renderQueueDrawer();},
    remove(index) {buttons[index].onclick({stopPropagation: noop});},
    undo() {assert.equal(typeof undo, 'function');undo();},
    end() {const a=api.active();a.paused=true;a.emit('ended');},
    tick(ms) {
      const end = clock + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.at <= end).sort((a,b)=>a[1].at-b[1].at)[0];
        if (!due) break;
        timers.delete(due[0]);clock=due[1].at;due[1].cb();
      }
      clock=end;
    },
    timers
  };
}

test('deleting the next track replaces standby and naturally plays the correct track', () => {
  const h=harness(), [a,b,c]=['A','B','C'].map(id=>track(id));
  h.play([a,b,c]);
  assert.equal(h.standby().src,url(b));const active=h.active();
  h.remove(1);
  assert.deepEqual(Array.from(h.S.queue,t=>t.id),['A','C']);
  assert.equal(h.active(),active);
  assert.equal(h.standby().src,url(c));
  h.end();
  assert.equal(h.S.cur,c);assert.equal(h.active().src,url(c));
  assert.ok(!h.audioEls.some(el=>el.plays.includes(url(b))), 'deleted B must never be played');
});

test('undo restores the next track and replaces the previous standby buffer', () => {
  const h=harness(), [a,b,c]=['A','B','C'].map(id=>track(id));
  h.play([a,b,c]);h.remove(1);assert.equal(h.standby().src,url(c));h.undo();
  assert.deepEqual(Array.from(h.S.queue,t=>t.id),['A','B','C']);
  assert.equal(h.standby().src,url(b));h.end();
  assert.equal(h.S.cur,b);assert.equal(h.active().src,url(b));
});

test('natural end reuses the correct buffer without seek and defers next preload by 120 ms', () => {
  const h=harness(), [a,b,c]=['A','B','C'].map(id=>track(id));h.play([a,b,c]);
  const old=h.active(), standby=h.standby(), oldLoads=old.loads;
  h.end();
  assert.equal(h.active(),standby);assert.equal(h.S.cur,b);assert.equal(standby.seekWrites,0);
  h.tick(119);assert.equal(old.src,url(a));assert.equal(old.loads,oldLoads);
  h.tick(1);assert.equal(h.standby().src,url(c));assert.equal(old.loads,oldLoads+1);
});

test('only offsets greater than 0.01s trigger seek on a reused preload', () => {
  for (const [offset, expected] of [[0,0],[0.01,0],[0.02,1]]) {
    const h=harness();h.play([track('A'),track('B')]);h.standby().time=offset;h.end();
    assert.equal(h.active().seekWrites,expected);
    if (expected) assert.equal(h.active().currentTime,0);
  }
});

test('stale track, platform, session, or source is not played even if the buffer has src', () => {
  for (const invalidate of [
    (h) => h.S.queue[1]=track('C'),
    (h) => h.S.queue[1]=track('B','bilibili'),
    (h) => h.advanceSession(),
    (h) => h.standby().src=url(track('unrelated')),
  ]) {
    const h=harness();h.play([track('A'),track('B')]);const old=h.active(), stale=h.standby();
    invalidate(h);h.end();
    assert.equal(h.active(),old,'load expected track on current element instead of swapping stale standby');
    assert.equal(h.active().src,url(h.S.cur));assert.equal(stale.plays.length,0);
  }
});

test('delayed preload cannot overwrite a rapid manual switch to another session', () => {
  const h=harness(), [a,b,c,d]=['A','B','C','D'].map(id=>track(id));h.play([a,b,c,d]);h.end();
  const staleTimer=[...h.timers.values()][0].cb;h.tick(50);h.step(1);
  assert.equal(h.S.cur,c);assert.equal(h.standby().src,url(d));
  const loads=h.standby().loads;h.tick(1000);staleTimer();
  assert.equal(h.standby().src,url(d));assert.equal(h.standby().loads,loads);
});

test('deleting the last standby track clears it and undo reloads it', () => {
  const h=harness(), a=track('A'), b=track('B');h.play([a,b]);h.remove(1);
  assert.equal(h.standby().getAttribute('src'),null);h.undo();
  assert.equal(h.standby().src,url(b));h.end();assert.equal(h.S.cur,b);
  h.end();assert.equal(h.S.cur,b);assert.equal(h.active().paused,true);
});

test('unrelated queue edits leave the valid preload intact', () => {
  const h=harness();h.play(['A','B','C'].map(id=>track(id)));const n=h.standby().loads;
  h.remove(2);assert.equal(h.standby().loads,n);h.undo();assert.equal(h.standby().loads,n);
});

test('logout/stop cancels a scheduled preload and clears both media elements', () => {
  const h=harness();h.play(['A','B','C'].map(id=>track(id)));h.end();
  const staleTimer=[...h.timers.values()][0].cb;
  // resetUserState increments the playback session, clears queue/current and calls stopAllAudio().
  h.advanceSession();h.S.queue=[];h.S.cur=null;h.S.qi=-1;h.stopAllAudio();
  h.tick(500);staleTimer();
  assert.equal(h.timers.size,0);
  assert.ok(h.audioEls.every(el=>!el.src));
});


// The pointerdown event occurs before click; treat both Apple annotation
// triggers as drawer controls so their click handlers can toggle exactly once.
test('Apple fullscreen corner annotation action is exempt from outside dismissal', () => {
  const annDrawer={style:{display:'block'},contains:()=>false};
  const queueDrawer={style:{display:'none'},contains:()=>false};
  let pointerdown;
  const context=vm.createContext({
    annSeq:10,
    $:sel=>({'#annDrawer':annDrawer,'#queueDrawer':queueDrawer}[sel]),
    document:{
      addEventListener:(event,handler)=>{assert.equal(event,'pointerdown');pointerdown=handler;},
      querySelector:()=>null
    }
  });
  vm.runInContext(sourceBetween("document.addEventListener('pointerdown',e=>{\n for(const id of ['queueDrawer','annDrawer'])",
    "document.addEventListener('contextmenu'"),context);
  const target=id=>({closest:selector=>selector.split(',').includes('#'+id)?{}:null});
  pointerdown({target:target('npAirBtn')});
  assert.equal(annDrawer.style.display,'block','pointerdown must not steal the toggle from click');
  assert.equal(context.annSeq,10,'pointerdown must not cancel an annotation request on its own control');
  pointerdown({target:target('npAnnBtn')});
  assert.equal(annDrawer.style.display,'block','existing annotation toggle remains exempt');
  pointerdown({target:target('outside')});
  assert.equal(annDrawer.style.display,'none','a real outside pointerdown still dismisses the drawer');
  assert.equal(context.annSeq,11);
});
