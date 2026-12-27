// SPDX-License-Identifier: AGPL-3.0-or-later
// The house in three dimensions, and SikkatuCAD, the application that shows it from all sides
// (PR 6.10). A server that carries the core of SikkatuCAD draws the house from where the user
// looks, so quickly that a finger turns it (`sikkatu-ops/src/solid.rs`); nothing of it is
// counted here but the place of the eye. The other part of the file links SikkatuCAD, opens the
// house there, and takes what has come from there. It is read before `app.js`, whose names it
// uses.
'use strict';

const SOLID = 'solid';

const degrees = (n) => (n * Math.PI) / 180;

/** The house in three dimensions. */
const solid = {
  /** How it is looked at: the name of the look, and the storey for the look into one. */
  look: { look: 'house' },
  /** What stands out in it. */
  ids: [],
  /** The point that is looked at, and from where: the direction, how far, how wide; and the
      house it is of. */
  eye: null,
  of: '',
  /** The size of the picture that is seen now, and its canvas. */
  canvas: null,
  moving: false,
  busy: false,
  again: false,
  /** How many dots a picture has for each of the page while it is turned: as many as this device
      draws while a finger moves. */
  fine: 1,

  /** The looks the house has. */
  looks() {
    const { solid: w } = words;
    const into = storeysNow().map((s) => ({ look: 'house', storey: s.id, text: s.name }));
    if (variant) return [{ look: 'house', text: w.outside }, ...into];
    if (house.roof?.fresh) into.push({ ...ROOF, text: words.roof.tab });
    const { house_t: mass, fresh } = house.loads;
    const loads = mass && fresh ? ['way', house.foundation && 'piles'].filter(Boolean) : [];
    const results = house.analysis?.fresh ? ['used', 'sag'] : [];
    const more = [...loads, ...results].map((look) => ({ look, text: w[look] }));
    return [{ look: 'house', text: w.outside }, ...into, ...more];
  },

  same: (a, b) => a.look === b.look && a.storey === b.storey,

  /** Whether one looks at the rafters. */
  isRoof() {
    return this.look.look === ROOF.look;
  },

  /** What a card in the conversation was asked to show. */
  asked(name) {
    const found = this.looks().find((l) => l.look === name && !l.storey);
    if (found && !this.eye) this.look = found;
  },

  /** Puts itself into the place `sheet`, or goes on there after the house has changed. */
  show(sheet) {
    // Another house, or another variant of it, is looked at from its own side.
    const of = [house.name, variant?.run, variant?.id].join();
    if (this.of !== of) [this.of, this.eye, this.ids] = [of, null, []];
    const looks = this.looks();
    if (!looks.some((l) => this.same(l, this.look))) this.turnTo(looks[0]);
    if (!sheet.querySelector('.solid')) {
      this.canvas = el('canvas', { 'aria-label': words.solid.tab });
      const there = !inChat && !variant;
      const looks_ = el('div', { class: 'looks', role: 'tablist' });
      const show = () => ({ show: this.isRoof() ? ROOF.look : 'house' });
      const row = el('div', { class: 'over' }, looks_, there && cad.button(show, 'SikkatuCAD', 'out'));
      const only = [el('p', { text: words.cad.only }), there && cad.button({ show: 'house' })];
      const legend = el('div', { class: 'legend', hidden: true });
      const box = house.solid
        ? [row, legend, this.canvas, zoom()]
        : el('div', { class: 'none' }, el('div', {}, only));
      sheet.replaceChildren(el('div', { class: 'solid part' }, box));
      new ResizeObserver(() => this.draw()).observe(sheet.firstChild);
    }
    const chip = (l) =>
      el('button', {
        class: 'chip',
        role: 'tab',
        text: l.text,
        'aria-selected': String(this.same(l, this.look)),
        'aria-pressed': String(this.same(l, this.look)),
        onclick: () => {
          this.turnTo(l);
          if (room?.part) room = null;
          if (this.isRoof()) tab = 'rooms';
          lists();
          this.show(sheet);
        },
      });
    const row = sheet.querySelector('.looks');
    const across = row?.scrollLeft;
    row?.replaceChildren(...looks.map(chip));
    if (row) row.scrollLeft = across;
    const now = row?.querySelector('[aria-selected="true"]');
    now?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    this.draw();
  },

  /** Another look: into a storey one looks from higher up, on the rafters too, and what is loaded
      has its piles, so each begins with a place of its own. */
  turnTo(look) {
    const place = (l) => (l.look === 'house' ? l.storey || l.look : l.look === ROOF.look ? l.look : '');
    if (place(look) !== place(this.look)) this.eye = null;
    this.look = look;
    this.mark([]);
  },

  mark(ids) {
    const same = ids.join() === this.ids.join();
    this.ids = ids;
    if (!same && this.canvas?.isConnected) this.draw();
  },

  /** Where the eye is, metres of the model. */
  place() {
    const [out] = this.ways();
    return this.eye.target.map((t, i) => t + out[i] * this.eye.far);
  },

  /** What is asked of the server for the picture of the size `size`. */
  query(size) {
    const { look, storey } = this.look;
    const query = new URLSearchParams({ look, size: size.join() });
    if (storey) query.set('storey', storey);
    if (this.ids.length) query.set('ids', this.ids.join());
    if (this.moving) query.set('plain', '1');
    if (variant) query.set('variant', `${variant.run}.${variant.id}`);
    if (this.eye) {
      const near = (list) => list.map((n) => n.toFixed(3)).join();
      query.set('eye', near(this.place()));
      query.set('target', near(this.eye.target));
      query.set('fov', this.eye.fov);
    }
    return query;
  },

  /** How many dots the picture has: fewer while it is turned. The core writes in small letters
      on a picture of less than 900 dots, which nobody could read on a fine screen. */
  size() {
    const { width, height } = this.canvas.getBoundingClientRect();
    const still = Math.max(width * Math.min(devicePixelRatio || 1, 2), 900);
    const wide = this.moving ? width * this.fine : Math.min(still, 1800);
    const dots = wide / Math.max(width, 1);
    return [width, height].map((n) => Math.max(64, Math.round(n * dots)));
  },

  /** Draws it from where the eye is now. While one picture is on its way the next one waits,
      and only the last of those is asked for. */
  async draw() {
    this.again = true;
    if (this.busy) return;
    this.busy = true;
    while (this.again && this.canvas?.isConnected) {
      this.again = false;
      try {
        await this.frame();
      } catch (e) {
        this.canvas.getContext('2d').clearRect(0, 0, this.canvas.width, this.canvas.height);
        failure(e);
      }
    }
    this.busy = false;
  },

  async frame() {
    const { canvas } = this;
    const began = performance.now();
    // How large the house is nobody knows yet: a small picture tells it.
    const size = this.eye ? this.size() : [64, 64];
    const answer = await ask(`${at('view', SOLID, house.name)}?${this.query(size)}`);
    const seen_ = JSON.parse(answer.headers.get('Sikkatu-Camera'));
    if (!this.moving) this.steps(seen_.legend);
    if (!this.eye) {
      this.from(seen_);
      this.again = true;
      return;
    }
    const picture = await createImageBitmap(await answer.blob());
    if (canvas !== this.canvas) return;
    [canvas.width, canvas.height] = size;
    canvas.getContext('2d').drawImage(picture, 0, 0);
    picture.close();
    if (!this.moving) return;
    // Some twenty five pictures a second look like one that moves.
    const by = Math.sqrt(40 / Math.max(performance.now() - began, 1));
    this.fine = Math.min(1, Math.max(0.5, this.fine * by));
  },

  /** What the colours of the rafters say: each step from how much of the strength to how much. */
  steps(all) {
    const legend = this.canvas.parentNode.querySelector('.legend');
    legend.hidden = !all;
    const step = ([color, from, to]) => {
      const text = from == null ? `< ${to}` : to == null ? `> ${from}` : `${from}–${to}`;
      const one = el('span', { text });
      one.style.setProperty('--c', color);
      return one;
    };
    if (all) legend.replaceChildren(el('b', { text: words.roof.legend }), ...all.map(step));
  },

  /** Begins to look from the side the server did, from where the whole of `box` is seen: the
      least and the greatest x, y and z of the house. */
  from({ eye, target, fov, box }) {
    const to = eye.map((n, i) => n - target[i]);
    const back = (n) => (n * 180) / Math.PI;
    const rise = back(Math.asin(to[2] / Math.hypot(...to)));
    this.eye = { target, turn: back(Math.atan2(to[0], to[1])), rise, far: 1, fov };
    const [out, right, up] = this.ways();
    const { clientWidth: w, clientHeight: h } = this.canvas;
    const high = Math.tan(degrees(fov) / 2) * 0.92;
    const along = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const corner = (i) => [0, 1, 2].map((k) => box[(i >> k) & 1 ? k + 3 : k] - target[k]);
    const needs = (c) =>
      along(c, out) + Math.max(Math.abs(along(c, right)) / ((high * w) / h), Math.abs(along(c, up)) / high);
    this.eye.far = Math.max(...[...Array(8).keys()].map((i) => needs(corner(i))));
    this.eye.whole = this.eye.far;
  },

  /** From the house to the eye, to the right and upwards: each a metre long. */
  ways() {
    const [a, e] = [degrees(this.eye.turn), degrees(this.eye.rise)];
    const [sa, ca, se, ce] = [Math.sin(a), Math.cos(a), Math.sin(e), Math.cos(e)];
    return [
      [sa * ce, ca * ce, se],
      [-ca, sa, 0],
      [-sa * se, -ca * se, ce],
    ];
  },

  // What the fingers do (`moves` of `app.js` calls them as those of the plan).

  /** A finger turns the house. */
  move(dx, dy) {
    if (!this.eye) return;
    this.eye.turn += dx * 0.4;
    this.eye.rise = Math.min(89, Math.max(-12, this.eye.rise + dy * 0.3));
    this.draw();
  },

  /** Two fingers take it along. */
  carry(dx, dy) {
    if (!this.eye) return;
    const { far, fov } = this.eye;
    const [, right, up] = this.ways();
    const dot = (2 * far * Math.tan(degrees(fov) / 2)) / this.canvas.clientHeight;
    this.eye.target = this.eye.target.map((t, i) => t + (up[i] * dy - right[i] * dx) * dot);
    this.draw();
  },

  zoom(by) {
    if (!this.eye) return;
    const { whole } = this.eye;
    this.eye.far = Math.min(whole * 2, Math.max(whole / 12, this.eye.far * by));
    this.draw();
  },

  whole() {
    this.eye = null;
    this.draw();
  },

  /** The fingers are there, or have gone: then it is drawn as well as it can be. */
  hold(moving) {
    if (this.moving === moving) return;
    this.moving = moving;
    if (!moving) this.draw();
  },

  /** What a finger touches at the point `at_` of the sheet. */
  async touch([x, y]) {
    const { width, height, left, top: top_ } = this.canvas.getBoundingClientRect();
    const sheet = byId('sheet').getBoundingClientRect();
    const size = [width, height].map(Math.round);
    const [px, py] = [x + sheet.left - left, y + sheet.top - top_];
    if (!this.eye || px < 0 || py < 0 || px >= width || py >= height) return;
    const query = this.query(size);
    query.set('at', [px, py].map(Math.round).join());
    const it = await (await ask(`${at('view', 'touch', house.name)}?${query}`)).json();
    if (!it?.id) return this.mark([]);
    if (it.room) return chosen({ id: it.id, name: it.room, area: it.area_m2, level: this.look.storey });
    chosen({ id: it.id, part: it, level: SOLID });
  },
};

