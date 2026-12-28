// Draws demo/page.gif: the demo page on a phone, told no and then yes. Needs Playwright and ffmpeg.
//     node demo/page_gif.js demo/page.gif
const { chromium } = require("playwright"), { execFileSync } = require("child_process"), fs = require("fs"), http = require("http"), os = require("os"), path = require("path");
const site = path.join(__dirname, "../site"), out = fs.mkdtempSync(path.join(os.tmpdir(), "page"));
const server = http.createServer((ask, answer) => fs.readFile(path.join(site, ask.url === "/" ? "index.html" : ask.url), (error, data) =>
  error ? answer.writeHead(404).end() : answer.writeHead(200, { "Content-Type": { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" }[path.extname(ask.url)] || (ask.url === "/" ? "text/html" : "font/woff2") }).end(data)));
server.listen(0, "127.0.0.1", async () => {
  const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] });
  const page = await browser.newPage({ viewport: { width: 390, height: 652 }, deviceScaleFactor: 1.5, isMobile: true, hasTouch: true });
  await page.clock.install(); await page.goto(`http://127.0.0.1:${server.address().port}/`); await page.evaluate(() => document.fonts.ready);
  await page.addStyleTag({ content: ".stage { background: var(--field) !important } button, .plate, #result p { transition: none !important; animation: none !important }" }); // a soft shade would take most of the colours a GIF has
  const list = []; let count = 0;
  const take = async seconds => { const name = `${out}/${count++}.png`; await page.screenshot({ path: name }); list.push(`file '${name}'\nduration ${seconds}`); };
  // The page's clock goes on by a step for each picture, however long the picture takes.
  const until = async (selector, step = 80) => { for (let n = 0; n < 90 && !await page.$(selector); n++) { await page.clock.runFor(step); await take(step / 1000); } };
  const rest = async seconds => { await page.waitForTimeout(700); await take(seconds); };
  await until("#yes:not(:disabled)"); await rest(3.5);
  await page.evaluate(() => document.getElementById("no").click()); await until("#next:not([hidden])"); await rest(2.8);
  await page.evaluate(() => document.getElementById("next").click()); await until("#yes:not(:disabled)"); await rest(2.8);
  await page.evaluate(() => document.getElementById("yes").click()); await until("#next:not([hidden])"); for (let n = 0; n < 12; n++) { await page.clock.runFor(80); await take(.08); } await rest(2.5);
  fs.writeFileSync(`${out}/list`, list.join("\n") + `\nfile '${out}/${count - 1}.png'\n`);
  execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", `${out}/list`, "-vf", "split[a][b];[a]palettegen=max_colors=160:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle", "-fps_mode", "vfr", process.argv[2]]);
  console.log(count, "pictures,", (fs.statSync(process.argv[2]).size / 1e6).toFixed(1), "MB"); fs.rmSync(out, { recursive: true }); await browser.close(); server.close();
});
