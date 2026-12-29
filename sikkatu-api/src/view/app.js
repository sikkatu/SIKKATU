// SPDX-License-Identifier: AGPL-3.0-or-later
// The page of `sikkatu serve` (PR 6.9): the house beside the conversation. It reads what
// `sikkatu-api/src/view.rs` gives and changes nothing in a house itself: only which house is
// looked at, that one is deleted or had back, and what is right in the data of a maker (packs.js)
// it tells the server. What is to be done it says into the conversation, in the words of the
// user, through the program that shows it:
//
//   SikkatuHost.say(text)                      puts the text into the conversation
//   SikkatuHost.open | share(project, path)    shows a file of out/, or hands it on
//   SikkatuHost.save(project, path)            keeps it where the user finds it; '' is all.
//                                              These three give {told}, words for the user
//   SikkatuHost.renew()                        starts the server when it is gone: {key}, or
//                                              none while it is still starting
//   SikkatuHost.cad()                          brings SikkatuCAD to the screen: {told}
//   SikkatuHost.paste()                        what was copied last: {text}
//   SikkatuHost.close()                        puts the page away
//   SikkatuHost.show()                         opens the page a card stands for
//
// Each gives its answer once it is done, or throws what is in the way; the last four are there
// where they make sense. A program that can give no such object but hears the console of the
// page names that in its address (`h=console`): then `say`, `show` and `renew` are lines there,
// `sikkatu:["say","..."]`, that nobody answers, and a new key comes with a new address. In a
// browser by itself the page gives the words to be copied.
'use strict';

// ---------------------------------------------------------------- what the page was given

// After the `#`, which goes to no server: the key `k`; the house `p`, else it is the one the
// conversation is about; the language `l` of the tablet; `c=1` for a card in the conversation.
let given = new URLSearchParams(location.hash.slice(1));
let key = given.get('k') || '';
const inChat = given.get('c') === '1';
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** The way over the console, for a program that hears no more than that. */
const tell = (...what) => (console.log(`sikkatu:${JSON.stringify(what)}`), {});
const byConsole = {
  say: (text) => tell('say', text),
  show: () => tell('show'),
  async renew() {
    const came = new Promise((done) => addEventListener('hashchange', done, { once: true }));
    tell('renew');
    await Promise.race([came, sleep(20000)]);
    return { key };
  },
};
/** The program around the page: it may put another object in this place at any time. */
const host = () => window.SikkatuHost || (given.get('h') === 'console' ? byConsole : undefined);
const FOUNDATION = 'foundation';
const PLOT = 'plot';

let words = null;
/** What is shown: the house as the server tells of it. */
let house = null;
/** While the user begins a new house, the names of those that were there. */
let others = null;
let level = given.has('look') ? (isSheet(given.get('look')) ? SHEETS : SOLID) : '';
/** The variant of the plan that is looked at, instead of the house itself. */
let variant = null;
/** The way to cool the house whose machines are on the plan now: its run, its id, and which of
    its places the first outdoor unit stands in. */
let cooler = null;
let tab = 'brief';
/** The room that was touched, or the side of the plot, which has its number in `edge`. */
let room = null;
/** What was said last waits for the house to change. */
let said = 0;

const byId = (id) => document.getElementById(id);

/** An element with its attributes; `text`, and `on…` for what it does. */
function el(tag, with_ = {}, ...inside) {
  const e = document.createElement(tag);
  for (const [name, value] of Object.entries(with_)) {
    if (name === 'text') e.textContent = value;
    else if (name.startsWith('on')) e.addEventListener(name.slice(2), value);
    else if (value === true) e.setAttribute(name, '');
    else if (value !== false && value != null) e.setAttribute(name, value);
  }
  e.append(...inside.flat().filter((k) => k != null && k !== false));
  return e;
}

const ICONS = {
  down: 'M6 9l6 6 6-6',
  left: 'M15 6l-6 6 6 6',
  right: 'M9 6l6 6-6 6',
  find: 'M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5L21 21',
  more: [5, 12, 19].map((y) => `M11 ${y}a1 1 0 1 0 2 0a1 1 0 1 0-2 0`).join(''),
  bin: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5',
  undo: 'M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3',
  close: 'M6 6l12 12M18 6L6 18',
  clip: 'M20 11l-8.5 8.5a5 5 0 0 1-7-7L13 4a3.5 3.5 0 0 1 5 5l-8.5 8.5a2 2 0 0 1-3-3L14 7',
  dark: 'M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z',
  whole: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5',
  bigger: 'M12 5v14M5 12h14',
  cold: 'M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9M9.5 4.5L12 7l2.5-2.5M9.5 19.5L12 17l2.5 2.5',
  smaller: 'M5 12h14',
  out: 'M7 17L17 7M9 7h8v8',
};

function icon(name) {
  const NS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(NS, 'path');
  path.setAttribute('d', ICONS[name]);
  svg.append(path);
  return svg;
}

const iconButton = (name, label, onclick) =>
  el('button', { class: 'icon', title: label, 'aria-label': label, onclick }, icon(name));

/** `text` with the values put where it names them. */
const fill = (text, values = {}) =>
  text.replace(/\{(\w+)\}/g, (hole, name) => (name in values ? values[name] : hole));

const number = (n, digits = 1) =>
  Number(n).toLocaleString(words.lang, { maximumFractionDigits: digits });

function bytes(n) {
  const [value, unit] = n < 1e6 ? [n / 1e3, 'kilobyte'] : [n / 1e6, 'megabyte'];
  return Math.max(value, 0.1).toLocaleString(words.lang, {
    style: 'unit',
    unit,
    maximumFractionDigits: 1,
  });
}

// ---------------------------------------------------------------- the server

class NoKey extends Error {}

/** A refusal of the server, and what it is called. */
class Refused extends Error {
  constructor({ message, code } = {}, status) {
    super(message || `HTTP ${status}`);
    this.code = code;
  }
}

async function ask(path, more = {}) {
  const headers = { Authorization: `Bearer ${key}`, ...more.headers };
  const answer = await fetch(path, { cache: 'no-store', ...more, headers });
  if (answer.status === 401) throw new NoKey();
  if (!answer.ok) {
    const reply = await answer.json().catch(() => null);
    throw new Refused(reply?.error, answer.status);
  }
  return answer;
}

const at = (...names) => `/${names.map(encodeURIComponent).join('/')}`;

async function readWords(lang) {
  if (words?.lang === lang) return;
  const query = new URLSearchParams({ lang });
  words = await (await fetch(`/view/texts?${query}`)).json();
  document.documentElement.lang = words.lang;
}

/** Whether the page is looked at; a promise that it is again. */
const seen = () =>
  new Promise((done) => {
    const look = () => {
      if (document.hidden) return;
      document.removeEventListener('visibilitychange', look);
      done();
    };
    document.addEventListener('visibilitychange', look);
    look();
  });

/** Stops the waiting for news, to ask anew. */
let waiting = new AbortController();
/** What the server is to be asked for next: the house as this tag names it is here. */
let tag = '';

function askAnew() {
  tag = '';
  waiting.abort();
}

/** Shows the house, and again whenever something in it changes. */
async function follow() {
  // A card is of one house, whichever is talked about.
  const one = given.get('p');
  let failed = 0;
  let renewed = false;
  for (;;) {
    await seen();
    waiting = new AbortController();
    try {
      const path = one ? at('view', 'house', one) : '/view/house';
      // There may be several cards, and a browser holds few connections to one server: a card
      // does not wait for news, it asks now and then.
      const query = new URLSearchParams(tag ? { since: tag, wait: inChat ? 0 : 25 } : {});
      const answer = await ask(`${path}?${query}`, { signal: waiting.signal });
      const now = await answer.json();
      if (failed) news();
      [failed, renewed] = [0, false];
      if (!now.same && !waiting.signal.aborted) {
        tag = now.tag;
        await show(now.house);
      }
      if (inChat) await sleep(4000);
    } catch (e) {
      if (waiting.signal.aborted) continue;
      tag = '';
      if (one && e.code === 'project-not-found') {
        // The user has deleted it, and may have it back.
        failed = 1;
        news(words.delete.gone);
        byId('next')?.replaceChildren();
        await sleep(5000);
        continue;
      }
      failed += 1;
      const noKey = e instanceof NoKey;
      // A server that was started anew has another key, and one that is gone is started: once
      // by itself, afterwards when the user says so.
      if (host() && !renewed && (noKey || failed > 1)) {
        renewed = true;
        await renew();
      } else {
        if (noKey || failed > 1) offline(noKey);
        await sleep(noKey ? 3000 : 1500);
      }
    }
  }
}