/** What is known of a part of the house that was touched, in lines. */
function partLines(it) {
  if (rafter(it.id)) return drawings.lines(rafter(it.id));
  const { part } = words;
  const tonnes = (kn) => number(kn / 9.80665);
  const lines = [it.said, it.axes && fill(part.axes, { axes: it.axes })];
  if (it.kn) lines.push(fill(it.gives ? part.gives : part.carries, { n: tonnes(it.kn) }));
  for (const c of it.checks || []) {
    const [n, most] = [c.value, c.limit].map((v) => (c.unit === 'kN' ? tonnes(v) : number(v)));
    lines.push(fill(part.check, { name: c.name, n, most, unit: words.solid.units[c.unit] || c.unit }));
  }
  return lines.filter(Boolean);
}

/** What it is called: a heavy thing of the user by his own word for it. */
const thingOf = (it) => house.things.find((t) => t.id === it.id);
const partName = (it) =>
  thingOf(it)?.name || rafter(it.id)?.name || words.part[it.class] || words.part.other;
const partHead = (it) => (thingOf(it) ? heavy(thingOf(it)) : `${partName(it)} ${it.id}`);

// ---------------------------------------------------------------- SikkatuCAD

/** SikkatuCAD, the application of this device that shows the house from all sides. */
const cad = {
  /** The button that shows `what` there, or what that gives once it is pressed. */
  button(what, text = words.cad.open, sign) {
    const wanted = () => this.open(typeof what === 'function' ? what() : what);
    const with_ = { class: 'also', title: words.cad.open, onclick: wanted };
    return el('button', with_, text, sign && icon(sign));
  },

  /** Has it show `what`: the fields of `out.publish`. */
  async open(what) {
    if (!house.linked) return this.link(() => this.open(what));
    toast(words.cad.opening);
    // The server waits for it to come to the screen: this page may stand still by then.
    const path = `${at('cad', 'show', house.name)}?wait=20`;
    const asked = ask(path, { method: 'POST', body: JSON.stringify(what) });
    try {
      const [answer] = await Promise.all([asked, this.start()]);
      const { shown, how, findings: [trouble] = [] } = await answer.json();
      // It has another token by now: then it is linked anew.
      const { reason } = trouble?.data || {};
      if (reason === 'token' || reason === 'read-only') this.link(() => this.open(what));
      if (trouble) return toast(trouble.message, true);
      toast(shown ? words.cad.shown : how);
    } catch (e) {
      failure(e);
    }
  },

  /** Brings it to the screen, when the program around the page can. */
  async start() {
    const { told } = host()?.cad ? await byHost('cad') : {};
    if (told) toast(told);
  },

  /** Shows how to link it, and goes on with `then` once it is linked. */
  link(then) {
    const { link: w } = words.cad;
    const close = () => byId('menu')?.remove();
    const field = el('input', { type: 'text', autocomplete: 'off', placeholder: w.field, 'aria-label': w.field });
    const trouble = el('p', { class: 'bad', hidden: true });
    const say_ = (text) => {
      trouble.textContent = text;
      trouble.hidden = !text;
    };
    const take = async (text) => {
      // Whatever was copied with it: the token is 64 digits and letters, and a port is after
      // the address.
      const token = text.match(/\b[0-9a-f]{64}\b/i)?.[0];
      const port = Number(text.match(/127\.0\.0\.1:(\d+)/)?.[1]) || undefined;
      if (!token) return say_(w.none);
      say_('');
      try {
        const answer = await ask('/cad', { method: 'PUT', body: JSON.stringify({ token, port }) });
        const { linked, told } = await answer.json();
        if (!linked) return say_(told);
      } catch (e) {
        return say_(e.message);
      }
      close();
      house.linked = true;
      toast(w.done);
      then();
    };
    const paste = async () => {
      try {
        const { text } = host()?.paste
          ? await byHost('paste')
          : { text: await navigator.clipboard.readText() };
        await take(text || '');
      } catch {
        field.focus();
        say_(deaf ? words.deaf : w.none);
      }
    };
    field.addEventListener('input', () => field.value.trim().length >= 64 && take(field.value));
    const start = () => this.start().catch((e) => say_(e.message));
    const box = el(
      'div',
      { class: 'link', role: 'dialog', 'aria-label': w.head },
      el('header', {}, el('b', { text: w.head }), iconButton('close', words.close, close)),
      el('ol', {}, w.steps.map((text) => el('li', { text }))),
      field,
      trouble,
      el(
        'div',
        { class: 'row' },
        host()?.cad && el('button', { class: 'also', text: w.start, onclick: start }),
        el('button', { class: 'go', text: w.paste, onclick: paste }),
      ),
    );
    const menu = el('div', { id: 'menu', onclick: (e) => e.target === menu && close() }, box);
    document.body.append(menu);
  },
};

