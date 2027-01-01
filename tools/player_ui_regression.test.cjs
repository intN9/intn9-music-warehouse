// Run: node --test tools/player_ui_regression.test.cjs
// Execute the real row-identity helper and fullscreen lifecycle with deterministic
// DOM state/timers. No network, audio, or UI subprocess.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');
const {test} = require('node:test');
const vm = require('node:vm');

const html = readFileSync(join(__dirname, '..', 'app-index.html'), 'utf8').replace(/\r\n/g, '\n');

function sourceBetween(start, end) {
  const a = html.indexOf(start), b = html.indexOf(end, a + start.length);
  assert.ok(a >= 0 && b > a, 'source markers must remain present');
  return html.slice(a, b);
}

test('playing row identity includes platform and queue position; missing plugin means NetEase', () => {
  const netease = {id: '123', name: 'Fixture', plugin: 'netease'};
  const local = {id: 123, name: 'Fixture'};
  const bili = {id: '123', name: 'Fixture', plugin: 'bilibili'};
  const S = {cur: netease, qi: 0};
  const context = vm.createContext({S});
  vm.runInContext(sourceBetween('function isCurrentRow(', 'function songRow('), context);
  assert.equal(context.isCurrentRow(local, 0, 'que'), true);
  assert.equal(context.isCurrentRow(bili, 1, 'que'), false);
  assert.equal(context.isCurrentRow(netease, 2, 'npq'), false);
  assert.equal(context.isCurrentRow(local, 9, 'srch'), true);
  assert.equal(context.isCurrentRow(bili, 9, 'srch'), false);
  S.cur = bili; S.qi = 1;
  assert.equal(context.isCurrentRow(netease, 0, 'npq'), false);
  assert.equal(context.isCurrentRow(bili, 1, 'npq'), true);
  assert.equal(context.isCurrentRow({...bili}, 2, 'npq'), false);
  S.cur = null;
  assert.equal(context.isCurrentRow(bili, 1, 'npq'), false);
});

function fullscreen() {
  function classes() {
    const set = new Set();
    return {add: (...items) => items.forEach(i => set.add(i)),
            remove: (...items) => items.forEach(i => set.delete(i)), contains: i => set.has(i)};
  }
  const np = {style: {display: 'none'}, classList: classes(), dataset: {mode: 'lyrics'}};
  const body = {classList: classes()};
  const S = {cur: {id: 'A'}};
  let next = 0, clock = 0, reduced = false;
  const timers = new Map();
  const context = vm.createContext({
    $: selector => {assert.equal(selector, '#np'); return np;},
    S, document: {body}, hideMiniBar() {}, syncBar() {}, stopScope() {}, syncNp() {},
    matchMedia: () => ({matches: reduced}), requestAnimationFrame: cb => cb(),
    setTimeout: (cb, ms) => {const id = ++next; timers.set(id, {cb, at: clock + ms}); return id;},
    clearTimeout: id => timers.delete(id),
  });
  vm.runInContext(sourceBetween('let npCloseTimer=', 'function fitNpCover('), context);
  const tick = ms => {
    const end = clock + ms;
    for (;;) {
      const due = [...timers.entries()].filter(([,t])=>t.at<=end).sort((a,b)=>a[1].at-b[1].at)[0];
      if (!due) break;
      timers.delete(due[0]);clock=due[1].at;due[1].cb();
    }
    clock = end;
  };
  return {
    open: () => context.openNp(), close: instant => context.closeNp(instant),
    tick, np, timers,
    reduce: value => reduced = value,
    isOpen: () => body.classList.contains('np-open')
  };
}

test('duplicate closes create only one timer; reopening cannot be hidden by an older close', () => {
  const h = fullscreen();
  h.open();h.close();h.tick(160);h.close();h.tick(100);
  assert.equal(h.np.style.display, 'none');
  assert.equal(h.isOpen(), false);
  h.open();h.tick(300);
  assert.equal(h.np.style.display, 'block');
  assert.equal(h.isOpen(), true);
  h.close();h.tick(260);
  assert.equal(h.np.style.display, 'none');
  assert.equal(h.isOpen(), false);
});

test('reopening during an animation cancels its timer; instant and reduced-motion closes cancel too', () => {
  const h = fullscreen();
  h.open();h.close();h.tick(125);h.open();h.tick(260);
  assert.equal(h.np.style.display, 'block');
  assert.ok(!h.np.classList.contains('np-closing'));
  h.close();h.tick(125);h.close(true);
  assert.equal(h.np.style.display, 'none');
  h.open();h.tick(260);
  assert.equal(h.np.style.display, 'block');
  h.close();h.reduce(true);h.close();
  assert.equal(h.np.style.display, 'none');
  h.open();h.tick(260);
  assert.equal(h.np.style.display, 'block');
});