/** Whether the host is looking for the server, and what it said was in the way. */
let renewing = false;
let trouble = '';

/** Gets the key of the server from the host, which starts it when it is gone. */
async function renew() {
  if (renewing) return;
  renewing = true;
  trouble = '';
  news(words.starting);
  try {
    let now = '';
    while (!now) {
      now = (await byHost('renew')).key;
      if (!now) await sleep(1000);
    }
    key = now;
  } catch (e) {
    trouble = e.message;
  }
  renewing = false;
  if (trouble) offline();
  else askAnew();
}

function offline(noKey) {
  if (renewing) return;
  if (noKey && !host()) return news(words.no_key);
  const again = () => (host() ? renew() : askAnew());
  const button = el('button', { class: 'also', text: words.again, onclick: again });
  news(trouble || words.offline, button);
}

// ---------------------------------------------------------------- what the host does

/**
 * Whether nobody hears the page any more: Operit ends the scripts of a screen when their plugin
 * is switched off, or another is put in its place, and leaves the screen where it is.
 */
let deaf = false;

class Deaf extends Error {}

/** Has the host do `what`. The page stands still meanwhile, so what it shows is drawn first. */
async function byHost(what, ...more) {
  const drawnOnce = new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
  await Promise.race([drawnOnce, sleep(200)]);
  try {
    return (await host()[what](...more)) || {};
  } catch (e) {
    deaf = /engine (already )?destroyed/i.test(e.message);
    throw deaf ? new Deaf(words.deaf) : e;
  }
}

/** Tells the user that something did not work. */
function failure(e) {
  if (e instanceof Deaf) news();
  else toast(fill(words.failed, { why: e.message }), true);
}

/** What was said waits for the house to change: `since` when, or no more. */
function waits(since) {
  said = since;
  if (!house) return;
  lists();
  next();
}

/** Puts `text` into the conversation, or where the user can take it there; whether it went. */
async function say(text) {
  if (host() && !deaf) {
    waits(Date.now());
    try {
      await byHost('say', text);
    } catch (e) {
      waits(0);
      failure(e);
      return deaf && copy(text);
    }
    toast(words.sent);
    // It may change nothing at all: then the buttons are there again.
    setTimeout(() => Date.now() - said >= 20000 && waits(0), 20500);
    // Where the page covers the conversation, the answer is what is waited for.
    if (host().close && innerWidth > screen.width - 40) byHost('close').catch(failure);
    return true;
  }
  return copy(text);
}

/** Has `text` copied, for the user to put it into the conversation. */
async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = document.body.appendChild(el('textarea'));
    area.value = text;
    area.select();
    document.execCommand('copy');
    area.remove();
  }
  toast(words.copied);
  return true;
}

/** Says `text` of the house that is shown: when there are several, which one it is. */
const sayOf = (text) =>
  say(house && !house.alone ? fill(words.say.of, { text, project: house.name }) : text);

const sayWord = (name, values) => sayOf(fill(words.say[name], values));

/** Does `what` with a file of the project: `open`, `share` or `save`. Its path is that in `out/`,
    or in the project when it is there before the release (`runs/`), or is made for this (`print/`). */
async function withFile(what, path) {
  if (host()) {
    try {
      const { told } = await byHost(what, house.name, path);
      if (told) toast(told);
    } catch (e) {
      failure(e);
    }
    return;
  }
  const files = path ? [path] : house.files.of.map((f) => f.path);
  for (const p of files) {
    try {
      const whole = /^(runs|print)\//.test(p) ? p : `out/${p}`;
      const answer = await ask(at('files', house.name, ...whole.split('/')));
      const url = URL.createObjectURL(await answer.blob());
      el('a', { href: url, download: p.split('/').pop() }).click();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
    } catch (e) {
      failure(e);
    }
  }
}

/** The operation that reads a file, by the ending of its name. */
const READS = {
  pdf: 'geology.read',
  dxf: 'sketch.read',
  kml: 'site.import',
  kmz: 'site.import',
  geojson: 'site.import',
};

/** What is said of the file `name` that is on the server as `blob`: all a model needs for it. */
function ofFile(name, blob) {
  const op = READS[name.split('.').pop().toLowerCase()];
  const known = house && fill(words.say.file_project, { project: house.name });
  const project = known || (others ? words.say.file_new : '');
  const read = fill(op ? words.say.file_by : words.say.file_read, { op });
  return { name, blob, project, read };
}

/** Sends a file of the user to the server and says into the conversation that it is there. */
function attach() {
  // No kinds are named: a view inside an application may look for one kind by all their names.
  const input = el('input', { type: 'file' });
  input.addEventListener('change', async () => {
    const file = input.files[0];
    if (!file) return;
    toast(words.sending);
    try {
      const answer = await ask('/blobs', { method: 'POST', body: file });
      const { blob } = await answer.json();
      await say(fill(words.say.file, ofFile(file.name, blob)));
    } catch (e) {
      failure(e);
    }
  });
  input.click();
}

window.addEventListener('hashchange', () => {
  given = new URLSearchParams(location.hash.slice(1));
  key = given.get('k') || key;
  askAnew();
});

// ---------------------------------------------------------------- the page

let toastEnds = 0;

/** Tells something for a moment, and for a while longer what is wrong or can be done (`button`). */
function toast(text, bad = false, button = null) {
  byId('toast')?.remove();
  const it = el('div', { id: 'toast', class: bad && 'bad', role: 'status' }, text, button);
  document.body.append(it);
  clearTimeout(toastEnds);
  toastEnds = setTimeout(() => it.remove(), bad || button ? 8000 : 3500);
}

/** Draws the page anew with what is `inside`; what is being told stays. */
function draw(look, ...inside) {
  document.body.className = look;
  document.body.replaceChildren(...inside, ...[byId('toast')].filter(Boolean));
}

/** A line over the picture that something is wrong; none takes it away. */
function news(text, ...more) {
  const place = byId('news') || document.body.insertBefore(el('div'), document.body.firstChild);
  place.id = 'news';
  text ||= deaf && words.deaf;
  if (text) {
    place.replaceChildren(el('div', { class: 'news bad' }, el('span', { text }), ...more));
  } else {
    place.replaceChildren(...(house?.jobs || []).map(atWork));
  }
}

