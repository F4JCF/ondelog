// Génère assets/manuel.pdf à partir de docs/manuel/manuel.html (Chromium via Playwright).
// Usage : node tools/manuel_pdf.js <version>
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
(async () => {
  const root = path.resolve(__dirname, '..');
  const version = process.argv[2] || '';
  const src = path.join(root, 'docs/manuel/manuel.html');
  const tmp = path.join(root, 'docs/manuel/.manuel-build.html');
  fs.writeFileSync(tmp, fs.readFileSync(src, 'utf8').replace('{VERSION}', version));
  const browser = await chromium.launch();
  const page = await browser.newPage();
  await page.goto('file://' + tmp, { waitUntil: 'networkidle' });
  await page.pdf({
    path: path.join(root, 'assets/manuel.pdf'), format: 'A4', printBackground: true,
    displayHeaderFooter: true, headerTemplate: '<span></span>',
    footerTemplate: '<div style="font-size:8px;width:100%;text-align:center;color:#888">OndeLog — mode d\'emploi — page <span class="pageNumber"></span> / <span class="totalPages"></span></div>',
    margin: { top: '14mm', bottom: '16mm', left: '14mm', right: '14mm' },
  });
  await browser.close();
  fs.unlinkSync(tmp);
})();