/** What the user has put aside for now, by its hash. */
const aside = new Set();

/** What the user has changed in the house in SikkatuCAD, as an agent understands it: the calls
    that do the same here, `arch.move_wall {"id":"wal-2","offset_mm":500}`, and what none does. */
function editsText() {
  const { changes, repeat } = house.edits;
  const { edited, edited_more: more } = words.say;
  const call = ({ op, args }) => `${op} ${JSON.stringify(args)}`;
  const change = ({ action, id, params }) =>
    [action, id, JSON.stringify(params)].filter(Boolean).join(' ');
  const left = changes.filter((c) => !c.op);
  return [
    repeat.length && fill(edited, { list: repeat.map(call).join('; ') }),
    left.length && fill(more, { list: left.map(change).join('; ') }),
  ]
    .filter(Boolean)
    .join(' ');
}

/** What the user made in SikkatuCAD and nobody has read: a sketch, his answer to the variants, or
    what he has changed in the house. */
function came() {
  const text = editsText();
  const edits = text && { what: 'edited', sha256: text, text };
  return [...house.unread, edits].find((u) => u && !aside.has(u.sha256));
}

/** What has come from SikkatuCAD, as the thing to do now. */
function cameCard({ card, row, go, also }) {
  const it = came();
  const { head, button } = words.cad[it.what];
  const later = () => (aside.add(it.sha256), next());
  return card(
    head,
    row(
      go(button, () => (it.text ? sayOf(it.text) : sayWord(it.what, it))),
      also(words.cad.later, later),
    ),
  );
}

/** The changes that were checked after the plan was refused: each is said by a touch. */
function waysCard({ card, go }) {
  const way = (text) => {
    const b = go(text, () => sayWord('way', { text: text.replace(/[.\u3002]$/, '') }));
    b.className = 'chip way';
    return b;
  };
  return card(words.ways.head, ...house.ways.map(way));
}

/** The notes the user wrote on the house in SikkatuCAD, for the list of the findings. */
function noteLines() {
  return house.notes.map((n) => {
    const ids = n.ids.length ? ` (${n.ids.join(', ')})` : '';
    const text = n.text || '';
    const more = [
      el('button', {
        class: 'also',
        text: words.discuss,
        disabled: said > 0 || !text,
        onclick: () => sayWord('note', { ids, text, note: n.note }),
      }),
      showing(n.ids, true),
    ];
    return el(
      'div',
      { class: 'note' },
      el('b', { text: words.your_note }),
      ' ',
      text,
      el('div', { class: 'row' }, more),
    );
  });
}
