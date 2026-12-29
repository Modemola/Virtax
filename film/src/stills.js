// stills.js <out dir> <scale> <scene:second> ...  single frames, to look at
const { chromium } = require("playwright"), http = require("http"), fs = require("fs"), path = require("path"), [, , out, scale, ...want] = process.argv, root = path.join(__dirname, "../build");
const kinds = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".woff2": "font/woff2" };
(async () => {
  const server = http.createServer((q, a) => { const f = path.join(root, path.normalize(q.url.split("?")[0]).replace(/\/$/, "/index.html")); fs.readFile(f, (e, d) => { a.writeHead(e ? 404 : 200, { "content-type": kinds[path.extname(f)] || "" }); a.end(d); }); }).listen(0, "127.0.0.1"); await new Promise(d => server.once("listening", d));
  const b = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] }), p = await b.newPage({ viewport: { width: 1920 * scale, height: 1080 * scale } }); p.on("pageerror", e => console.log("ERROR " + e)); p.on("console", m => m.type() === "error" && console.log("console " + m.text().slice(0, 600)));
  await p.goto(`http://127.0.0.1:${server.address().port}/?scale=${scale}`); await p.evaluate(() => window.ready);
  for (const one of want) { const [scene, second] = one.split(":").map(Number), t = Date.now(), calls = await p.evaluate(([s, f]) => window.frame(s, f), [scene - 1, Math.round(second * 60)]); await p.screenshot({ path: `${out}/s${String(scene).padStart(2, "0")}-${second}.png` }); console.log(one, "draw calls", calls, Date.now() - t, "ms"); }
  await b.close(); server.close();
})().catch(e => { console.log("" + e); process.exit(1); });
