'use strict';
const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const S = { view: 'notes', note: null, seek: null, course: null, query: '', cfg: null, sys: 'en', board: {}, packs: [], hasKey: false, courses: [], pct: {}, dlErr: {}, copy: null, work: null };

// ---- small helpers -------------------------------------------------------
// Everything shown is set as text, never as HTML: titles and transcripts are not trusted.
function h(tag, props, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'class') e.className = v;
    else if (k in e && k !== 'list') e[k] = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  e.append(...kids.flat(Infinity).filter((x) => x !== null && x !== undefined && x !== false));
  return e;
}
const btn = (label, onclick, cls = '', more = {}) => h('button', { type: 'button', class: 'btn ' + cls, onclick, ...more }, label);
let toastTimer;
function toast(m) {
  $('toast').textContent = m; $('toast').hidden = false;
  clearTimeout(toastTimer); toastTimer = setTimeout(() => { $('toast').hidden = true; }, 7000);
}
async function call(cmd, args) {
  try { return await invoke(cmd, args); } catch (e) { toast(t('failed', String(e))); throw e; }
}
const locale = () => (LANG === 'fr' ? 'fr-CA' : 'en-CA');
const when = (s, long) => new Date(s).toLocaleString(locale(), long ? { dateStyle: 'full', timeStyle: 'short' } : { dateStyle: 'medium', timeStyle: 'short' });
const mins = (s) => (s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.floor(s / 60)} min` : `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}`);
const clock = (s) => [s / 3600, (s % 3600) / 60, s % 60].map((x) => String(Math.floor(x)).padStart(2, '0')).join(':').replace(/^00:/, '');
const size = (b) => (b >= 1e9 ? `${(b / 1e9).toLocaleString(locale(), { maximumFractionDigits: 1 })} ${LANG === 'fr' ? 'Go' : 'GB'}` : b >= 1e6 ? `${Math.round(b / 1e6)} ${LANG === 'fr' ? 'Mo' : 'MB'}` : `${Math.max(1, Math.round(b / 1e3))} ${LANG === 'fr' ? 'Ko' : 'kB'}`);
const pack = (id) => S.packs.find((p) => p.id === id) || { size: 0, installed: false };
const speechReady = () => pack(S.cfg.speech).installed;
const sumReady = () => (S.cfg.summaries === 'local' ? pack('local-ai').installed : S.cfg.summaries !== 'claude' || S.hasKey);
function marked(s) { // \u2 and \u3 surround what matched
  return s.split(/(\u0002[^\u0003]*\u0003)/).map((p) => (p[0] === '\u0002' ? h('mark', {}, p.slice(1, -1)) : p));
}
function dialog(...kids) {
  const d = $('dialog');
  d.replaceChildren(...kids.flat(Infinity).filter(Boolean));
  if (!d.open) d.showModal();
  return d;
}
function ask(title, text, yes, act) {
  const d = dialog(h('h1', {}, title), text && h('p', {}, text),
    h('div', { class: 'row' }, btn(t('cancel'), () => d.close(), '', { autofocus: true }), btn(yes, () => { d.close(); act(); }, 'main')));
}

// ---- navigation ----------------------------------------------------------
async function go(view, note = null, seek = null) {
  S.view = view; S.note = note ?? (view === 'notes' ? S.note : null); S.seek = seek;
  await render();
}
function drawNav(open) {
  const b = S.board;
  const extra = {
    todos: open ? h('span', { class: 'n' }, String(open)) : null,
    recorder: b.recording ? h('span', { class: 'rec', title: t('recording') }) : b.connected && b.battery ? h('span', { class: 'n' }, `${b.battery.pct} %`) : null,
  };
  for (const v of ['notes', 'todos', 'recorder', 'settings']) {
    const e = $('nav-' + v);
    e.replaceChildren(h('span', {}, t(v)), ...(extra[v] ? [extra[v]] : []));
    S.view === v ? e.setAttribute('aria-current', 'page') : e.removeAttribute('aria-current');
  }
}
function drawStatus() {
  const st = $('status');
  const p = S.copy ? [t('copying'), S.copy.done / S.copy.total] : S.work ? [t(S.work.step), S.work.progress] : null;
  st.replaceChildren(...(p ? [p[0], h('progress', { max: 1, ...(p[1] > 0 ? { value: p[1] } : {}) })] : []));
}

let drawing = 0;
async function render() {
  const turn = ++drawing;
  document.documentElement.lang = LANG;
  const [courses, todos] = await Promise.all([call('courses'), call('todos')]);
  if (turn !== drawing) return;
  S.courses = courses;
  drawNav(todos.filter((x) => !x.done).length);
  drawStatus();
  const page = await { notes: notesPage, todos: () => todosPage(todos), recorder: recorderPage, settings: settingsPage }[S.view]();
  if (turn !== drawing) return;
  // Keep the reader's place when the same page is drawn again.
  const key = `${S.view}/${S.note}`;
  const old = [...$('view').querySelectorAll('.page, .items')].map((e) => e.scrollTop);
  const same = $('view').dataset.key === key;
  const focus = document.activeElement?.id;
  const typed = document.activeElement?.tagName === 'INPUT' ? document.activeElement.value : null;
  $('view').dataset.key = key;
  $('view').replaceChildren(...page);
  if (same) $('view').querySelectorAll('.page, .items').forEach((e, i) => { e.scrollTop = old[i] || 0; });
  if (focus && focus !== document.activeElement?.id && $(focus)) {
    $(focus).focus();
    if (typed !== null && $(focus).tagName === 'INPUT' && $(focus).type !== 'checkbox' && $(focus).type !== 'radio') { $(focus).value = typed; }
  }
  if (S.seek !== null) { const at = S.seek; S.seek = null; jump(at, true); }
}

// ---- notes ---------------------------------------------------------------
// ---- player: one per note, kept across redraws so the sound never stops.
// Sound arrives in slices of a few minutes, decoded by Rust, so any length opens at once.
const SLICE = 300;
let player = null;
class Player {
  constructor(n) {
    Object.assign(this, { id: n.id, total: n.duration_s, slice: -1, urls: new Map(), el: new Audio(), want: 0 });
    this.play = btn('', () => (this.el.paused ? this.start() : this.el.pause()), 'main', { id: 'play' });
    this.bar = h('input', { type: 'range', id: 'seek', min: 0, max: Math.max(1, Math.floor(this.total)), step: 1, value: 0, 'aria-label': t('position'), oninput: () => this.go(Number(this.bar.value)) });
    this.time = h('span', { class: 'small time' });
    this.speed = h('select', { id: 'speed', 'aria-label': t('speed'), onchange: () => { this.el.defaultPlaybackRate = this.el.playbackRate = Number(this.speed.value); } },
      [0.75, 1, 1.25, 1.5, 2].map((x) => h('option', { value: String(x), selected: x === 1 }, `${x.toLocaleString(locale())}×`)));
    this.box = h('div', { class: 'player' }, this.play, this.bar, this.time, this.speed);
    for (const e of ['play', 'pause', 'timeupdate', 'loadedmetadata']) this.el.addEventListener(e, () => this.draw());
    this.el.addEventListener('ended', () => { const next = (this.slice + 1) * SLICE; next < this.total ? this.go(next, true) : this.draw(); });
    this.draw();
  }
  get at() { return this.loading || this.slice < 0 ? this.want : this.slice * SLICE + this.el.currentTime; }
  draw() {
    this.play.textContent = this.el.paused && !this.going ? t('play') : t('pause');
    if (document.activeElement !== this.bar || !this.el.paused) this.bar.value = this.at;
    this.time.textContent = `${clock(this.at)} / ${clock(this.total)}`;
    if (!this.el.paused) { follow(this.at); if (this.el.currentTime > SLICE - 30) this.fetch(this.slice + 1); }
  }
  fetch(i) { // current slice and the next one are kept
    if (i * SLICE >= this.total) return null;
    for (const [k, v] of this.urls) if (k !== i && k !== this.slice) { v.then(URL.revokeObjectURL, () => {}); this.urls.delete(k); }
    if (!this.urls.has(i)) this.urls.set(i, invoke('audio', { id: this.id, from: i * SLICE, len: SLICE }).then((b) => URL.createObjectURL(new Blob([b], { type: 'audio/wav' }))));
    return this.urls.get(i);
  }
  start() { this.go(this.at >= this.total - 0.5 ? 0 : this.at, true); }
  async go(at, play = !this.el.paused || this.going) {
    this.want = Math.max(0, Math.min(at, this.total)); this.going = play;
    const i = Math.max(0, Math.min(Math.floor(this.want / SLICE), Math.ceil(this.total / SLICE) - 1));
    try {
      if (i !== this.slice) {
        this.loading = true; this.draw();
        const url = await this.fetch(i);
        if (this.dead || Math.floor(this.want / SLICE) !== i) return; // moved on meanwhile
        this.slice = i; this.el.src = url;
        await new Promise((ok, no) => { this.el.addEventListener('loadedmetadata', ok, { once: true }); this.el.addEventListener('error', () => no(new Error(this.el.error?.message || 'audio')), { once: true }); });
      }
      this.loading = false;
      this.el.currentTime = this.want - i * SLICE;
      if (play && !this.dead) await this.el.play();
    } catch (e) { if (e.name !== 'AbortError') { this.slice = -1; toast(t('failed', String(e.message || e))); } }
    this.loading = this.going = false; this.draw();
  }
  close() { this.dead = true; this.el.pause(); this.el.removeAttribute('src'); this.el.load(); for (const v of this.urls.values()) v.then(URL.revokeObjectURL, () => {}); }
}
function stateOf(n) {
  if (n.error) return [t('error'), 'bad'];
  if (S.work?.id === n.id) return [t(S.work.step)];
  if (n.stage === 'new') return [speechReady() ? t('queued') : t('waitSpeech')];
  if (n.stage === 'transcribed') return [sumReady() ? t('sumQueued') : t('waitSum')];
  return null;
}
async function listItems() {
  if (S.query.trim()) {
    const hits = await call('search', { query: S.query });
    if (!hits.length) return [h('p', { class: 'soft' }, t('nothingFound', S.query.trim()))];
    return hits.map((x) => h('button', { class: 'item', type: 'button', onclick: () => go('notes', x.note_id, x.at) },
      h('b', {}, x.title || when(x.started_at)), h('span', {}, when(x.started_at) + (x.at !== null ? `, ${clock(x.at)}` : '')), h('span', {}, marked(x.snippet))));
  }
  const rows = await call('notes', { course: S.course });
  S.rows = rows;
  return rows.map((n) => {
    const st = stateOf(n);
    return h('button', { class: 'item', type: 'button', 'aria-current': S.note === n.id ? 'true' : null, onclick: () => go('notes', n.id) },
      h('b', {}, n.title || when(n.started_at)), h('span', {}, `${when(n.started_at)}, ${mins(n.duration_s)}`), st && h('span', { class: st[1] || '' }, st[0]));
  });
}
const courseSelect = (id, value, first, onchange) => {
  const s = h('select', { id, 'aria-label': t('course'), onchange: () => (s.value === '+' ? newCourse(onchange) : onchange(s.value ? Number(s.value) : null)) },
    h('option', { value: '' }, first), S.courses.map((c) => h('option', { value: String(c.id) }, c.name)), h('option', { value: '+' }, t('newCourse')));
  s.value = value === null ? '' : String(value);
  return s;
};
function newCourse(then) {
  const name = h('input', { type: 'text', id: 'course-name', maxLength: 80, autofocus: true });
  const save = async (e) => {
    e.preventDefault();
    if (!name.value.trim()) return;
    const id = await call('add_course', { name: name.value });
    d.close(); await then(id); render();
  };
  const d = dialog(h('form', { onsubmit: save }, h('h1', {}, t('newCourse').replace('…', '')), h('label', { htmlFor: 'course-name' }, t('courseName')), name,
    h('div', { class: 'row' }, btn(t('cancel'), () => { d.close(); render(); }), h('button', { class: 'btn main' }, t('create')))));
}
async function notesPage() {
  const items = h('div', { class: 'items' }, await listItems());
  let wait;
  const q = h('input', { type: 'search', id: 'search', placeholder: t('search'), 'aria-label': t('search'), value: S.query,
    oninput: () => { S.query = q.value; clearTimeout(wait); wait = setTimeout(async () => { const l = await listItems(); if (q.value === S.query) items.replaceChildren(...l); }, 150); } });
  const list = h('section', { class: 'list' }, h('div', { class: 'tools' }, q, courseSelect('filter', S.course, t('allCourses'), (c) => { S.course = c; render(); })), items);
  if (S.note !== null) {
    const n = await invoke('note', { id: S.note }).catch(() => null);
    if (n) return [list, await noteView(n)];
    S.note = null;
  }
  const none = !S.query && S.course === null && !(S.rows || []).length;
  return [list, h('div', { class: 'empty' }, h('img', { src: 'logo.png', alt: '' }), h('h1', {}, none ? t('emptyTitle') : t('pickNote')),
    none && h('p', { class: 'soft' }, t('emptyText')), none && h('div', { class: 'row' }, btn(t('addFile'), addFile)))];
}
const addFile = async () => { await call('add_file'); render(); };

function todoRow(x, where) {
  const id = 'todo-' + x.id;
  return h('div', { class: 'todo' + (x.done ? ' done' : '') },
    h('input', { type: 'checkbox', id, checked: x.done, onchange: async (e) => { await call('set_todo', { id: x.id, done: e.target.checked }); render(); } }),
    h('label', { htmlFor: id }, x.text, where && h('div', { class: 'small soft' }, where)),
    h('button', { type: 'button', class: 'x', title: t('remove'), 'aria-label': `${t('remove')}: ${x.text}`, onclick: async () => { await call('delete_todo', { id: x.id }); render(); } }, '✕'));
}
function todoAdd(note) {
  const i = h('input', { type: 'text', id: 'new-todo', placeholder: t('addTodo'), 'aria-label': t('addTodo'), maxLength: 300 });
  return h('form', { class: 'add', onsubmit: async (e) => { e.preventDefault(); const text = i.value.trim(); if (!text) return; i.value = ''; await call('add_todo', { note, text }); render(); } }, i, h('button', { class: 'btn' }, t('add')));
}

function dropPlayer() { player?.close(); player = null; }
function jump(at, scroll) {
  if (!player) return;
  player.go(at, scroll ? undefined : true);
  follow(at);
  if (scroll) document.querySelector('.said[aria-current]')?.scrollIntoView({ block: 'center' });
}
function follow(at) {
  let cur = null;
  for (const e of document.querySelectorAll('.said')) { if (Number(e.dataset.at) <= at + 0.05) cur = e; else break; }
  const was = document.querySelector('.said[aria-current]');
  if (was !== cur) { was?.removeAttribute('aria-current'); cur?.setAttribute('aria-current', 'true'); }
}
async function noteView(n) {
  if (player?.id !== n.id || Math.abs(player.total - n.duration_s) > 1) { dropPlayer(); player = new Player(n); }
  const title = h('textarea', { class: 'title', id: 'title', rows: 1, value: n.title || when(n.started_at), 'aria-label': 'Title', maxLength: 200, spellcheck: false,
    onkeydown: (e) => { if (e.key === 'Enter') { e.preventDefault(); title.blur(); } },
    onchange: async () => { await call('set_title', { id: n.id, title: title.value }); render(); } });
  const fit = () => { title.style.height = '0'; title.style.height = `${title.scrollHeight + 3}px`; };
  title.addEventListener('input', fit); requestAnimationFrame(fit);
  const gaps = n.segments.filter((s) => !s.text).length;
  const st = stateOf(n);
  const redo = (from) => async () => { await call('retry', { id: n.id, from }); render(); };
  return h('article', { class: 'page' },
    title,
    h('div', { class: 'row' }, h('span', { class: 'soft' }, `${when(n.started_at, true)}, ${mins(n.duration_s)}`),
      h('div', {}, courseSelect('course', n.course_id, t('noCourse'), async (c) => { await call('set_course', { id: n.id, course: c }); render(); }))),
    player.box,
    n.error ? h('div', { class: 'warn' }, h('p', {}, t('failed', n.error)), h('p', { class: 'soft small' }, t('willRetry')), btn(t('retry'), redo(null))) : st && h('p', { class: 'soft' }, st[0]),
    n.stage === 'done' && [
      h('h2', {}, t('summary')), h('p', {}, n.summary || t('noSummary')),
      n.made_with && h('p', { class: 'small soft' }, t('madeWith', n.made_with)),
      n.key_points.length > 0 && [h('h2', {}, t('keyPoints')), h('ul', { class: 'points' }, n.key_points.map((p) => h('li', {}, p)))],
      h('h2', {}, t('todos')), n.todos.map((x) => todoRow(x)), todoAdd(n.id)],
    n.segments.length > 0 && [h('h2', {}, t('transcript')), gaps > 0 && h('p', { class: 'warn' }, t('gaps', gaps)),
      n.segments.map((s) => h('button', { type: 'button', class: 'said' + (s.text ? '' : ' gap'), 'data-at': s.start, onclick: () => jump(s.start) }, h('time', {}, clock(s.start)), h('span', {}, s.text || t('gap'))))],
    h('div', { class: 'row foot' },
      n.stage === 'done' && btn(t('openMd'), () => call('open', { what: 'markdown', id: n.id })),
      n.stage === 'done' && S.cfg.summaries !== 'off' && btn(t('redo'), redo('transcribed')),
      n.stage !== 'new' && btn(t('redoAll'), redo('new')),
      btn(t('del'), () => ask(t('delSure'), t('delText'), t('remove'), async () => { dropPlayer(); await call('delete_note', { id: n.id }); S.note = null; render(); }))));
}

// ---- to-dos --------------------------------------------------------------
function todosPage(all) {
  const from = (x) => (x.note_id === null ? t('yours') : h('button', { type: 'button', class: 'btn link', onclick: (e) => { e.preventDefault(); go('notes', x.note_id); } }, `${x.note_title || ''} (${new Date(x.note_date).toLocaleDateString(locale(), { dateStyle: 'medium' })})`));
  const [open, done] = [all.filter((x) => !x.done), all.filter((x) => x.done)];
  return [h('section', { class: 'page' }, h('h1', {}, t('todos')), todoAdd(null),
    open.length ? open.map((x) => todoRow(x, from(x))) : h('p', { class: 'soft' }, h('br'), t('noTodos')),
    done.length > 0 && [h('h2', {}, t('done')), done.map((x) => todoRow(x, from(x)))])];
}

// ---- recorder ------------------------------------------------------------
function recorderPage() {
  const b = S.board;
  const out = [h('h1', {}, t('recorder'))];
  if (!b.connected) {
    out.push(h('div', { class: 'screen', 'aria-hidden': 'true' }, h('div', { class: 'mid' }, t('notConnected'))), h('p', {}, t(b.paired ? 'plugOrNear' : 'plug')),
      b.error && h('p', { class: 'warn' }, t('portProblem', b.error)), h('h2', {}, t('installFw')), h('p', {}, t('noFw')), h('p', {}, h('br')), btn(t('installFw'), () => call('open', { what: 'firmware' })));
  } else {
    out.push(h('div', { class: 'screen' }, h('div', { class: 'top' }, h('span', {}, b.recording ? 'REC' : t('ready')), b.battery && h('span', {}, `${b.battery.pct} %`)), h('div', { class: 'mid' }, b.recording ? t('recording') : t('connected')), h('div', {}, t(b.wireless ? 'overBluetooth' : 'overCable'))),
      b.recording && h('p', {}, t('recNow')),
      b.no_card && h('p', { class: 'warn' }, t('noCard')),
      !b.firmware && h('div', { class: 'warn' }, h('p', {}, t('oldFw')), btn(t('installFw'), () => call('open', { what: 'firmware' }))),
      !b.no_card && h('h2', {}, t('onCard')),
      b.no_card ? null : b.waiting.length ? b.waiting.map((f) => h('div', { class: 'file' }, h('span', {}, fileDate(f.name), h('span', { class: 'soft small' }, `  ${size(f.size)}`)),
        f.imported ? h('span', { class: 'soft' }, t('copied')) : S.copy?.name === f.name ? h('progress', { max: S.copy.total, value: S.copy.done }) : !S.cfg.auto_import && btn(t('copy'), (e) => { e.target.disabled = true; call('import_recording', { name: f.name }); }))) : h('p', { class: 'soft' }, t('cardEmpty')));
  }
  out.push(...bluetooth(b));
  out.push(h('h2', {}, ''), check('auto-import', t('autoImport'), S.cfg.auto_import, (v) => setCfg({ auto_import: v })), h('p', {}, h('br')), btn(t('addFile'), addFile));
  return [h('section', { class: 'page' }, out.flat())];
}
function bluetooth(b) {
  const pair = (label) => btn(t(b.pairing ? 'pairing' : label), async (e) => { e.target.disabled = true; e.target.textContent = t('pairing'); await call('pair_bluetooth'); });
  const out = [h('h2', {}, t('bluetooth'))];
  if (b.wireless) out.push(h('p', {}, t('btOn')), S.copy && h('p', { class: 'soft' }, t('btSlow')));
  else if (b.connected && !b.can_pair) return [...out, h('p', {}, t('btOldFw')), btn(t('installFw'), () => call('open', { what: 'firmware' }))];
  else out.push(h('p', {}, t(b.paired ? 'btPaired' : b.connected ? 'btPair' : 'btPlug')));
  if (b.bluetooth_error) out.push(h('p', { class: 'warn' }, t('btProblem', b.bluetooth_error)));
  const acts = [b.connected && !b.wireless && pair(b.paired ? 'pairAgain' : 'pair'), b.paired && !b.pairing && btn(t('btForget'), () => ask(t('btForgetSure'), t('btForgetText'), t('btForget'), async () => { await call('forget_bluetooth'); render(); }))];
  if (acts.some(Boolean)) out.push(h('div', { class: 'row' }, ...acts));
  return out;
}
const fileDate = (n) => { const m = n.match(/^(\d{4})(\d\d)(\d\d)_(\d\d)(\d\d)(\d\d)/); return m ? when(`${m[1]}-${m[2]}-${m[3]}T${m[4]}:${m[5]}:${m[6]}`) : n; };

// ---- settings ------------------------------------------------------------
async function setCfg(change) {
  const next = { ...S.cfg, ...change };
  await call('set_config', { config: next });
  S.cfg = next; pickLang(); render();
}
const check = (id, label, on, act) => h('label', { class: 'opt' }, h('input', { type: 'checkbox', id, checked: on, onchange: (e) => act(e.target.checked) }), h('div', {}, label));
const radio = (group, value, now, act, extra) => h('div', {}, h('label', { class: 'opt' }, h('input', { type: 'radio', name: group, id: `${group}-${value}`, checked: now === value, onchange: () => act(value) }),
  h('div', {}, h('b', {}, t(value)), h('span', { class: 'small soft' }, t(value + 'T')), extra)));
function packRow(id) {
  const p = pack(id), d = S.pct[id];
  if (p.installed) return h('div', { class: 'pack small' }, t('installed'));
  if (d) return h('div', { class: 'pack' }, h('progress', { id: 'pct-' + id, max: d.total, value: d.done }), h('div', { class: 'row' }, h('span', { class: 'small', id: 'txt-' + id }, `${size(d.done)} / ${size(d.total)}`), btn(t('stop'), (e) => { e.preventDefault(); call('stop_install', { id }); })));
  return h('div', { class: 'pack' }, btn(t('download', size(p.size)), (e) => { e.preventDefault(); install(id); }, 'main'), S.dlErr[id] && h('p', { class: 'bad small' }, t('dlFailed', S.dlErr[id])));
}
async function install(id) { S.dlErr[id] = null; S.pct[id] = { done: 0, total: pack(id).size }; await call('install', { id }); render(); }
function select(id, label, value, options, act) {
  const s = h('select', { id, onchange: () => act(s.value) }, options.map(([v, l]) => h('option', { value: v }, l)));
  s.value = value;
  return h('div', { class: 'field' }, h('label', { htmlFor: id }, label), s);
}
function claudeBox() {
  const i = h('input', { type: 'password', id: 'claude-key', autocomplete: 'off', placeholder: 'sk-ant-…' });
  const put = async (key) => { S.hasKey = await call('set_key', { key }); render(); };
  return h('div', {},
    select('claude-model', t('model'), S.cfg.claude_model, [['claude-haiku-5-5', t('haiku')], ['claude-sonnet-5-6', t('sonnet')], ['claude-opus-5-6', t('opus')]], (v) => setCfg({ claude_model: v })),
    h('p', { class: 'small soft' }, t('priceNote')),
    h('div', { class: 'field' }, h('label', { htmlFor: 'claude-key' }, t('key')),
      S.hasKey ? h('div', { class: 'row' }, h('span', { class: 'small' }, t('keySaved')), btn(t('removeKey'), () => put('')))
        : [h('form', { class: 'add', onsubmit: (e) => { e.preventDefault(); if (i.value.trim()) { const k = i.value; i.value = ''; put(k); } } }, i, h('button', { class: 'btn main' }, t('save'))),
          h('p', { class: 'small soft' }, t('keyHint'), ' ', btn(t('getKey'), () => call('open', { what: 'claude-key' }), 'link'))]));
}
function settingsPage() {
  const c = S.cfg;
  return [h('section', { class: 'page' }, h('h1', {}, t('settings')),
    h('h2', {}, t('speechT')), h('p', { class: 'soft' }, t('speechP')), h('br'),
    ['parakeet', 'whisper'].map((v) => radio('speech', v, c.speech, (x) => setCfg({ speech: x }), c.speech === v && packRow(v))),
    h('h2', {}, t('sumT')),
    ['local', 'claude', 'claude-code', 'off'].map((v) => radio('summaries', v, c.summaries, (x) => setCfg({ summaries: x }), c.summaries === v && v === 'local' && packRow('local-ai'))),
    c.summaries === 'claude' && claudeBox(),
    h('h2', {}, t('langT')),
    select('note-lang', t('noteLang'), c.note_lang, [['auto', t('auto')], ['fr', 'Français'], ['en', 'English']], (v) => setCfg({ note_lang: v })),
    select('ui-lang', t('uiLang'), c.ui_lang, [['', t('system')], ['fr', 'Français'], ['en', 'English']], (v) => setCfg({ ui_lang: v })),
    h('h2', {}, t('folderT')), h('p', { class: 'soft' }, t('folderP')), h('p', {}, h('code', {}, c.notes_dir)),
    h('div', { class: 'row' }, btn(t('open'), () => call('open', { what: 'folder' })), btn(t('change'), async () => { S.cfg = await call('pick_notes_dir'); dropPlayer(); render(); })),
    h('h2', {}, t('coursesT')),
    S.courses.length ? S.courses.map((x) => h('div', { class: 'file' }, h('span', {}, x.name, h('span', { class: 'soft small' }, `  ${x.notes}`)), btn(t('remove'), () => ask(t('delCourse', x.name), null, t('remove'), async () => { await call('delete_course', { id: x.id }); if (S.course === x.id) S.course = null; render(); })))) : h('p', { class: 'soft' }, t('noCourses')),
    h('p', {}, h('br')), btn(t('newCourse'), () => newCourse(async () => {})),
    h('h2', {}, t('about')), h('p', { class: 'small soft' }, `E-paper Notes ${S.version}. `, t('credits')), btn(t('project'), () => call('open', { what: 'project' }), 'link'))];
}

// ---- first run -----------------------------------------------------------
function welcome() {
  let pick = S.cfg.summaries === 'local' ? 'local' : S.cfg.summaries;
  const need = () => (pack('parakeet').installed ? 0 : pack('parakeet').size) + (pick === 'local' && !pack('local-ai').installed ? pack('local-ai').size : 0);
  const label = () => (need() ? t('begin', size(need())) : t('begin0'));
  const finish = (get) => async () => {
    d.close();
    await setCfg({ welcomed: true, summaries: pick });
    if (get) { if (!pack('parakeet').installed) await install('parakeet'); if (pick === 'local' && !pack('local-ai').installed) await install('local-ai'); }
    go(get && pick !== 'claude' ? 'notes' : 'settings');
  };
  const main = btn(label(), finish(true), 'main');
  const d = dialog(h('h1', {}, t('welcome')), h('p', {}, t('welcomeP')), h('p', { class: 'soft small' }, h('br'), t('welcomeC')), h('h2', {}, t('welcomeS')),
    ['local', 'claude', 'off'].map((v) => radio('first', v, pick, (x) => { pick = x; main.textContent = label(); })),
    h('div', { class: 'row' }, btn(t('later'), finish(false)), main));
}

// ---- start ---------------------------------------------------------------
function pickLang() { LANG = S.cfg.ui_lang || S.sys; }
let redraw;
const soon = () => { clearTimeout(redraw); redraw = setTimeout(render, 120); };
// Don't redraw under someone who is typing or choosing; the next change will do it.
const busy = () => $('dialog').open || ['TEXTAREA', 'SELECT'].includes(document.activeElement?.tagName) || (document.activeElement?.type === 'password');
const events = {
  board: (e) => { S.board = e.board; if (!e.board.connected) S.copy = null; if (!busy()) soon(); },
  paired: (e) => { toast(e.error ? t('pairFailed', e.error) : t('pairDone')); soon(); },
  library: () => { if (!busy()) soon(); },
  copying: (e) => { const first = S.copy?.name !== e.name; S.copy = e.done >= e.total ? null : e; drawStatus(); if (first || !S.copy) soon(); },
  working: (e) => { const first = S.work?.id !== e.id || S.work?.step !== e.step; S.work = e; drawStatus(); if (first && !busy()) soon(); },
  idle: () => { S.work = null; drawStatus(); },
  pack: (e) => { S.pct[e.id] = e; const b = $('pct-' + e.id); if (b) { b.value = e.done; $('txt-' + e.id).textContent = `${size(e.done)} / ${size(e.total)}`; } else if (S.view === 'settings' && !busy()) soon(); },
  'pack-done': async (e) => { delete S.pct[e.id]; S.dlErr[e.id] = e.error; if (e.error) toast(t('dlFailed', e.error)); S.packs = await call('packs'); soon(); },
};
(async () => {
  document.querySelectorAll('#nav button').forEach((b) => b.addEventListener('click', () => go(b.dataset.view)));
  await window.__TAURI__.event.listen('app', (e) => events[e.payload.type]?.(e.payload));
  const s = await call('start');
  Object.assign(S, { cfg: s.config, sys: s.system_lang, board: s.board, packs: s.packs, hasKey: s.has_key });
  S.version = await window.__TAURI__.app.getVersion();
  pickLang();
  await render();
  if (!S.cfg.welcomed) welcome();
})();
