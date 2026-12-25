// SPDX-License-Identifier: AGPL-3.0-or-later
// Makes the test reports of PR 3.9 and PR 6.9 from content.json with Chromium (Playwright):
// node make.js [NAME ...]  ->  NAME.pdf for each of content.json, scan.pdf and rows.json.
// scan.pdf is a page drawn as a picture and put into a PDF as an image only: no text.
// Not run by CI: the PDFs are kept in the repository, and their tests read them.
const { chromium } = require('playwright');
const fs = require('fs');
const content = JSON.parse(fs.readFileSync('content.json', 'utf8'));
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const style = `<style>
  body{font-family:'DejaVu Sans','Noto Sans CJK SC','Loma';font-size:10pt;margin:0}
  h3{font-size:12pt;margin:14pt 0 6pt} p{margin:4pt 0}
  table{border-collapse:collapse;margin-top:6pt} td,th{border:1px solid #444;padding:3pt 6pt;white-space:nowrap}
  .other{font-family:'Liberation Sans';font-size:9pt} .other h3{font-size:11pt}
  .grid td{white-space:normal;padding:2pt 4pt;text-align:center}
  .log{position:relative} .log div{position:absolute;font-size:7.5pt} .log .head{font-size:6pt} .log .line{border:0 solid #000}
  </style>`;
// A table whose cells may be of several rows and columns: a text, or {t, rows, cols}.
const cell = c => typeof c === 'string' ? `<td>${esc(c)}</td>` :
  `<td rowspan="${c.rows || 1}" colspan="${c.cols || 1}">${esc(c.t)}</td>`;
const grid = rows => `<table class="grid">${rows.map(r => `<tr>${r.map(cell).join('')}</tr>`).join('')}</table>`;
// The log of a borehole as programs draw it, all in mm. `columns`: where each begins and its
// name; `scale`: where its numbers stand, their step and the last of them, and how long a unit
// of depth is; `strata`: down to what depth each goes and what it is; `found`: what stands at a
// depth, by the places of the columns.
const HEAD = 14, WIDE = 180;
const log = ({ columns, scale, strata, words, found }) => {
  const down = depth => HEAD + depth * scale.mm;
  const end = down(scale.end);
  const at = (x, y, text, wide, kind = '') => `<div class="${kind}" style="left:${x}mm;top:${y}mm;${wide ? `width:${wide}mm` : 'white-space:nowrap'}">${esc(text)}</div>`;
  const lying = (x, y, wide) => `<div class="line" style="left:${x}mm;top:${y}mm;width:${wide}mm;border-top-width:.5pt"></div>`;
  const standing = x => `<div class="line" style="left:${x}mm;top:0;height:${end}mm;border-left-width:.5pt"></div>`;
  const out = [lying(0, 0, WIDE), lying(0, HEAD, WIDE), lying(0, end, WIDE), standing(WIDE)];
  columns.forEach(([x, name], i) => {
    const next = i + 1 < columns.length ? columns[i + 1][0] : WIDE;
    out.push(standing(x), at(x + 0.6, 0.6, name, next - x - 0.8, 'head'));
  });
  for (let d = scale.first ?? 0; d <= scale.end; d += scale.step) out.push(at(scale.x, down(d) - 1.4, String(d)));
  let top = 0;
  for (const [bottom, text] of strata) {
    out.push(at(words[0], down(top) + 0.6, text, words[1]), lying(words[0] - 1, down(bottom), words[1] + 2));
    top = bottom;
  }
  for (const [depth, row] of found) for (const [x, text] of row) out.push(at(x, down(depth) - 1.4, text));
  return `<div class="log" style="width:${WIDE}mm;height:${end + 1}mm">${out.join('')}</div>`;
};
const block = b => b.h ? `<h3>${esc(b.h)}</h3>` : b.p ? `<p>${esc(b.p)}</p>` : b.grid ? grid(b.grid) : b.log ? log(b.log) :
  `<table><tr>${b.table.head.map(h => `<th>${esc(h)}</th>`).join('')}</tr>
   ${b.table.rows.map(r => `<tr>${r.map(c => `<td>${esc(c)}</td>`).join('')}</tr>`).join('')}</table>`;
const other = pages => pages.flat().some(b => b.grid || b.log);
const html = pages => `<html><head><meta charset="utf-8">${style}</head><body>${pages.map((pg, i) =>
  `<section class="${other(pages) ? 'other' : ''}" style="${i ? 'page-break-before:always' : ''}">${pg.map(block).join('')}</section>`).join('')}</body></html>`;
const rowsOf = pages => pages.flatMap((pg, i) => pg.filter(b => b.table)
  .flatMap(b => b.table.rows.map(r => ({ page: i + 1, quote: r.join(' ') }))));
const only = process.argv.slice(2);
const wanted = name => !only.length || only.includes(name);
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  const rows = {};
  for (const [name, pages] of Object.entries(content.docs)) {
    if (rowsOf(pages).length) rows[`${name}.pdf`] = rowsOf(pages);
    if (!wanted(name)) continue;
    const [over, side] = other(pages) ? ['15mm', '15mm'] : ['20mm', '18mm'];
    await p.setContent(html(pages));
    await p.pdf({ path: `${name}.pdf`, format: 'A4', margin: { top: over, bottom: over, left: side, right: side } });
  }
  fs.writeFileSync('rows.json', JSON.stringify(rows, null, 1) + '\n');
  if (!wanted('scan')) return b.close();
  // The scan: the page as a picture at 150 dpi (A4 at 96 css px per inch, scale 1.5625).
  const shot = await b.newPage({ viewport: { width: 794, height: 1123 }, deviceScaleFactor: 1.5625 });
  await shot.setContent(html([content.scan]).replace('margin:0', 'margin:20mm 18mm'));
  const png = await shot.screenshot({ type: 'png' });
  await p.setContent(`<html><body style="margin:0"><img style="width:210mm;height:297mm" src="data:image/png;base64,${png.toString('base64')}"></body></html>`);
  await p.pdf({ path: 'scan.pdf', format: 'A4', margin: { top: 0, bottom: 0, left: 0, right: 0 } });
  await b.close();
})();