/** A call that is being made. */
function atWork(job) {
  const time = () => {
    const s = Math.max(0, Math.round((Date.now() - Date.parse(job.since)) / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  };
  const text = el('span');
  // One that asks a language model much says how far it is.
  const far = job.progress;
  const form = far ? words.far : words.running;
  const tell = () => (text.textContent = fill(form, { what: job.what, time: time(), ...far }));
  tell();
  const ticks = setInterval(() => (text.isConnected ? tell() : clearInterval(ticks)), 1000);
  const stop = el('button', {
    class: 'also',
    text: job.stopping ? words.stopping : words.stop,
    disabled: job.stopping,
    onclick: () => ask(at('jobs', job.job), { method: 'DELETE' }).catch(() => {}),
  });
  return el('div', { class: 'news' }, text, stop);
}

const THEME = 'sikkatu-theme';

function theme(change = false) {
  const root = document.documentElement;
  const dark = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  let now = dark;
  try {
    now = localStorage.getItem(THEME) || dark;
    if (change) {
      now = now === 'dark' ? 'light' : 'dark';
      localStorage.setItem(THEME, now);
    }
  } catch {
    if (change) now = root.dataset.theme === 'dark' ? 'light' : 'dark';
  }
  root.dataset.theme = now;
}

/** Shows `now`, the house as it is. */
async function show(now) {
  // Until the new house is there, the user writes of it.
  if (now && others?.has(now.name)) return;
  leave();
  const before = house;
  house = now;
  if (!house) return start();
  await readWords(house.lang);
  said = 0;
  const other = before?.name !== house.name;
  if (other || !byId('picture')) {
    draw(
      inChat ? 'card' : '',
      el('header', { id: 'top' }),
      el('ol', { id: 'steps' }),
      el('div', { id: 'news' }),
      el('section', { id: 'next' }),
      el('main', { id: 'picture' }),
      el('section', { id: 'lists' }),
    );
    [level, variant, room] = [level === SOLID || level === SHEETS ? level : '', null, null];
    cooler = null;
    asking = false;
    makers.leave();
    pictures.clear();
  }
  const run = house.variants?.run;
  const choosing = house.stage === 'plan' && house.variants?.of.length;
  if (choosing && (!variant || variant.run !== run)) variant = { run, id: house.variants.of[0].id };
  if (variant && (variant.run !== run || (before?.stage === 'plan' && !choosing))) variant = null;
  const ways = house.vrf.ways?.run;
  if (cooler && (cooler.run !== ways || variant)) cooler = null;
  const more = choosing && before?.variants?.run !== run;
  if (other || more || before.stage !== house.stage) tab = more ? 'rooms' : TAB_OF[house.stage];
  // Ways to cool the house that have just come are looked at first.
  if (!other && ways && before.vrf.ways?.run !== ways) tab = 'rooms';
  // The first plan is what is looked at then, no more the plot alone.
  if (!other && !before.storeys.length && house.storeys.length) level = house.storeys[0].id;
  if (level === SHEETS) drawings.now ||= given.get('look');
  else if (inChat && given.has('look')) solid.asked(given.get('look'));
  document.title = house.title || house.name;
  heading();
  steps();
  news();
  next();
  lists();
  await picture(true);
  roomAgain();
  lists();
  await readPictures();
  lists();
}

// The list that says most at a stage.
const TAB_OF = {
  input: 'brief',
  summary: 'brief',
  plan: 'brief',
  edit: 'rooms',
  structure: 'findings',
  analysis: 'analysis',
  design: 'analysis',
  release: 'files',
};

function heading() {
  const name = el(
    'button',
    { class: 'title', 'aria-haspopup': 'dialog', onclick: menu },
    el('b', { text: house.title || house.name }),
    icon('down'),
  );
  const { show: whole } = host() || {};
  const buttons = inChat
    ? [whole && iconButton('whole', words.open, () => byHost('show').catch(failure))]
    : [
        iconButton('bigger', words.new_house, begin),
        iconButton('clip', words.attach, attach),
        iconButton('more', words.menu, menu),
        away(),
      ];
  byId('top').replaceChildren(
    inChat ? el('div', { class: 'title' }, el('b', { text: house.title || house.name })) : name,
    ...buttons.filter(Boolean),
  );
}

/** The button that puts the page away, where that can be done. */
const away = () =>
  host()?.close && iconButton('close', words.close, () => byHost('close').catch(failure));

/** The houses that are there, the one changed last first, and the one that can be had back. */
async function houses() {
  const { result, deleted } = await (await ask('/view/houses')).json();
  const all = result.projects.sort((a, b) => (a.updated_at < b.updated_at ? 1 : -1));
  return { all, deleted };
}

/**
 * Tells the server that the user wants to look at a house (`POST`, `house`), to have it no more
 * (`DELETE`) or to have it back (`POST`, `deleted`); whether it is so now.
 */
async function turn(method, what, name) {
  try {
    await ask(at('view', what, name), { method });
  } catch (e) {
    if (e.code === 'project-busy') toast(words.delete.busy, true);
    else failure(e);
    return false;
  }
  if (method === 'POST' || house?.name === name) {
    leave();
    askAnew();
  }
  return true;
}

/** A line of the menu that does something. */
const line = (sign, text, does) => {
  const once = () => {
    byId('menu')?.remove();
    does();
  };
  return el('button', { class: 'line', onclick: once }, icon(sign), el('span', { text }));
};

/** The one that brings back the house that was deleted last. */
const undo = ({ name, title }) =>
  line('undo', fill(words.delete.back, { title }), async () => {
    byId('toast')?.remove();
    await turn('POST', 'deleted', name);
  });

/** The menu: a new house, those that are there, and how the page looks. */
async function menu() {
  let all;
  let deleted;
  try {
    ({ all, deleted } = await houses());
  } catch (e) {
    return failure(e);
  }
  const close = () => byId('menu')?.remove();
  const one = (p) => {
    const title = p.title || p.name;
    const row = el('div', { class: 'of' });
    const look = () => {
      close();
      turn('POST', 'house', p.name);
    };
    const gone = async () => {
      close();
      if (await turn('DELETE', 'house', p.name)) {
        toast(words.delete.done, false, undo({ name: p.name, title }));
      }
    };
    const plain = () =>
      row.replaceChildren(
        el(
          'button',
          { 'aria-current': p.name === house?.name && 'true', onclick: look },
          el('b', { text: title }),
          el('small', { text: `${p.name} \u00b7 ${when(p.updated_at)}` }),
        ),
        iconButton('bin', `${words.delete.button}: ${title}`, sure),
      );
    const sure = () => {
      const yes = el('button', { class: 'go bad', text: words.delete.button, onclick: gone });
      const no = el('button', { class: 'also', text: words.delete.keep, onclick: plain });
      row.replaceChildren(
        el(
          'div',
          { class: 'sure' },
          el('p', { text: fill(words.delete.sure, { title }) }),
          el('div', { class: 'row' }, yes, no),
        ),
      );
      no.focus();
    };
    plain();
    return row;
  };
  const box = el(
    'div',
    { role: 'dialog', 'aria-label': words.menu },
    line('bigger', words.new_house, begin),
    // What the systems of a house are chosen by is found once there is a plan.
    house?.storeys.length > 0 && line('cold', words.cooling.ask, () => sayWord('cooling')),
    house?.cooling?.fresh && line('cold', words.vrf.ask, () => sayWord('vrf')),
    house?.storeys.length > 0 && line('find', words.packs.find, () => sayWord('makers')),
    all.map(one),
    deleted && undo(deleted),
    line('dark', words.theme, () => theme(true)),
  );
  close();
  const cover = el('div', { id: 'menu', onclick: (e) => e.target === cover && close() }, box);
  document.body.append(cover);
  box.querySelector('button').focus();
}

const when = (ts) =>
  ts
    ? new Date(ts).toLocaleString(words.lang, {
        day: 'numeric',
        month: 'short',
        hour: '2-digit',
        minute: '2-digit',
      })
    : '';

/** How far the house has come. */
function steps() {
  const done = {
    brief: house.brief.confirmed,
    plan: house.storeys.length > 0,
    frame: house.frame,
    analysis: Boolean(house.analysis?.fresh),
    files: Boolean(house.files?.fresh),
  };
  const now = {
    input: 'brief',
    summary: 'brief',
    plan: 'plan',
    edit: 'plan',
    structure: 'frame',
    analysis: 'analysis',
    design: 'analysis',
    release: 'files',
  }[house.stage];
  const step = (name) => {
    const is = [done[name] && 'done', now === name && 'now'].filter(Boolean).join(' ');
    const current = now === name && 'step';
    return el('li', { class: is, 'aria-current': current, text: words.steps[name] });
  };
  byId('steps').replaceChildren(...Object.keys(done).map(step));
}

// ---------------------------------------------------------------- what is to be done now

/** What the last look of the part `next` was made of: while somebody writes in it, the same
    is not made again. */
let nextOf = '';
/** What was answered to the questions so far, by the field. */
let answers = {};
let correcting = false;
/** Whether the user is asked of what the rafters are to be. */
let asking = false;

function next() {
  const place = byId('next');
  const { stage, brief, findings, files, variants } = house;
  const it = came();
  const busy = house.jobs.length > 0 || said > 0;
  const of = JSON.stringify([
    [stage, brief.questions, brief.text, findings.errors, files?.fresh, Boolean(files)],
    [busy, correcting, variant, answers, words.lang, room?.id, it, house.ways, house.linked],
    [house.report, asking, house.frame, house.roof?.fresh, house.roof?.refused],
    [level === PACKS && makers.key(), makers.waits()],
  ]);
  document.body.classList.toggle('asked', makers.asks());
  if (of === nextOf && place.firstChild) return;
  nextOf = of;
  const go = (text, onclick) => el('button', { class: 'go', text, onclick, disabled: busy });
  const also = (text, onclick) => el('button', { class: 'also', text, onclick, disabled: busy });
  const card = (head, ...more) => [el('h2', { text: head }), ...more];
  const row = (...buttons) => el('div', { class: 'row' }, ...buttons);
  // The rafters stand on the frame of the house, and are worked out when the user wants them.
  const missing = house.frame && house.roof && !house.roof.fresh;
  const roof = missing && also(words.roof.tab, () => ((asking = true), next()));
  const shown = () => {
    if (makers.due()) return makers.card({ card, row, go, also });
    if (it) return cameCard({ card, row, go, also });
    if (house.ways && stage === 'plan') return waysCard({ card, go });
    if (makers.waits()) return makers.card({ card, row, go, also });
    if (variant) {
      const { head, button, more } = words.variants;
      return card(
        head,
        chooser(),
        row(
          go(button, () => sayWord('take', variant)),
          also(more, () => sayWord('more')),
          !inChat && cad.button({ show: 'variants' }, words.cad.choose),
        ),
      );
    }
    if (stage === 'input' && brief.questions.length) return card(words.input.head, ...questions(go));
    if (stage === 'input') return card(words.start.head, writer(words.input.button, sayOf));
    if (stage === 'summary') {
      const { head, button, correct, ask: what } = words.summary;
      const say_ = (text) => ((correcting = false), sayWord('correct', { text }));
      if (correcting) return card(what, writer(words.room.button, say_));
      const open = () => ((correcting = true), next(), place.querySelector('textarea').focus());
      return card(head, row(go(button, () => sayWord('confirm')), also(correct, open)));
    }
    if (findings.errors && stage !== 'plan') {
      const { head, button } = words.errors;
      const n = findings.errors;
      // Without boreholes there is no foundation, and only the user can have their report.
      const report = findings.of.some((f) => f.code === 'geology-missing');
      if (report && house.report) {
        const { head: read, text: left, button: reply } = words.report;
        const more = row(go(reply, () => sayWord('report')), also(words.attach, attach));
        return card(read, el('p', { text: left }), more);
      }
      return card(
        fill(head, { n }),
        el('p', { text: findings.of[0].text }),
        report
          ? row(go(words.attach, attach), also(button, () => sayWord('errors')))
          : row(go(button, () => sayWord('errors'))),
      );
    }
    if (asking && roof) return rafterCard({ card, row, go, also });
    const finished = stage === 'analysis' || stage === 'design' || stage === 'release';
    if (finished && files) {
      const { head, button, old, again } = words.release;
      return files.fresh
        ? card(head, row(go(button, () => withFile('save', '')), roof))
        : card(old, row(go(again, () => sayWord('analysis')), roof));
    }
    const { head, button, text } = words[finished ? 'analysis' : stage];
    const name = finished ? 'analysis' : stage;
    return card(head, text && el('p', { text }), row(go(button, () => sayWord(name)), roof));
  };
  place.replaceChildren(...shown().filter(Boolean));
  const picked = place.querySelector('.chooser [aria-pressed="true"]');
  picked?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

/** The questions of the brief with the answers to choose from. */
function questions(go) {
  const asked = house.brief.questions;
  const chosen = () => asked.filter((q) => answers[q.field] !== undefined);
  const chip = (q) => (o, i) => {
    const pick = () => {
      answers = { ...answers, [q.field]: answers[q.field] === i ? undefined : i };
      next();
    };
    const pressed = String(answers[q.field] === i);
    return el('button', { class: 'chip', text: o.label, 'aria-pressed': pressed, onclick: pick });
  };
  const send = () => {
    const lines = chosen().map((q) => `${q.text} — ${q.options[answers[q.field]].label}`);
    answers = {};
    sayOf(lines.join('\n'));
  };
  const button = go(words.input.button, send);
  button.disabled ||= chosen().length === 0;
  const one = (q) =>
    el(
      'div',
      { class: 'ask' },
      el('div', { text: q.text }),
      el('div', { class: 'row' }, q.options.map(chip(q))),
    );
  return [...asked.map(one), el('div', { class: 'row' }, button)];
}

/** A place to write in, with a button that sends it. */
function writer(label, send, { text = '', chips = [] } = {}) {
  const area = el('textarea', { rows: 1, 'aria-label': label });
  area.value = text;
  const button = el('button', { class: 'go', text: label });
  const look = () => (button.disabled = !area.value.trim());
  button.addEventListener('click', async () => {
    button.disabled = true;
    if (await send(area.value.trim())) area.value = '';
    look();
  });
  area.addEventListener('input', look);
  area.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      if (!button.disabled) button.click();
    }
  });
  look();
  const put = (words_) => {
    area.value = words_;
    look();
    area.focus();
    area.setSelectionRange(words_.length, words_.length);
  };
  const chip = (words_) =>
    el('button', { class: 'chip', text: words_.trim(), onclick: () => put(words_) });
  const box = el(
    'div',
    {},
    chips.length > 0 && el('div', { class: 'row' }, chips.map(chip)),
    area,
    el('div', { class: 'row' }, button),
  );
  return Object.assign(box, { put, area });
}

