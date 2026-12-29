// thumbnail.js: thumbnail.png (1280 by 720), out of a frame of the film and the fonts of the page
const { chromium } = require("playwright"), { execFileSync } = require("child_process"), fs = require("fs"), path = require("path"), at = f => path.join(__dirname, "..", f);
execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-ss", "8.75", "-i", at("already-film.mp4"), "-frames:v", "1", "-vf", "crop=1920:470:0:430", at("build/thumb.png")]);
const data = (f, kind) => `data:${kind};base64,${fs.readFileSync(at(f)).toString("base64")}`;
(async () => {
  const b = await chromium.launch(), p = await b.newPage({ viewport: { width: 1280, height: 720 } });
  await p.setContent(`<style>@font-face{font-family:U;font-weight:200 900;src:url(${data("build/fonts/unbounded.woff2", "font/woff2")})}@font-face{font-family:F;font-weight:300 900;src:url(${data("build/fonts/figtree.woff2", "font/woff2")})}
    body{margin:0;width:1280px;height:720px;background:linear-gradient(#060a24,#15183f);color:#eef0ff;overflow:hidden;position:relative}h1{font:800 92px U;margin:0;position:absolute;left:56px;top:40px}p{font:700 60px/1.12 F;margin:0;position:absolute;left:60px;top:176px}em{font-style:normal;color:#ff6a4e}
    img{position:absolute;left:-40px;width:1360px;top:372px;-webkit-mask:linear-gradient(transparent,#000 12%)}</style><img src="${data("build/thumb.png", "image/png")}"><h1>Already</h1><p>Your AI just deleted 5,138 files.<br><em>In a copy.</em></p>`);
  await p.evaluate(() => document.fonts.ready); await p.screenshot({ path: at("thumbnail.png") }); await b.close();
})();
