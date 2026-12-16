// SPDX-License-Identifier: AGPL-3.0-or-later
// Makes the test reports of PR 3.9 from content.json with Chromium (Playwright):
// node make.js  ->  en.pdf, ru.pdf, zh.pdf, th.pdf, cpt.pdf, scan.pdf and rows.json.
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
  </style>`;
const block = b => b.h ? `<h3>${esc(b.h)}</h3>` : b.p ? `<p>${esc(b.p)}</p>` :
  `<table><tr>${b.table.head.map(h => `<th>${esc(h)}</th>`).join('')}</tr>
   ${b.table.rows.map(r => `<tr>${r.map(c => `<td>${esc(c)}</td>`).join('')}</tr>`).join('')}</table>`;
const html = pages => `<html><head><meta charset="utf-8">${style}</head><body>${pages.map((pg, i) =>
  `<section style="${i ? 'page-break-before:always' : ''}">${pg.map(block).join('')}</section>`).join('')}</body></html>`;
const rowsOf = pages => pages.flatMap((pg, i) => pg.filter(b => b.table)
  .flatMap(b => b.table.rows.map(r => ({ page: i + 1, quote: r.join(' ') }))));
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  const rows = {};
  for (const [name, pages] of Object.entries(content.docs)) {
    await p.setContent(html(pages));
    await p.pdf({ path: `${name}.pdf`, format: 'A4', margin: { top: '20mm', bottom: '20mm', left: '18mm', right: '18mm' } });
    rows[`${name}.pdf`] = rowsOf(pages);
  }
  // The scan: the page as a picture at 150 dpi (A4 at 96 css px per inch, scale 1.5625).
  const shot = await b.newPage({ viewport: { width: 794, height: 1123 }, deviceScaleFactor: 1.5625 });
  await shot.setContent(html([content.scan]).replace('margin:0', 'margin:20mm 18mm'));
  const png = await shot.screenshot({ type: 'png' });
  await p.setContent(`<html><body style="margin:0"><img style="width:210mm;height:297mm" src="data:image/png;base64,${png.toString('base64')}"></body></html>`);
  await p.pdf({ path: 'scan.pdf', format: 'A4', margin: { top: 0, bottom: 0, left: 0, right: 0 } });
  fs.writeFileSync('rows.json', JSON.stringify(rows, null, 1) + '\n');
  await b.close();
})();