/** The variants by their numbers. */
function chooser() {
  const one = (v, i) =>
    el(
      'button',
      {
        class: 'chip',
        'aria-pressed': String(v.id === variant.id),
        onclick: () => {
          variant = { run: variant.run, id: v.id };
          room = null;
          next();
          lists();
          picture();
        },
      },
      fill(words.variants.name, { n: i + 1 }),
      el('small', { text: fill(words.area, { n: number(v.area_m2) }) }),
    );
  return el('div', { class: 'row chooser' }, house.variants.of.map(one));
}

// ---------------------------------------------------------------- the picture

/** The pictures of what is shown, by their paths. Those of a run never change. */
const pictures = new Map();

const storeysNow = () =>
  variant ? house.variants.of.find((v) => v.id === variant.id).storeys : house.storeys;

/** The names in the path of a picture; `c`: with the air conditioners of a way to cool the house
    that is looked at. */
function pathOf(l, v = variant, c = cooler) {
  if (l === PACKS) {
    const { doc, page } = makers.leaf || {};
    return doc ? at('view', 'page', house.name, makers.now, doc, page) : '';
  }
  if (l === SHEETS) return at('view', 'sheet', house.name, ...drawings.open().path.split('/'));
  if (v) return at('view', 'picture', house.name, v.run, v.id, l);
  if (l === FOUNDATION || l === PLOT) return at('view', 'picture', house.name, l);
  if (c) return at('view', 'picture', house.name, c.run, c.id, c.place, l);
  return at('view', 'picture', house.name, 'storey', l);
}

async function read(path, anew) {
  if (anew || !pictures.has(path)) {
    const svg = await (await ask(path)).text();
    pictures.set(path, svg);
  }
  return pictures.get(path);
}

/** Reads what a touch may ask for next, so that it is there at once. */
async function readPictures() {
  const of = tag;
  const paths = house.storeys.map((s) => pathOf(s.id, null, null));
  if (house.foundation) paths.push(pathOf(FOUNDATION, null));
  if (house.plot) paths.push(pathOf(PLOT, null));
  for (const v of house.stage === 'plan' ? house.variants?.of || [] : []) {
    paths.push(...v.storeys.map((s) => pathOf(s.id, { run: house.variants.run, id: v.id })));
  }
  for (const path of paths) {
    if (of !== tag) return;
    const ofRun = path.includes('/plan-') || path.includes('/mep-');
    await read(path, !ofRun && path !== pathOf(level)).catch(() => {});
  }
}

/** Which picture has the element `id`; none when it is in none of those read. */
function pictureWith(id) {
  const levels = [level, ...storeysNow().map((s) => s.id)];
  if (!variant && house.foundation) levels.push(FOUNDATION);
  return levels.find((l) => pictures.get(pathOf(l))?.includes(`data-id="${id}"`));
}

let drawn = '';

