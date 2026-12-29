// render.js <scene> <out.mp4> [scale] [every nth frame] [workers]: a scene, frame by frame, each from its number alone.
const { chromium } = require("playwright"), http = require("http"), fs = require("fs"), path = require("path"), { spawn } = require("child_process"), root = path.join(__dirname, "../build");
const [, , scene, out, scale = 1, step = 1] = process.argv, kinds = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".woff2": "font/woff2" };
(async () => {
  const server = http.createServer((q, a) => { const f = path.join(root, path.normalize(q.url.split("?")[0]).replace(/\/$/, "/index.html")); fs.readFile(f, (e, d) => { a.writeHead(e ? 404 : 200, { "content-type": kinds[path.extname(f)] || "" }); a.end(d); }); }).listen(0, "127.0.0.1"); await new Promise(d => server.once("listening", d));
  const b = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] }), p = await b.newPage({ viewport: { width: 1920 * scale, height: 1080 * scale } }); let bad; p.on("pageerror", e => { bad = e; });
  await p.goto(`http://127.0.0.1:${server.address().port}/?scale=${scale}`); await p.evaluate(() => window.ready); const frames = await p.evaluate(n => window.lengths[n] * 60, scene - 1);
  const film = spawn("ffmpeg", ["-y", "-loglevel", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-framerate", String(60 / step), "-i", "-", "-vf", "scale=in_range=full:out_range=tv:in_color_matrix=bt601:out_color_matrix=bt709,format=yuv420p", "-c:v", "libx264", "-profile:v", "high", "-preset", "medium", "-crf", "16", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv", `${out}.part.mp4`], { stdio: ["pipe", "inherit", "inherit"] });
  const began = Date.now();
  for (let n = 0; n < frames; n += +step) { await p.evaluate(([s, f]) => window.frame(s, f), [scene - 1, n]); if (bad) throw bad; if (!film.stdin.write(await p.screenshot({ type: "jpeg", quality: 100 }))) await new Promise(d => film.stdin.once("drain", d)); }
  film.stdin.end(); const code = await new Promise(d => film.once("close", d)); await b.close(); server.close(); if (code) process.exit(code);
  fs.renameSync(`${out}.part.mp4`, out); console.log(`scene ${scene}: ${frames / step} frames, ${((Date.now() - began) / 1000) | 0} s`);
})().catch(e => { console.log("" + e); process.exit(1); });
