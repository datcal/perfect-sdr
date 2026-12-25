// SPDX-License-Identifier: MPL-2.0
// Makes the App Store pictures: node build.js RAW_FOLDER OUT_FOLDER FONT_FOLDER
// RAW_FOLDER has iphone/ and ipad/ with simulator pictures, FONT_FOLDER is apps/desktop/assets/fonts.
// Texts, order and sizes are in shots.json beside this file. Needs Playwright with Chromium.
const fs = require('fs'), path = require('path');
const { chromium } = require('playwright');
const [raw, out, fonts] = process.argv.slice(2);
const config = JSON.parse(fs.readFileSync(path.join(__dirname, 'shots.json')));
const data = (file, type) => `data:${type};base64,${fs.readFileSync(file).toString('base64')}`;
const font = (name, weight) =>
  `@font-face{font-family:Roboto;font-weight:${weight};src:url(${data(path.join(fonts, name), 'font/ttf')})}`;
const faces = font('Roboto-Regular.ttf', 400) + font('Roboto-Bold.ttf', 700);

function page(shot, device, W, H) {
  // u is one hundredth of the picture's width, so that all sizes look the same.
  const u = W / 100, d = config[device], w = d.width * u, bezel = d.bezel * u;
  return `<style>${faces}
    *{margin:0;box-sizing:border-box}
    body{width:${W}px;height:${H}px;overflow:hidden;background:${config.back};color:${config.text};
      font-family:Roboto;display:flex;flex-direction:column;align-items:center}
    header{flex:1;display:flex;flex-direction:column;justify-content:center;text-align:center;gap:${d.gap * u}px}
    h1{font-size:${d.title * u}px;line-height:1.1;font-weight:700;letter-spacing:-.015em;white-space:pre-line}
    p{font-size:${d.sub * u}px;line-height:1.3;color:${config.soft}}
    .device{background:#000;padding:${bezel}px;border-radius:${d.radius * u + bezel}px;margin-bottom:${d.bottom * u}px;
      box-shadow:0 0 0 ${u * .12}px #55555a}
    img{display:block;width:${w}px;border-radius:${d.radius * u}px}
  </style><header><h1>${shot.title}</h1><p>${shot.sub}</p></header>
  <div class="device"><img src="${data(path.join(raw, device, shot.file), 'image/png')}"></div>`;
}

(async () => {
  const browser = await chromium.launch();
  for (const device of ['iphone', 'ipad'])
    for (const [slot, W, H] of config[device].sizes)
      for (const [i, shot] of config[device].shots.entries()) {
        if (!fs.existsSync(path.join(raw, device, shot.file))) { console.log('missing', device, shot.file); continue; }
        const tab = await browser.newPage({ viewport: { width: W, height: H } });
        await tab.setContent(page(shot, device, W, H));
        await tab.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map(i => i.decode())]));
        const fits = await tab.evaluate(() => document.documentElement.scrollHeight <= innerHeight
          && document.querySelector('header').scrollWidth <= innerWidth * .94);
        if (!fits) console.log('TEXT DOES NOT FIT', device, shot.file);
        const folder = path.join(out, slot);
        fs.mkdirSync(folder, { recursive: true });
        await tab.screenshot({ path: path.join(folder, `${i + 1}-${shot.file}`) });
        await tab.close();
      }
  await browser.close();
})();