/** Draws the storey that is chosen; `anew` when the house has changed. */
async function picture(anew = false, on = []) {
  const place = byId('picture');
  const levels = storeysNow().map((s) => [s.id, s.name]);
  if (!variant && house.foundation) levels.push([FOUNDATION, words.foundation]);
  if (!variant && house.plot) levels.push([PLOT, words.plot]);
  // A program without the core of SikkatuCAD shows the house there, and a variant nowhere.
  const there = !variant && !inChat;
  if (storeysNow().length && (house.solid || there)) levels.push([SOLID, words.solid.tab]);
  if (!variant && house.sheets) levels.push([SHEETS, words.sheets.tab]);
  if (!variant && !inChat && house.packs.some((p) => !p.broken)) levels.push([PACKS, words.packs.tab]);
  if (!levels.some(([id]) => id === level)) level = levels[0]?.[0] || '';
  const tabs = levels.map(([id, name]) =>
    el('button', {
      role: 'tab',
      'aria-selected': String(id === level),
      text: name,
      onclick: () => {
        level = id;
        if (room && (tab === 'rooms' || room.edge !== undefined || room.part || room.value)) room = null;
        if (id === SHEETS || id === PACKS) tab = 'rooms';
        if (id === PACKS) makers.later = false;
        lists();
        next();
        picture(false, id === PACKS ? makers.marks() : []);
      },
    }),
  );
  if (house.variants?.of.length && house.stage !== 'plan' && !inChat) {
    const turn = () => {
      variant = variant ? null : { run: house.variants.run, id: house.variants.of[0].id };
      room = null;
      next();
      lists();
      picture();
    };
    const pressed = String(Boolean(variant));
    const with_ = { class: 'right', 'aria-pressed': pressed, text: words.variants.tab };
    tabs.push(el('button', { ...with_, onclick: turn }));
  }
  let sheet = byId('sheet');
  if (!sheet) {
    sheet = el('div', { id: 'sheet' });
    const legend = el('div', { class: 'legend', hidden: true });
    const over = el('div', { id: 'over', class: 'over' });
    place.replaceChildren(el('div', { class: 'tabs', role: 'tablist' }), over, legend, sheet);
    moves(sheet);
  }
  if (level === PACKS) {
    try {
      const before = makers.seen;
      await makers.load();
      if (level !== PACKS) return;
      if (before !== makers.seen) on = makers.marks();
    } catch (e) {
      return failure(e);
    }
  }
  (level === PACKS ? makers : drawings).chips(byId('over'));
  place.firstChild.replaceChildren(...tabs);
  place.firstChild.hidden = !tabs.length;
  const now = place.firstChild.querySelector('[aria-selected="true"]');
  now?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  document.body.classList.toggle('bare', !level);
  document.body.classList.toggle('round', level === SOLID && !inChat);
  if (!level) {
    drawn = '';
    return;
  }
  if (level === SOLID) {
    drawn = '';
    place.querySelector('.legend').hidden = true;
    solid.show(sheet);
    return on.length && solid.mark(on);
  }
  const path = pathOf(level);
  let text;
  // A page of a document takes a moment, and never changes but for its marks.
  const wait = level === PACKS && !pictures.has(path) && drawn !== path;
  if (wait) sheet.replaceChildren(el('div', { class: 'none', text: words.packs.loading }));
  try {
    text = await read(path, anew && !variant);
  } catch (e) {
    sheet.replaceChildren(el('div', { class: 'none', text: e.message }));
    return;
  }
  // Another storey may have been chosen while this one came.
  if (path !== pathOf(level)) return;
  const old = sheet.querySelector('svg');
  if (drawn !== path + text || !old) {
    const svg = document.importNode(
      new DOMParser().parseFromString(text, 'image/svg+xml').documentElement,
      true,
    );
    sheet.replaceChildren(svg, zoom());
    const sameSheet = drawn.startsWith(path) && old?.dataset.whole === svg.getAttribute('viewBox');
    svg.dataset.whole = svg.getAttribute('viewBox');
    colours(svg);
    drawings.fit(svg);
    view.of(svg, sameSheet);
    drawn = path + text;
  }
  mark(on.length ? on : room ? [room.id] : [], on.length > 0);
}

/** Colours the piles by how much of what they may carry comes to them. */
function colours(svg) {
  const all = level === FOUNDATION ? house.analysis?.piles || [] : [];
  const piles = all.filter((q) => q.allow_kn > 0);
  const step = (q) => [0.5, 0.8, 1].filter((s) => q.kn > s * q.allow_kn).length + 1;
  for (const q of piles) {
    svg.querySelector(`.pile [data-id="${q.id}"]`)?.classList.add(`u${step(q)}`);
  }
  const most = Math.max(3, ...piles.map(step));
  const texts = ['< 50%', '50–80%', '80–100%', '> 100%'].slice(0, most);
  const legend = byId('picture').querySelector('.legend');
  legend.hidden = !piles.length;
  legend.title = words.piles;
  legend.replaceChildren(...texts.map((text, i) => el('span', { class: `u${i + 1}`, text })));
}

/** Marks the elements `ids` in the picture, and goes to them when asked. */
function mark(ids, go) {
  if (level === SOLID) return solid.mark(ids);
  const svg = byId('sheet').querySelector('svg');
  if (!svg) return;
  svg.querySelectorAll('.on').forEach((e) => e.classList.remove('on'));
  const named = (id) => [`path[data-id="${id}"]`, `[data-part="${id}"]`].join();
  const found = ids.flatMap((id) => [...svg.querySelectorAll(named(CSS.escape(id)))]);
  found.forEach((e) => e.classList.add('on'));
  if (go && found.length) (level === PACKS ? makers : view).to(found);
}

/** The buttons over the picture: fingers need only the last, and once it is not whole. */
function zoom() {
  return el(
    'div',
    { class: 'zoom' },
    iconButton('bigger', words.bigger, () => seenBy().zoom(1 / 1.5)),
    iconButton('smaller', words.smaller, () => seenBy().zoom(1.5)),
    iconButton('whole', words.whole, () => seenBy().whole()),
  );
}

/** What the fingers move: the part of a plan that is seen, or the eye that sees the house. */
const seenBy = () => (level === SOLID ? solid : view);

/** What part of the picture is seen: its `viewBox`, in millimetres of the plan. */
const view = {
  svg: null,
  /** The whole picture, and the part of it. */
  all: null,
  box: null,
  /** `most()` when the place for the picture was of another size. */
  wasMost: 0,

  of(svg, same) {
    this.svg = svg;
    const [x, y, w, h] = svg.getAttribute('viewBox').split(' ').map(Number);
    this.all = { x, y, w, h };
    if (!same || !this.box) this.whole();
    else this.put(this.box);
    this.wasMost = this.most();
  },
  size() {
    const { width, height } = this.svg.parentNode.getBoundingClientRect();
    return [Math.max(width, 1), Math.max(height, 1)];
  },
  /** How many millimetres are in a dot when all is seen. */
  most() {
    const [w, h] = this.size();
    return Math.max(this.all.w / w, this.all.h / h);
  },
  whole() {
    const { x, y, w, h } = this.all;
    this.put({ x: x + w / 2, y: y + h / 2, mm: this.most() });
  },
  /** Shows what is around the point `x`, `y`, a dot being `mm`. */
  put({ x, y, mm }) {
    const most = this.most();
    mm = Math.min(Math.max(mm, most / 14), most);
    const [w, h] = this.size().map((n) => n * mm);
    const within = (at_, size, from, whole) => {
      const half = Math.min(size, whole) / 2;
      return Math.min(Math.max(at_, from + half), from + whole - half);
    };
    x = within(x, w, this.all.x, this.all.w);
    y = within(y, h, this.all.y, this.all.h);
    this.box = { x, y, mm };
    this.svg.setAttribute('viewBox', [x - w / 2, y - h / 2, w, h].map(Math.round).join(' '));
    // Of a sheet of drawings: how many dots a millimetre of the paper has.
    this.svg.style.setProperty('--dots', (100 / mm).toFixed(3));
    this.svg.parentNode.classList.toggle('part', mm < most * 0.99);
  },
  /** Makes a dot `by` times as many millimetres, the point under `at_` staying there. */
  zoom(by, at_) {
    const [w, h] = this.size();
    const [px, py] = at_ || [w / 2, h / 2];
    const { x, y, mm } = this.box;
    const now = Math.min(Math.max(mm * by, this.most() / 14), this.most());
    const move = (p, size) => (p - size / 2) * (mm - now);
    this.put({ x: x + move(px, w), y: y + move(py, h), mm: now });
  },
  move(dx, dy) {
    const { x, y, mm } = this.box;
    this.put({ x: x - dx * mm, y: y - dy * mm, mm });
  },
  carry(dx, dy) {
    this.move(dx, dy);
  },
  hold() {},
  /** Goes to the elements `found`. */
  to(found) {
    const boxes = found.map((e) => e.getBBox());
    const least = (of) => Math.min(...boxes.map(of));
    const most = (of) => Math.max(...boxes.map(of));
    const [x0, y0] = [least((b) => b.x), least((b) => b.y)];
    const [x1, y1] = [most((b) => b.x + b.width), most((b) => b.y + b.height)];
    const [w, h] = this.size();
    const mm = Math.max((x1 - x0 + 4000) / w, (y1 - y0 + 4000) / h);
    this.put({ x: (x0 + x1) / 2, y: (y0 + y1) / 2, mm });
  },
};

