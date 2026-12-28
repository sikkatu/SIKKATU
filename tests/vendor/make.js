// SPDX-License-Identifier: AGPL-3.0-or-later
// Makes the documents of PR 8.3 from content.json with Chromium (Playwright):
// node make.js [NAME ...]  ->  vi01/doc.pdf and so on.
// Not run by CI: the PDFs are kept in the repository, and their tests read them.
const { chromium } = require('playwright');
const fs = require('fs');
const content = JSON.parse(fs.readFileSync('content.json', 'utf8'));
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const style = `<style>
  body{font-family:'DejaVu Sans';font-size:9pt;margin:0} h3{font-size:12pt;margin:10pt 0 6pt} p{margin:8pt 0 4pt}
  table{border-collapse:collapse} td{border:1px solid #444;padding:2.5pt 5pt;text-align:center;max-width:46mm}
  svg{border:1px solid #444}
  </style>`;
// A cell: a text, or {t, rows, cols} of several rows and columns.
const cell = c => typeof c === 'string' ? `<td>${esc(c)}</td>` :
  `<td rowspan="${c.rows || 1}" colspan="${c.cols || 1}">${esc(c.t)}</td>`;
const grid = rows => `<table>${rows.map(r => `<tr>${r.map(cell).join('')}</tr>`).join('')}</table>`;
// A curve is only drawn: no number of it is a text.
const curve = points => {
  const [w, h] = [360, 200];
  const most = i => Math.max(...points.map(p => p[i]));
  const at = points.map(([x, y]) => `${(x / most(0) * w).toFixed(1)},${(h - y / most(1) * h).toFixed(1)}`);
  return `<svg width="${w}" height="${h}"><polyline points="${at.join(' ')}" fill="none" stroke="#000" stroke-width="1.5"/></svg>`;
};
// Lines on which a factor is the same, over the length of pipes and the level difference: the
// scales have their numbers, and every line its factor at both ends.
const lines = ({ across, up, lines, edge }) => {
  const [w, h] = [380, 170];
  const x = l => (l / across * w).toFixed(1), y = m => ((up - m) / (2 * up) * h).toFixed(1);
  const stroke = ([a, b], [c, d], more = '') =>
    `<line x1="${x(a)}" y1="${y(b)}" x2="${x(c)}" y2="${y(d)}" stroke="#000" stroke-width="1" ${more}/>`;
  const text = (t, px, py, end = 'middle') =>
    `<text x="${px}" y="${py}" font-size="9" text-anchor="${end}">${t}</text>`;
  const step = v => Array.from({ length: v / 20 + 1 }, (_, i) => 20 * i);
  const shape = [
    stroke([0, up], [0, -up]), stroke([0, 0], [across, 0]),
    ...edge.slice(1).map((p, i) => stroke(edge[i], p, 'stroke-dasharray="3 2"')),
    ...step(across).map(l => text(l, x(l), +y(0) + 11)),
    ...step(2 * up).map(v => text(up - v, -5, +y(up - v) + 3, 'end')),
    ...lines.flatMap(([f, a, b]) => [stroke(a, b), text(f, x(a[0]), +y(a[1]) - 4), text(f, x(b[0]), +y(b[1]) + 11)]),
  ];
  return `<svg width="${w + 60}" height="${h + 50}" viewBox="-35 -25 ${w + 60} ${h + 50}" style="border:0">${shape.join('')}</svg>`;
};
const block = b => b.h ? `<h3>${esc(b.h)}</h3>` : b.p ? `<p>${esc(b.p)}</p>` : b.grid ? grid(b.grid) :
  b.lines ? lines(b.lines) : curve(b.curve);
const html = pages => `<html><head><meta charset="utf-8">${style}</head><body>${pages.map((pg, i) =>
  `<section style="${i ? 'page-break-before:always' : ''}">${pg.map(block).join('')}</section>`).join('')}</body></html>`;
const only = process.argv.slice(2);
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  for (const [name, pages] of Object.entries(content)) {
    if (only.length && !only.includes(name)) continue;
    await p.setContent(html(pages));
    fs.mkdirSync(name.split('/')[0], { recursive: true });
    await p.pdf({ path: `${name}.pdf`, format: 'A4', margin: { top: '15mm', bottom: '15mm', left: '15mm', right: '15mm' } });
    console.log(name);
  }
  await b.close();
})();
