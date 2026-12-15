// SPDX-License-Identifier: AGPL-3.0-or-later
// Makes the test PDFs of S-GEOPDF from content.json with Chromium (Playwright):
// node make.js  ->  en.pdf, ru.pdf, zh.pdf, th.pdf, cpt.pdf and quotes.json.
// scan.pdf is page 1 of en.pdf as an image only (pdftoppm -r 200, then img2pdf).
const { chromium } = require('playwright');
const fs = require('fs');
const content = JSON.parse(fs.readFileSync('content.json', 'utf8'));
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  const quotes = {};
  for (const [name, d] of Object.entries(content.docs)) {
    const pages = d.pages.map((pg, i) => `<section style="${i ? 'page-break-before:always' : ''}">
      <h3>${pg.title}</h3><table><tr>${pg.head.map(h => `<th>${h}</th>`).join('')}</tr>
      ${pg.rows.map(r => `<tr>${r.map(c => `<td>${c}</td>`).join('')}</tr>`).join('')}</table></section>`);
    const html = `<html><head><meta charset="utf-8"><style>
      body{font-family:'DejaVu Sans','Noto Sans CJK SC','Loma';font-size:11pt}
      table{border-collapse:collapse;margin-top:12pt} td,th{border:1px solid #444;padding:3pt 8pt}
      </style></head><body>${pages.join('')}</body></html>`;
    await p.setContent(html);
    await p.pdf({ path: `${name}.pdf`, format: 'A4' });
    quotes[`${name}.pdf`] = d.pages.flatMap((pg, i) => pg.rows.map(r => ({ page: i + 1, quote: r.join(' ') })));
  }
  fs.writeFileSync('quotes.json', JSON.stringify(quotes, null, 1) + '\n');
  await b.close();
})();