/** Lets fingers and a mouse move the picture, and touch a room. */
function moves(sheet) {
  const fingers = new Map();
  let from = null;
  let last = 0;
  const place = (e) => {
    const { left, top: top_ } = sheet.getBoundingClientRect();
    return [e.clientX - left, e.clientY - top_];
  };
  const middle = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const apart = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  const drawnNow = () =>
    level === SOLID ? solid.eye : sheet.querySelector('svg') && view.svg?.isConnected;
  sheet.addEventListener('pointerdown', (e) => {
    if (e.target.closest('button') || !drawnNow()) return;
    fingers.set(e.pointerId, place(e));
    sheet.setPointerCapture(e.pointerId);
    from = fingers.size === 1 ? { at: place(e), on: e.target, moved: false } : null;
  });
  sheet.addEventListener('pointermove', (e) => {
    const was = fingers.get(e.pointerId);
    if (!was || !drawnNow()) return;
    const now = place(e);
    if (fingers.size === 1) {
      if (from && !from.moved && apart(from.at, now) < 8) return;
      if (from) from.moved = true;
      seenBy().hold(true);
      seenBy().move(now[0] - was[0], now[1] - was[1]);
    } else {
      const [, other] = [...fingers].find(([id]) => id !== e.pointerId);
      const [a, b] = [middle(was, other), middle(now, other)];
      seenBy().hold(true);
      seenBy().carry(b[0] - a[0], b[1] - a[1]);
      seenBy().zoom(apart(was, other) / Math.max(apart(now, other), 1), b);
    }
    fingers.set(e.pointerId, now);
  });
  const up = (e) => {
    if (!fingers.delete(e.pointerId)) return;
    if (!fingers.size) seenBy().hold(false);
    if (e.type !== 'pointerup' || !from || from.moved) return;
    // Two touches of one place make it bigger, or show the whole again.
    const twice = e.timeStamp - last < 300;
    last = twice ? 0 : e.timeStamp;
    if (level === SOLID) return twice ? solid.whole() : solid.touch(from.at).catch(failure);
    clearTimeout(drawings.soon);
    if (level === SHEETS && !twice) {
      // A word may lead to another sheet: nobody wants that who touches twice.
      const { at: here } = from;
      drawings.soon = setTimeout(() => level === SHEETS && drawings.touch(here), 300);
      return;
    }
    if (twice) {
      const whole = view.box.mm < view.most() * 0.99;
      return whole ? view.whole() : view.zoom(1 / 2.5, from.at);
    }
    const thin = level === FOUNDATION || level === PLOT;
    touch(thin ? thinAt(from.at) : from.on.closest?.('[data-id]'));
  };
  sheet.addEventListener('pointerup', up);
  sheet.addEventListener('pointercancel', up);
  sheet.addEventListener(
    'wheel',
    (e) => {
      if (!drawnNow()) return;
      e.preventDefault();
      seenBy().zoom(Math.exp(e.deltaY / 400), place(e));
    },
    { passive: false },
  );
  new ResizeObserver(() => {
    if (level === SOLID || !drawnNow()) return;
    const whole = view.box.mm >= view.wasMost * 0.99;
    if (whole) view.whole();
    else view.put(view.box);
    view.wasMost = view.most();
  }).observe(sheet);
}

/** The pile or the side of the plot a finger means at the point `at_`: it may miss them. */
function thinAt(at_) {
  const [w, h] = view.size();
  const { x, y, mm } = view.box;
  const [px, py] = [x + (at_[0] - w / 2) * mm, y + (at_[1] - h / 2) * mm];
  // From the point to the nearest place of the line from `a` to `b`.
  const far = (a, b) => {
    const [dx, dy] = [b.x - a.x, b.y - a.y];
    const along = ((px - a.x) * dx + (py - a.y) * dy) / (dx * dx + dy * dy || 1);
    const t = Math.min(1, Math.max(0, along));
    return Math.hypot(a.x + t * dx - px, a.y + t * dy - py);
  };
  let nearest = null;
  let least = 28 * mm;
  const look = (e, a, b) => {
    const now = far(a, b);
    if (now < least) [nearest, least] = [e, now];
  };
  for (const e of view.svg.querySelectorAll('.pile [data-id]')) {
    const b = e.getBBox();
    const middle = { x: b.x + b.width / 2, y: b.y + b.height / 2 };
    look(e, middle, middle);
  }
  for (const e of view.svg.querySelectorAll('.sides [data-id]')) {
    look(e, e.getPointAtLength(0), e.getPointAtLength(e.getTotalLength()));
  }
  return nearest;
}

/** An element of the picture under a finger. */
function touch(e) {
  if (!e) return;
  const { id, name, area, w, d } = e.dataset;
  if (level === PACKS) return makers.touch(id);
  if (level === FOUNDATION) {
    const q = house.analysis?.piles.find((x) => x.id === id);
    if (!q || !(q.allow_kn > 0)) return;
    const tonnes = (kn) => number(kn / 9.80665);
    toast(fill(words.pile, { id, n: tonnes(q.kn), most: tonnes(q.allow_kn) }));
    return mark([id]);
  }
  const machine = !variant && !cooler && house.vrf.has?.each[id];
  if (machine) {
    toast(machine);
    return mark([id]);
  }
  const thing = house.things.find((t) => t.id === id);
  if (thing) {
    toast(heavy(thing));
    return mark([id]);
  }
  if (inChat) return;
  if (level === PLOT) return chosen({ id, edge: Number(id.split('-')[1]), level });
  // A wall or a door is too thin for a finger: the room beside it is meant.
  if (name === undefined) return;
  const swap = words.room.words[2];
  const writing = byId('lists').querySelector('.room textarea');
  if (room && writing && writing.value.endsWith(swap) && room.id !== id) {
    writing.closest('.room').writer.put(`${writing.value}«${name}» (${id})`);
    return;
  }
  chosen({ id, name, area, w, d, level });
}

/** What was touched is what the lists are about now. */
function chosen(what) {
  room = what;
  lists();
  next();
  mark([what.id]);
}

/** What a heavy thing of the user is and what it weighs. */
function heavy({ name, kg, kg_m2: over }) {
  const n = number(kg ?? over ?? 0, 0);
  return fill(kg === undefined ? words.thing_over : words.thing, { name, n });
}

/** A side of the plot in words: how long it is and where it looks. */
function sideText({ length_m: long, faces }) {
  const n = number(long, 2);
  return faces ? fill(words.side, { n, to: words.faces[faces] }) : fill(words.length, { n });
}

// ---------------------------------------------------------------- the lists

let listOf = '';

