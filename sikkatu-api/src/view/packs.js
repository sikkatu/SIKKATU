// SPDX-License-Identifier: AGPL-3.0-or-later
// The data of the makers of equipment (PR 8.3): what the program has read in their documents,
// beside the page it has read it on. The user says what is right where that is in doubt, looks at
// whatever else he likes, and confirms the whole; no agent can (`sikkatu-api/src/packs.rs`). It
// is read before `app.js`, whose names it uses.
'use strict';

const PACKS = 'packs';

const makers = {
  /** The pack that is open: its name, all it says, and what the house said of it then. */
  now: '',
  pack: null,
  seen: '',
  /** The page of a document that is looked at: `{doc, page}`. */
  leaf: null,
  /** What is settled now, which of the readings of it is looked at, and whether the user writes
      it himself. */
  at: '',
  pick: 0,
  writing: false,
  /** The record the user is about to take out. */
  dropping: '',
  /** Whether the user wants to look at them later. */
  later: false,
  /** The parts and the records that are unfolded in the list. */
  unfolded: new Set(),

  /** Another house is shown. */
  leave() {
    [this.now, this.pack, this.seen, this.leaf, this.at] = ['', null, '', null, ''];
    [this.dropping, this.later] = ['', false];
    this.unfolded.clear();
  },

  /** What the house says of the pack that is open: the one chosen, else the first that waits. */
  open() {
    const all = house.packs.filter((p) => !p.broken);
    return all.find((p) => p.pack === this.now) || all.find((p) => p.status === 'draft') || all[0];
  },

  /** The pack that waits for the user, while he has not put it off. */
  waits: () => (inChat || makers.later ? null : house.packs.find((p) => p.status === 'draft')),

  /** Whether what is to be done now is about the packs. A house without a plan has no other
      picture than theirs: there it is so only while one waits. */
  due: () => level === PACKS && (house.storeys.length > 0 || Boolean(makers.waits())),

  /** Whether one of the values in doubt is asked about, and nothing else is looked at. */
  asks: () => makers.due() && !room && makers.pack?.todo.length > 0,

  /** What of this the page is made of: when it is the same, nothing is made anew. */
  key() {
    return [this.now, this.seen, this.leaf, this.at, this.pick, this.writing, this.dropping];
  },

  /** Opens the pack `name`. */
  go(name) {
    if (name !== this.pack?.pack) [this.pack, this.leaf, this.at] = [null, null, ''];
    [this.now, this.later] = [name, false];
    level = PACKS;
    tab = 'rooms';
    room = null;
    lists();
    next();
    picture();
  },

  /** Reads what the server tells of the pack, when it is not the same any more. */
  async load() {
    const of = this.open();
    const seen_ = of && JSON.stringify([house.name, of]);
    if (!of || seen_ === this.seen) return;
    this.now = of.pack;
    this.take(await (await ask(at('view', 'pack', house.name, of.pack))).json());
    this.seen = seen_;
    next();
    lists();
  },

  /** The pack is `told` by the server; what is to be settled next is looked at. */
  take(told) {
    const before = this.pack?.pack;
    this.pack = told;
    if (before !== told.pack) [this.leaf, this.at] = [null, ''];
    if (!told.todo.some((t) => t.path === this.at)) this.turnTo(told.todo[0]);
    this.leaf ||= this.first();
  },

  /** The page to begin with: the one most of the first part is from. */
  first() {
    const { parts, sources } = this.pack;
    const from = (parts[0]?.records || []).flatMap((r) => r.values.map((v) => v.from));
    const count = new Map();
    for (const { doc, page } of from.filter((f) => f.page)) {
      const at_ = `${doc} ${page}`;
      count.set(at_, (count.get(at_) || 0) + 1);
    }
    const [most] = [...count].sort((a, b) => b[1] - a[1]);
    const [doc, page] = most ? most[0].split(' ') : [sources[0].id, 1];
    return { doc, page: Number(page) };
  },

  /** `it` is what is settled now. */
  turnTo(it) {
    [this.at, this.pick, this.writing] = [it?.path || '', 0, it && !it.values.length];
    this.dropping = '';
    if (it) this.leafOf(it.values[0]?.from || it.from);
  },

  /** Turns to the next thing to settle: this one is settled later. */
  skip() {
    const all = this.pack.todo;
    this.turnTo(all[(all.findIndex((t) => t.path === this.at) + 1) % all.length]);
    room = null;
    this.show();
  },

  /** Goes back to the house: the pack waits. */
  away() {
    this.later = true;
    [level, room] = ['', null];
    lists();
    next();
    picture();
  },

  /** The record `of` is about to be taken out, or none is. */
  goes(of) {
    this.dropping = of;
    byId('lists').replaceChildren();
    this.show();
  },

  /** The button that takes out the record of `v`, in the card of which `place` is open: what the
      program took for a thing may be none. */
  drop(v, place = room) {
    const onclick = () => ((room = place), this.goes(v.of));
    const with_ = { class: 'also', text: words.packs.drop, onclick, disabled: said > 0 };
    return v.of && el('button', with_);
  },

  /** Asks whether the record of `v` shall go with all that is said of it. */
  dropped({ of, record, part }) {
    const { drop, cancel, values } = words.packs;
    const all = this.pack.parts.flatMap((p) => p.records.map((r) => [`${p.part}/${r.record}`, r]));
    const n = all.find(([path]) => path === of)?.[1].values.length;
    const text = [record, part, n && fill(values, { n: number(n, 0) })];
    const gone = () => this.settle({ path: of, reason: this.why(), none: true });
    return [
      el('p', { text: text.filter(Boolean).join(' \u00b7 ') }),
      el(
        'div',
        { class: 'row' },
        el('button', { class: 'go', text: drop, onclick: gone, disabled: said > 0 }),
        el('button', { class: 'also', text: cancel, onclick: () => this.goes('') }),
      ),
    ];
  },

  /** Turns to the page a value is from; whether there is one. */
  leafOf(from) {
    if (!from?.page) return false;
    this.leaf = { doc: from.doc, page: from.page };
    return true;
  },

  /** What is marked on the page now. */
  marks() {
    if (room?.value) return [room.value];
    const it = this.pack?.todo.find((t) => t.path === this.at);
    return it?.values.length ? [`${it.path}#${this.pick}`] : [];
  },

  /** Shows the page with what is looked at marked on it. */
  show() {
    lists();
    next();
    picture(false, this.marks());
  },

  /** The words over the picture: the packs, and the page with those beside it. */
  chips(row) {
    const all = house.packs.filter((p) => !p.broken);
    row.hidden = false;
    const chip = (p) =>
      el(
        'button',
        {
          class: 'chip',
          title: `${p.maker} ${p.series}`,
          'aria-pressed': String(p.pack === this.now),
          onclick: () => this.go(p.pack),
        },
        p.what,
        p.status === 'draft' && el('i', { text: p.open || '?' }),
        el('small', { text: p.maker }),
      );
    const across = row.querySelector('.looks')?.scrollLeft || 0;
    const chips = el('div', { class: 'looks' }, all.length > 1 && all.map(chip));
    const pages = this.pack?.sources.find((s) => s.id === this.leaf?.doc)?.pages;
    const step = (by, sign, label) => {
      const button = iconButton(sign, label, () => {
        this.leaf.page += by;
        picture(false, this.marks());
      });
      button.disabled = this.leaf.page + by < 1 || this.leaf.page + by > pages;
      return button;
    };
    const text = pages && fill(words.packs.page, { n: this.leaf.page, of: pages });
    const { before, after } = words.packs;
    row.replaceChildren(
      chips,
      pages
        ? el('div', { class: 'pages' }, step(-1, 'left', before), text, step(1, 'right', after))
        : '',
    );
    chips.scrollLeft = across;
    const chosen_ = chips.querySelector('[aria-pressed="true"]');
    chosen_?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  },

  /** Brings the marks `found` into view, so near that the page can be read: down on the right,
      since what a row and a column are called stands before it and over it. */
  to(found) {
    const boxes = found.map((e) => e.getBBox());
    const least = (from) => Math.min(...boxes.map((b) => b[from]));
    const most = (from, size) => Math.max(...boxes.map((b) => b[from] + b[size]));
    const [left, right] = [least('x'), most('x', 'width')];
    const [w, h] = view.size();
    const mm = Math.min(view.all.w / w, 22);
    const wide = right - left > 0.84 * w * mm;
    view.put({
      x: wide ? (left + right) / 2 : right - 0.42 * w * mm,
      y: (least('y') + most('y', 'height')) / 2 - 0.12 * h * mm,
      mm,
    });
  },

  /** A finger on the page means the value that is read there. */
  touch(id) {
    const [path, n] = id.split('#');
    const it = this.pack.todo.find((t) => t.path === path);
    if (!it) return this.choose(path);
    this.turnTo(it);
    [this.pick, this.later, room] = [Number(n) || 0, false, null];
    this.show();
  },

  /** The value at `path` is what the lists are about now. */
  choose(path) {
    const v = this.value(path);
    if (!v) return;
    room = { id: path, value: path, level };
    [this.writing, this.dropping] = [false, ''];
    this.leafOf(v.from);
    byId('lists').replaceChildren();
    this.show();
  },

  /** The value at `path` with the record it is of. */
  value(path) {
    for (const p of this.pack?.parts || []) {
      for (const r of p.records) {
        const v = r.values.find((x) => x.path === path);
        const of = r.record && `${p.part}/${r.record}`;
        if (v) return { ...v, record: r.record, part: p.name, of };
      }
    }
    return null;
  },

  /** Where a value is from, as a person says it. */
  from({ from, by }) {
    if (from?.owner) return words.packs.yours;
    if (!from?.page) return by || '';
    const { on, table } = words.packs;
    return fill(/^[\dA-Z]/.test(from.table || '') ? table : on, { page: from.page, table: from.table });
  },

  /** Why the user says so: he has the page before him. */
  why() {
    const { doc, page } = this.leaf;
    const file = this.pack.sources.find((s) => s.id === doc)?.file || '';
    return fill(words.packs.reason, { page, file: file.split('/').pop().slice(0, 80) });
  },

  /** Tells the server what the user says; whether it is so now. */
  async settle(said_) {
    try {
      const path = at('view', 'pack', house.name, this.pack.pack);
      const answer = await ask(path, { method: 'POST', body: JSON.stringify(said_) });
      const told = await answer.json();
      if (told.told) return toast(told.told, true);
      this.take(told);
    } catch (e) {
      failure(e);
      return false;
    }
    if (said_.confirm) toast(words.packs.done.head);
    this.writing = Boolean(this.pack.todo.find((t) => t.path === this.at) && this.writing);
    this.dropping = '';
    byId('lists').replaceChildren();
    this.show();
    return true;
  },

  /** Lets the user say himself what the value `it` is: he chooses a word or writes a number. */
  writes(it) {
    const { path } = it;
    if (it.choices) {
      const chip = ([value, text]) =>
        el('button', {
          class: 'chip',
          text,
          onclick: () => this.settle({ path, value, reason: this.why() }),
        });
      return el('div', { class: 'row' }, it.choices.map(chip));
    }
    const send = (text) => this.settle({ path, text, reason: this.why() });
    const box = writer(words.packs.write, send);
    box.area.placeholder = it.unit ? `${it.name}, ${it.unit}` : it.name;
    return box;
  },

  /** What is to be done now: elsewhere on the page that a pack waits, here what of it. */
  card({ card, row, go, also }) {
    if (level !== PACKS) {
      const p = this.waits();
      const { head, open, ready, button } = words.packs.waits;
      const text = fill(p.open ? open : ready, { ...p, n: p.open });
      const later = also(words.cad.later, () => ((this.later = true), next()));
      return card(head, el('p', { text }), row(go(button, () => this.go(p.pack)), later));
    }
    const p = this.pack;
    if (!p) return card(words.packs.loading);
    const it = p.todo.find((t) => t.path === this.at);
    if (it) return this.question(it, { card, row, go, also });
    if (p.status !== 'draft') {
      const { head, text } = words.packs.done;
      return card(head, el('p', { text }));
    }
    const { head, text, button } = words.packs.ready;
    const yes = go(button, () => this.settle({ confirm: p.sha256 }));
    return card(head, el('p', { text: fill(text, { n: number(p.values, 0) }) }), row(yes));
  },

  /** One value that is in doubt: how it was read, where, and which of that is right. */
  question(it, { card, row, go, also }) {
    const { left, right, other, none: gone, missing: none_, skip, cancel } = words.packs;
    const now = it.values[this.pick];
    const look = (i) => () => {
      [this.pick, this.writing] = [i, false];
      room = null;
      this.leafOf(it.values[i].from);
      this.show();
    };
    const chip = (v, i) =>
      el(
        'button',
        { class: 'chip', 'aria-pressed': String(i === this.pick), onclick: look(i) },
        v.text,
        el('small', { text: this.from(v) }),
      );
    const settle = (more) => () => this.settle({ path: it.path, reason: this.why(), ...more });
    const write = (own) => () => ((this.writing = own), next());
    const about = [it.record, it.part].filter(Boolean).join(' \u00b7 ');
    const why = it.why ? `${about}: ${it.why}` : `${about}. ${none_}`;
    const n = this.pack.todo.length;
    const chosen = now && !this.writing;
    if (it.of && it.of === this.dropping && !room) return card(words.packs.drop, ...this.dropped(it));
    return card(
      it.name || it.path,
      el('p', { text: why }),
      // Many of them go sideways: the answers under them stay in sight.
      it.values.length > 0 &&
        el('div', { class: it.values.length > 3 ? 'row chooser' : 'row' }, it.values.map(chip)),
      now?.q && el('p', { class: 'quote', text: now.q }),
      this.writing && !it.fixed && this.writes(it),
      row(
        // What cannot be is not right, whatever is printed.
        chosen && it.code !== 'vendor-range' && go(right, settle({ value: now.v })),
        chosen && !it.fixed && also(other, write(true)),
        chosen && also(gone, settle({ none: true })),
        now && this.writing && also(cancel, write(false)),
        // Nobody has to write what is not there: there is always another way out.
        this.drop(it, null),
        n > 1 && also(skip, () => this.skip()),
        also(words.cad.later, () => this.away()),
      ),
      n > 1 && el('p', { class: 'left', text: fill(left, { n }) }),
    );
  },

  /** The list: what else to look at, what is not there, and everything that is. */
  list() {
    const p = this.pack;
    if (!p) return none(words.packs.loading);
    const { look, need, search, unread, values, status, todo } = words.packs;
    const line_ = (v, what, small = v.why, text = v.text) =>
      el(
        'button',
        { class: 'two', onclick: () => this.touch(v.path) },
        el('span', {}, what, small && el('small', { text: small })),
        text && el('span', { text }),
      );
    // What was read in several ways has them under its name, what is only looked at has why.
    const named = (v) => {
      const read_ = (v.values || []).map((c) => c.text).join(' / ');
      const what = [v.record, v.name].filter(Boolean).join(' \u00b7 ');
      return p.todo.includes(v) ? line_(v, what, read_) : line_(v, what, v.why, read_);
    };
    const some = (head, all) =>
      all.length > 0 && el('div', {}, el('b', { text: fill(head, { n: all.length }) }), all.map(named));
    const page = (doc) => (n) =>
      el('button', {
        class: 'chip',
        text: n,
        onclick: () => {
          this.leaf = { doc, page: n };
          room = null;
          picture();
        },
      });
    const unread_ = (u) =>
      el(
        'div',
        { class: 'warning' },
        el('b', { text: unread[u.why] }),
        el('div', { class: 'row' }, u.pages.slice(0, 40).map(page(u.doc))),
      );
    const curve = ({ name, q, from }) =>
      el(
        'div',
        { class: 'warning' },
        el('b', { text: name[0].toUpperCase() + name.slice(1) }),
        el('small', { text: q }),
        el('div', { class: 'row' }, page(from.doc)(from.page)),
      );
    const find = (what) =>
      el('button', {
        class: 'also',
        text: search,
        disabled: said > 0,
        onclick: () => sayWord('document', { what }),
      });
    const head = el(
      'div',
      {},
      el('b', { text: `${p.maker} ${p.series}` }),
      el('small', { text: `${p.what} \u00b7 ${status[p.status]} \u00b7 ${fill(values, { n: number(p.values, 0) })}` }),
      p.sources.map((s) => el('small', { text: s.edition || s.file.split('/').pop() })),
    );
    return [
      head,
      some(todo, p.todo.filter((t) => t.path !== this.at)),
      some(look, p.look),
      ...p.unread.map(unread_),
      ...p.curves.map(curve),
      p.need.length > 0 &&
        el(
          'div',
          { class: 'warning' },
          el('b', { text: need }),
          el('small', { text: p.need.join('; ') }),
          el('div', { class: 'row' }, find(`${p.maker} ${p.series}: ${p.need.join('; ')}`)),
        ),
      ...p.parts.map((of) => this.part(of, line_)),
    ].filter(Boolean);
  },

  /** A part of the pack, folded: its records, and in each its values. */
  part(of, line_) {
    const fold = (key, name, n, inside) => {
      const box = el('details', { open: this.unfolded.has(key) });
      const head = el('summary', {}, el('span', { text: name }), n > 0 && el('i', { text: n }));
      const put = () => box.childElementCount < 2 && box.append(...inside());
      box.append(head);
      if (box.open) put();
      box.addEventListener('toggle', () => {
        this.unfolded[box.open ? 'add' : 'delete'](key);
        if (box.open) put();
      });
      return box;
    };
    const valuesOf = (r) => () => r.values.map((v) => line_(v, v.name));
    const record = (r) => fold(`${of.part}/${r.record}`, r.record, 0, valuesOf(r));
    const alone = of.records.length === 1;
    const inside = alone ? valuesOf(of.records[0]) : () => of.records.map(record);
    return fold(of.part, of.name, alone ? 0 : of.records.length, inside);
  },

  /** The card of the value that was touched, in `place`. */
  ofValue(place) {
    const v = this.value(room.value);
    if (!v) {
      room = null;
      return lists();
    }
    const { change, cancel } = words.packs;
    const close = () => {
      room = null;
      this.show();
    };
    const write = (now) => () => ((this.writing = now), place.replaceChildren(), lists());
    const small = [v.record, v.part].filter(Boolean).join(' \u00b7 ');
    const ways = () => [
      this.writing && !v.fixed && this.writes(v),
      el(
        'div',
        { class: 'row' },
        !v.fixed &&
          el('button', {
            class: 'also',
            text: this.writing ? cancel : change,
            onclick: write(!this.writing),
          }),
        this.drop(v),
      ),
    ];
    const box = el(
      'div',
      { class: 'room', 'data-id': room.id },
      el(
        'header',
        {},
        el('div', {}, el('b', { text: v.name }), el('small', { text: small })),
        iconButton('close', words.close, close),
      ),
      el('p', { class: 'says', text: v.text }),
      el('small', { text: [this.from(v), v.when].filter(Boolean).join(' \u00b7 ') }),
      v.q && el('p', { class: 'quote', text: v.q }),
      v.why && el('p', { class: 'warning', text: v.why }),
      ...(v.of && v.of === this.dropping ? this.dropped(v) : ways()),
    );
    place.replaceChildren(box);
  },
};
