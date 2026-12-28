// SPDX-License-Identifier: AGPL-3.0-or-later
// The drawings of the house, sheet by sheet, and the rafters they are of (PR 6.9). The server
// gives a sheet as a picture (`sikkatu-docs/src/on_screen.rs`), which fingers move as they do a
// plan; a word on it that names another sheet, or a member of the roof, leads there. It is read
// before `app.js`, whose names it uses.
'use strict';

const SHEETS = 'sheets';

/** Whether a text is the number of a sheet: `R-03`. */
const isSheet = (text) => /^[A-Z]+-\d+$/.test(text || '');

/** How the house is looked at to see its rafters, and the member of them with the mark `mark`. */
const ROOF = { look: 'roof' };
const rafter = (mark) => house.roof?.of.find((p) => p.mark === mark);

const drawings = {
  /** The number of the sheet that is open. */
  now: '',
  /** A touch that waits whether another one follows it. */
  soon: 0,

  /** The sheet that is open; the first one while none was chosen. */
  open() {
    const all = house.sheets.of;
    return all.find((s) => s.number === this.now) || all[0];
  },

  /** Opens the sheet `number`, and shows the member `mark_` on it. */
  go(number, mark_) {
    this.now = number;
    level = SHEETS;
    room = null;
    lists();
    next();
    picture(false, mark_ ? [mark_] : []);
  },

  /** The sheets by their numbers, in the row `row` over the picture. */
  chips(row) {
    row.hidden = level !== SHEETS;
    if (row.hidden) return row.replaceChildren();
    const now = this.open();
    const chip = (s) =>
      el('button', {
        class: 'chip',
        title: s.title,
        text: s.number,
        'aria-pressed': String(s === now),
        onclick: () => this.go(s.number),
      });
    const across = row.querySelector('.looks')?.scrollLeft || 0;
    const chips = el('div', { class: 'looks' }, house.sheets.of.map(chip));
    row.replaceChildren(chips, inChat ? '' : cad.button({ sheet: now.number }, 'SikkatuCAD', 'out'));
    chips.scrollLeft = across;
    const chosen_ = chips.querySelector('[aria-pressed="true"]');
    chosen_.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  },

  /** Letters that are wider on this screen than the sheet has room for stand closer. */
  fit(svg) {
    const all = [...svg.querySelectorAll('[data-room]')];
    const wide = all.filter((t) => t.getComputedTextLength() > Number(t.dataset.room));
    for (const t of wide) {
      t.setAttribute('textLength', t.dataset.room);
      t.setAttribute('lengthAdjust', 'spacingAndGlyphs');
    }
  },

  /** A finger at the point `at_` means the nearest word that leads somewhere. Of one it cannot
      read it wants to see more. */
  touch(at_) {
    const { left, top: top_ } = byId('sheet').getBoundingClientRect();
    const [x, y] = [at_[0] + left, at_[1] + top_];
    let [nearest, least] = [null, 24];
    for (const word of view.svg.querySelectorAll('[data-sheet], [data-part]')) {
      const b = word.getBoundingClientRect();
      const across = Math.max(b.left - x, 0, x - b.right);
      const far = Math.hypot(across, Math.max(b.top - y, 0, y - b.bottom));
      if (far < least) [nearest, least] = [word, far];
    }
    if (!nearest) return;
    if (nearest.getAttribute('font-size') / view.box.mm < 9) return view.zoom(1 / 2.5, at_);
    const { sheet, part } = nearest.dataset;
    if (sheet) return this.go(sheet);
    if (!inChat) this.choose(part);
  },

  /** The member with the mark `mark` is what the lists are about now. */
  choose: (mark_) => chosen({ id: mark_, part: { id: mark_ }, level }),

  /** Shows it where it stands in the house. */
  inHouse(mark_) {
    level = SOLID;
    solid.turnTo(ROOF);
    byId('lists').replaceChildren();
    this.choose(mark_);
    picture(false, [mark_]);
  },

  /** What is known of the member `p` of the roof, in lines. */
  lines({ section, count, length_mm: long, used, why }) {
    const { size, used: share } = words.roof;
    return [
      section,
      fill(size, { n: count, m: number(long / 1000, 2) }),
      used > 0 && fill(share, { n: number(used * 100, 0), why }),
    ];
  },

  /** Where to go on from it: the sheets with it, and the house. */
  ways({ mark: mark_, placed, sheets }) {
    const all = sheets.map((n) => house.sheets.of.find((s) => s.number === n));
    const lead = (text, onclick) => el('button', { class: 'also', text, onclick });
    const seen_ = placed && house.solid && level !== SOLID;
    return el(
      'div',
      { class: 'row' },
      all.map((s) => lead(`${s.number} \u00b7 ${s.title}`, () => this.go(s.number, mark_))),
      seen_ && lead(words.solid.show, () => this.inHouse(mark_)),
    );
  },

  /** What can be done with a file: on paper, a sheet is made once it is asked for. */
  give(path) {
    const does = (what) => () => {
      if (path.startsWith('print/')) toast(words.sheets.printing);
      withFile(what, path);
    };
    const all = host() ? ['open', 'share', 'save'] : ['save'];
    const button = (what) => el('button', { class: 'also', text: words[what], onclick: does(what) });
    return el('div', { class: 'row' }, all.map(button));
  },

  /** The list of the sheets. */
  list() {
    const { fresh, prints, of } = house.sheets;
    const { all, old, paper } = words.sheets;
    const now = this.open();
    const formats = [...new Set(of.map((s) => s.format))].sort().reverse().join(', ');
    const two = (s, tag_, more = {}) =>
      el(tag_, { class: 'two', ...more }, el('span', { text: s.title }), el('span', { text: s.number }));
    const one = (s) => {
      if (s !== now) return two(s, 'button', { onclick: () => this.go(s.number) });
      return el('div', { class: 'on' }, two(s, 'b'), this.give(prints ? `print/${s.number}.pdf` : s.path));
    };
    return [
      !fresh && el('div', { class: 'warning' }, el('b', { text: old })),
      prints &&
        el(
          'div',
          {},
          el('b', { text: fill(all, { n: of.length }) }),
          el('small', { text: fill(paper, { formats }) }),
          this.give('print/drawings.pdf'),
        ),
      ...of.map(one),
    ];
  },

  /** The members of the roof. */
  members() {
    const { title, kg, of } = house.roof;
    const one = (p) =>
      el(
        'button',
        { class: 'two', onclick: () => this.choose(p.mark) },
        el('span', {}, `${p.name} ${p.mark}`, el('small', { text: p.section })),
        el('span', { text: fill(words.roof.count, { n: p.count }) }),
      );
    const whole = fill(words.roof.mass, { n: number(kg, 0) });
    return [el('div', {}, el('b', { text: title }), el('small', { text: whole })), ...of.map(one)];
  },
};

/** Of what `roof.run` is asked to make the rafters, in the order of the ways in `words.roof`. */
const RAFTERS = ['timber', 'steel', 'auto'];

/** Of what the rafters are to be: the user says it, or leaves it to what is usual there. What had
    none for this house is told, and stands behind the others: the program may have learnt it. */
function rafterCard({ card, row, go, also }) {
  const { ask: what, refused, ways } = words.roof;
  const no = ways[RAFTERS.indexOf(house.roof.refused)];
  const way = (as) => ([text, said_]) => as(text, () => ((asking = false), sayOf(said_)));
  const other = ways.filter((w) => w !== no);
  const later = also(words.cad.later, () => ((asking = false), next()));
  return card(
    what,
    no && el('p', { text: fill(refused, { way: no[0] }) }),
    row(...other.map(way(go)), no && way(also)(no), later),
  );
}