function lists() {
  const place = byId('lists');
  if (room) return ofRoom(place);
  const { errors, warnings } = house.findings;
  const counted = {
    findings: errors + warnings + house.notes.length,
    files: house.files?.of.length,
  };
  const { sheets: drawn, plot, roof } = words;
  const own = {
    [PLOT]: !variant && plot,
    [SHEETS]: drawn.tab,
    [SOLID]: solid.isRoof() && roof.tab,
    [PACKS]: words.packs.tab,
  };
  const buttons = Object.keys(LISTS).map((name) =>
    el(
      'button',
      {
        role: 'tab',
        'aria-selected': String(name === tab),
        onclick: () => ((tab = name), lists()),
      },
      (name === 'rooms' && own[level]) || words.tabs[name],
      counted[name] > 0 &&
        el('i', { class: name === 'findings' && errors > 0 && 'bad', text: counted[name] }),
    ),
  );
  const read_ = [pictures.size, pictures.get(pathOf(level))?.length];
  const what = (tab === 'rooms' && own[level]) || tab;
  const seen_ = [level, drawings.now, level === PACKS && makers.key()];
  const of = JSON.stringify([what, house, seen_, variant, words.lang, said > 0, read_]);
  if (of === listOf && place.querySelector('.list')) return;
  const same = listOf && JSON.parse(listOf)[0] === what;
  const down = (same && place.querySelector('.list')?.scrollTop) || 0;
  listOf = of;
  const list = el('div', { class: 'list', role: 'tabpanel' }, LISTS[tab]());
  const row = el('div', { class: 'tabs', role: 'tablist' }, buttons);
  const across = place.querySelector('.tabs')?.scrollLeft || 0;
  place.replaceChildren(row, list);
  row.scrollLeft = across;
  list.scrollTop = down;
  list.querySelector('.on')?.scrollIntoView({ block: 'nearest' });
  row.querySelector('[aria-selected="true"]').scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

const none = (text) => [el('div', { class: 'none', text })];

/** Whoever touches it sees `ids` on the picture: on a plan, else in the house as a whole; first
    there when they were seen there (`whole`). */
function showing(ids, whole = false) {
  const inHouse = ids?.length && house.solid && !variant && house.storeys.length;
  const id = whole && inHouse ? undefined : (ids || []).find(pictureWith);
  if (!id && !inHouse) return null;
  const go = () => {
    level = id ? pictureWith(id) : SOLID;
    if (!id && ids.some(rafter) && house.roof.fresh) solid.turnTo(ROOF);
    room = null;
    picture(false, ids);
  };
  return el('button', { class: 'also', text: id ? words.show : words.solid.show, onclick: go });
}

const LISTS = {
  brief: () => [el('div', { class: 'text', text: house.brief.text })],

  rooms() {
    if (level === PLOT && !variant) return sides();
    if (level === SHEETS) return drawings.list();
    if (level === PACKS) return makers.list();
    if (level === SOLID && solid.isRoof()) return drawings.members();
    const storey = storeysNow().find((s) => s.id === level) || storeysNow()[0];
    if (!storey) return none(words.no_plan);
    const text = pictures.get(pathOf(storey.id)) || '';
    const doc = new DOMParser().parseFromString(text, 'image/svg+xml');
    const rooms = [...doc.querySelectorAll('.rooms path')];
    const cools = (!variant && house.cooling?.fresh && house.cooling.rooms) || {};
    const size = ({ area, id }) =>
      [
        fill(words.area, { n: number(area) }),
        cools[id] && fill(words.cooling.kw, { n: number(cools[id]) }),
      ]
        .filter(Boolean)
        .join(' \u00b7 ');
    const one = (e) => {
      const go = async () => {
        if (level !== storey.id) {
          level = storey.id;
          await picture();
        }
        touch(e);
      };
      return el(
        'button',
        { class: 'two', onclick: go },
        el('span', { text: e.dataset.name }),
        el('span', { text: size(e.dataset) }),
      );
    };
    const chosen = variant && house.variants.of.find((v) => v.id === variant.id);
    const all = variant ? null : house.area_m2;
    const sum = el(
      'div',
      { class: 'two' },
      el('b', { text: storey.name }),
      el('span', { text: fill(words.area, { n: number(storey.area_m2) }) }),
    );
    const why = chosen && el('div', { text: chosen.explain });
    const own = [sum, ...rooms.map(one), all && total(all), ...(variant ? [] : cold())];
    const choice = variant ? [] : coolers();
    // What waits for the user's choice goes first.
    return house.vrf.ways && !house.vrf.has && !variant ? [...choice, ...own] : [why, ...own, ...choice];
  },

  findings() {
    const { of } = house.findings;
    if (!of.length && !house.notes.length) return none(words.no_findings);
    const found = of.map((f) =>
      el(
        'div',
        { class: f.severity },
        el('b', { text: words.severity[f.severity] }),
        ' ',
        f.text,
        f.hint && el('small', { text: f.hint }),
        el(
          'div',
          { class: 'row' },
          el('button', {
            class: 'also',
            text: words.discuss,
            disabled: said > 0,
            onclick: () => sayWord('finding', { code: f.code, text: f.said }),
          }),
          showing(f.ids),
        ),
      ),
    );
    return [...noteLines(), ...found];
  },

  analysis() {
    const { analysis, loads: { house_t: mass, fresh } } = house;
    const lines = [];
    if (mass && fresh) lines.push(el('div', { text: fill(words.mass, { n: number(mass) }) }));
    for (const t of house.things) {
      const more = t.id && showing([t.id]);
      const where = t.room?.name && el('small', { text: t.room.name });
      lines.push(el('div', { text: heavy(t) }, where, more && el('div', { class: 'row' }, more)));
    }
    for (const s of analysis?.said || []) {
      const shows = s.on && showing([s.on]);
      const more = shows && el('div', { class: 'row' }, shows);
      lines.push(el('div', { class: s.bad && 'error' }, s.bad ? el('b', { text: s.text }) : s.text, more));
    }
    if (!analysis) lines.push(...none(words.no_analysis));
    for (const text of analysis?.notes || []) lines.push(el('div', {}, el('small', { text })));
    return lines;
  },

  changes() {
    if (!house.changes.length) return none(words.no_changes);
    return house.changes.map((c) =>
      el(
        'div',
        {},
        el('div', { class: 'two' }, el('span', { text: c.what }), el('span', { text: when(c.ts) })),
        el('small', { text: [words.actor[c.actor] || c.actor, c.why].filter(Boolean).join(': ') }),
        c.back &&
          el(
            'div',
            { class: 'row' },
            el('button', {
              class: 'also',
              text: words.back,
              disabled: said > 0,
              onclick: () => sayWord('back', c),
            }),
          ),
      ),
    );
  },

  files() {
    if (!house.files?.of.length) return none(words.no_files);
    const kind = (path) => {
      if (path.endsWith('.loads.json')) return 'loads';
      if (path.endsWith('.results.json')) return 'results';
      const end = path.split('.').pop();
      return end in words.kinds ? end : 'other';
    };
    const button = (what, path) =>
      el('button', { class: 'also', text: words[what], onclick: () => withFile(what, path) });
    const sheet = (path) => house.sheets?.of.find((s) => s.path === path);
    const name = (path) => sheet(path)?.title || words.kinds[kind(path)];
    const one = ({ path, bytes: size }) =>
      el(
        'div',
        {},
        el('div', { class: 'two' }, el('span', { text: name(path) }), el('span', { text: bytes(size) })),
        el('small', { text: path }),
        el(
          'div',
          { class: 'row' },
          host() && button('open', path),
          host() && button('share', path),
          button('save', path),
        ),
      );
    const old = !house.files.fresh && el('div', { class: 'warning' }, el('b', { text: words.release.old }));
    return [old, ...house.files.of.map(one)];
  },
};

/** The sides of the plot, one after another as its papers have them. */
function sides() {
  const { plot } = house;
  const one = (side) => {
    const go = () => chosen({ id: `edge-${side.edge}`, edge: side.edge, level: PLOT });
    const road = plot.road === side.edge ? words.is_road : '';
    const [is, more] = [sideText(side), road].map((text) => el('span', { text }));
    return el('button', { class: 'two', onclick: go }, is, more);
  };
  const area = `${fill(words.area, { n: number(plot.area_m2) })} \u00b7 ${plot.area}`;
  const sum = el('div', { class: 'two' }, el('b', { text: words.whole_plot }), el('b', { text: area }));
  return [...plot.sides.map(one), sum];
}

function total(area) {
  const text = fill(words.area, { n: number(area) });
  return el('div', { class: 'two' }, el('b', { text: words.whole_house }), el('b', { text }));
}

/** How much cooling the house needs, and what is told of it; of a house as it was before only
    that. */
function cold() {
  const { cooling } = house;
  if (!cooling) return [];
  const { whole, kw, old, again } = words.cooling;
  if (!cooling.fresh) {
    const ask_ = () => sayWord('cooling');
    const button = el('button', { class: 'also', text: again, disabled: said > 0, onclick: ask_ });
    return [el('div', {}, old, el('div', { class: 'row' }, button))];
  }
  const text = fill(kw, { n: number(cooling.kw) });
  const sum = el('div', { class: 'two' }, el('b', { text: whole }), el('b', { text }));
  return [sum, ...cooling.text.map((line_) => el('div', { text: line_ }))];
}

/** The ways to cool the house one may choose from, and the air conditioners it has. */
function coolers() {
  const { vrf: { ways, has }, cooling } = house;
  const w = words.vrf;
  const small = (text) => el('small', { text });
  const saying = (look, text, name, values) =>
    el('button', { class: look, text, disabled: said > 0, onclick: () => sayWord(name, values) });
  const more = (text, all) =>
    all.length > 0 &&
    el('details', {}, el('summary', {}, el('span', { text })), all.map((line_) => el('small', { text: line_ })));
  const way = (c) => {
    const shown = cooler?.id === c.id;
    const look = (place) => {
      cooler = place > 0 ? { run: ways.run, id: c.id, place } : null;
      lists();
      picture();
    };
    const pressed = {
      class: 'also',
      'aria-pressed': String(shown),
      text: w.show,
      onclick: () => look(shown ? 0 : 1),
    };
    // Where the outdoor unit goes is seen on the plan, so it is chosen there too.
    const spots = Array.from({ length: c.places }, (_, i) => i + 1).map((n) =>
      el('button', { class: 'chip', 'aria-pressed': String(cooler?.place === n), text: String(n), onclick: () => look(n) }),
    );
    const place = (shown && cooler.place) || 1;
    const taken = { ...c, run: ways.run, where: c.places > 1 ? fill(w.where, { n: place }) : '' };
    const against = c.notes.filter((n) => n.warns);
    const rest = c.notes.filter((n) => !n.warns).map((n) => n.text);
    return el(
      'div',
      { class: 'cools' },
      el('b', { text: c.title }),
      c.lines.map(small),
      against.map((n) => el('small', { class: 'warns', text: n.text })),
      more(w.rooms, [...c.rooms, ...rest]),
      shown && spots.length > 1 && el('div', { class: 'row spots' }, small(w.place), spots),
      el('div', { class: 'row' }, saying('go', w.take, 'vrf_take', taken), el('button', pressed)),
    );
  };
  const out = [];
  if (has) {
    const old = !has.fresh && el('small', { class: 'warns', text: w.old });
    out.push(el('div', { class: 'cools' }, el('b', { text: w.has }), has.lines.map(small), old, more(w.rooms, has.rooms)));
  }
  if (ways) {
    const head = el('div', { class: 'cools' }, el('b', { text: w.ways }), ways.by.map(small));
    out.push(head, ...ways.candidates.map(way), more(w.refused, ways.refused));
  } else if (cooling?.fresh) {
    const ask_ = saying(has ? 'also' : 'go', has ? w.again : w.ask, 'vrf');
    out.push(el('div', {}, !has && small(w.none), el('div', { class: 'row' }, ask_)));
  }
  return out;
}

/** The room that was touched, as it is in the house now; none when it is there no more. */
function roomAgain() {
  if (!room || variant) return;
  // What somebody writes about a part of the house stays while he does.
  if (room.part && byId('lists').querySelector('.room textarea')?.value) return;
  if (room.value) return level === PACKS && lists();
  if (room.edge !== undefined || room.part) {
    // Its number may be of another side now.
    room = null;
    byId('lists').replaceChildren();
    return next();
  }
  const svg = room.level === level && byId('sheet').querySelector('svg');
  const now = svg && svg.querySelector(`.rooms [data-id="${room.id}"]`);
  const { name, area, w, d } = now ? now.dataset : {};
  const same = name === room.name && area === room.area && w === room.w && d === room.d;
  if (same || (now && byId('lists').querySelector('.room textarea')?.value)) return;
  room = now ? { ...room, name, area, w, d } : null;
  byId('lists').replaceChildren();
  next();
}

/** The room that was touched: what it is, and a place to say what is to change in it. Of a side
    of the plot, whether the road is there. */
function ofRoom(place) {
  if (place.querySelector('.room')?.dataset.id === room.id) return;
  listOf = '';
  if (room.value) return makers.ofValue(place);
  const storey = storeysNow().find((s) => s.id === room.level);
  const side = house.plot?.sides.find((s) => s.edge === room.edge);
  const isRoad = side && house.plot.road === side.edge;
  const metres = (mm) => number(mm / 1000, 2);
  const { part } = room;
  const member = part && rafter(room.id);
  const cool = !variant && house.cooling?.fresh && house.cooling.rooms[room.id];
  const sizeOfRoom = () => [
    fill(words.area, { n: number(room.area) }),
    room.w && fill(words.room.size, { w: metres(room.w), d: metres(room.d) }),
    storey?.name,
    cool && fill(words.cooling.room, { n: number(cool) }),
  ];
  const size = side
    ? [sideText(side), isRoad && words.is_road]
    : part
      ? partLines(part)
      : sizeOfRoom();
  const name_ = side ? words.plot : part ? partHead(part) : room.name;
  const close = () => {
    room = null;
    lists();
    next();
    mark([]);
  };
  const send = (text) => {
    const { name, id } = room;
    close();
    if (part) return sayWord('part', { what: partName(part), id, text });
    return sayWord('room', { level: storey?.name || '', name, id, text });
  };
  const box = el(
    'div',
    { class: 'room', 'data-id': room.id },
    el(
      'header',
      {},
      el(
        'div',
        {},
        el('b', { text: name_ }),
        el('small', { text: size.filter(Boolean).join(' · ') }),
      ),
      iconButton('close', words.close, close),
    ),
  );
  if (side && !isRoad) {
    const here = () => {
      close();
      sayWord('road', { side: sideText(side), edge: side.edge });
    };
    const button = el('button', { class: 'go', text: words.road, onclick: here });
    box.append(el('div', { class: 'row' }, button));
  }
  if (member) box.append(drawings.ways(member));
  // A variant is only looked at: it is changed once it is the plan.
  if (!variant && !side) {
    box.writer = writer(words.room.button, send, { chips: part ? [] : words.room.words });
    box.writer.area.placeholder = words.room.ask;
    box.append(box.writer);
  }
  place.replaceChildren(box);
}

// ---------------------------------------------------------------- a page with no house yet

/** The page for one more house; the others are there meanwhile. */
async function begin() {
  try {
    others = new Set((await houses()).all.map((p) => p.name));
  } catch (e) {
    return failure(e);
  }
  const { words: own } = house?.brief || {};
  house = null;
  start(own);
}

/** The page for a new house is over. */
function leave() {
  if (others) document.body.className = '';
  others = null;
}

/** Where a house begins: with the words of the user, which may be his `own` of the last one. */
function start(own) {
  if (document.body.className === 'start' && !others) return;
  const { head, text, examples, before } = words.start;
  const send = (told) => (others ? say(fill(words.say.begin, { text: told })) : say(told));
  const write = writer(words.room.button, send);
  const example = (t, more) =>
    el('button', { class: 'example', onclick: () => write.put(t) }, more, el('span', { text: t }));
  const file = el('button', { class: 'also', text: words.attach, onclick: attach });
  write.lastChild.append(file);
  const back = () => {
    leave();
    askAnew();
  };
  const place = el(
    'div',
    { id: 'start' },
    away(),
    others?.size > 0 && line('left', words.start.back, back),
    el('h1', { text: head }),
    el('p', { text }),
    own && example(own, el('small', { text: before })),
    examples.map((t) => example(t)),
    write,
  );
  draw('start', el('div', { id: 'news' }), place);
  news();
  if (key) houses().then(({ deleted }) => deleted && place.append(undo(deleted)), () => {});
}

theme();
readWords(given.get('l') || navigator.language || 'en').then(
  () => {
    if (key || host()) return follow();
    news(words.no_key);
  },
  () => location.reload(),
);
