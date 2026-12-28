// The page in site/, in a real browser: what it shows, that it holds up to rough use, and that it does not lag.
//   node tests/site_test.js        (needs Playwright with its Chromium)
const { chromium } = require("playwright"), http = require("http"), fs = require("fs"), path = require("path"), assert = require("assert");
const root = path.join(__dirname, "../site"), kinds = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2" };
const server = http.createServer((ask, give) => {
  const file = path.join(root, ask.url === "/" ? "index.html" : path.normalize(ask.url)); if (!fs.existsSync(file)) return give.writeHead(404).end();
  give.writeHead(200, { "Content-Type": kinds[path.extname(file)] }).end(fs.readFileSync(file));
});

(async () => {
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] }), problems = [];
  const open = async (options = {}, before) => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, ...options }), page = await context.newPage();
    page.on("pageerror", error => problems.push(String(error))); page.on("response", it => it.status() > 399 && !it.url().includes("favicon") && problems.push(it.url()));
    if (before) await page.addInitScript(before);
    await page.goto(`http://127.0.0.1:${server.address().port}/`); return page;
  };
  const ready = page => page.waitForSelector("#yes:not(:disabled)", { timeout: 15000 }), text = (page, id) => page.textContent(id);
  const close = page => page.context().close();

  const story = async (options, before) => {
    const page = await open(options, before); await ready(page);
    assert.match(await text(page, "#result"), /removes 5,138 files/);
    await page.keyboard.press("y"); await page.waitForSelector("#next:not([hidden])"); assert.match(await text(page, "#ask"), /no shop, no Python/);
    await page.click("#next"); await ready(page); await page.keyboard.press("n"); await page.waitForSelector("#next:not([hidden])"); assert.match(await text(page, "#ask"), /untouched|Thrown away/);
    for (const says of [/removes 40 files/, /22.8 to 79.6 MB/, /changes nothing/]) {
      await page.click("#next"); await ready(page); assert.match(await text(page, "#result"), says); await page.click("#yes"); await page.waitForSelector("#next:not([hidden])");
    }
    assert.match(await text(page, "#ask"), /best month March 2026/);
    await page.click("#enter"); assert.match(await text(page, "#term"), /best 2026-03.*29 ms/); await page.click("#enter");
    await page.click("#order"); await page.waitForFunction(() => /A big order/.test(document.querySelector("#term").textContent));
    await page.click("#enter"); await page.waitForFunction(() => /2026-07/.test(document.querySelector("#term").textContent));
    await page.click("#steps button:nth-child(5)"); assert.match(await text(page, "#fate"), /has not run/);
    await page.click("#steps button:nth-child(6)"); assert.match(await text(page, "#fate"), /exactly once/);
    await close(page);
  };

  // On a phone the maps, what the command did and the buttons are on one screen, at every step, and nothing jumps.
  const fits = async (width, height) => {
    const page = await open({ viewport: { width, height }, isMobile: true, hasTouch: true, reducedMotion: "reduce" }), tall = new Set();
    for (const id of ["yes", "next", "no", "next", "yes", "next", "yes", "next", "yes"]) {
      await page.waitForSelector(id === "next" ? "#next:not([hidden])" : "#yes:not(:disabled)");
      const [end, high] = await page.evaluate(() => [document.querySelector(".act").getBoundingClientRect().bottom + scrollY, document.querySelector("#stage").offsetHeight]);
      assert(end <= height, `on ${width}x${height} the buttons end at ${end}`); tall.add(high); await page.evaluate(id => document.getElementById(id).click(), id);
    }
    if (width >= 360) assert.equal(tall.size, 1, `on ${width}x${height} the page jumps: ${[...tall]}`);
    await close(page);
  };

  const rough = async () => {
    const page = await open();
    for (let n = 0; n < 60; n++) {
      await page.keyboard.press("yn"[n % 2]);
      await page.evaluate(n => { const all = [...document.querySelectorAll("button:not(:disabled):not([hidden])")]; all[n * 7 % all.length].click(); }, n);
      if (n % 6 === 0) await page.setViewportSize({ width: [320, 500, 700, 1024, 1920][n / 6 % 5], height: 700 });
      const over = await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(document.documentElement.scrollWidth - innerWidth))))); assert(over <= 0, `wider than the screen by ${over}`);
      await page.waitForTimeout(40);
    }
    await close(page);
  };

  // On a processor made four times slower, and without a graphics card at all: the browser draws every block itself here.
  const smooth = async (name, options) => {
    const page = await open(options, () => {
      window.long = 0; new PerformanceObserver(list => window.long += list.getEntries().length).observe({ type: "longtask" });
      window.shift = 0; new PerformanceObserver(list => list.getEntries().forEach(it => window.shift += it.value)).observe({ type: "layout-shift", buffered: true });
    });
    const tool = await page.context().newCDPSession(page); await ready(page); await tool.send("Emulation.setCPUThrottlingRate", { rate: 4 });
    const got = await page.evaluate(async () => {
      const blocks = () => {  // how much of the canvas is covered
        map.draw(); const gl = map.gl, all = new Uint8Array(gl.drawingBufferWidth * gl.drawingBufferHeight * 4); gl.readPixels(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight, gl.RGBA, gl.UNSIGNED_BYTE, all);
        let count = 0; for (let n = 3; n < all.length; n += 4) count += all[n] > 200; return count / Math.round(map.shape.cell * map.shape.dpr) ** 2;
      };
      const gaps = [], work = []; let last = 0, on = true; const draw = map.draw.bind(map); map.draw = () => { const from = performance.now(); draw(); work.push(performance.now() - from); };
      const tick = time => { if (last) gaps.push(time - last); last = time; if (on) requestAnimationFrame(tick); }; requestAnimationFrame(tick); window.long = 0;
      map.set({ copy: 0, wipe: 0, build: 0, drop: 0, move: 0 }); const drawn = blocks(); await map.to("copy", 1, 1100); const twice = blocks(); await map.to("wipe", 1, 1900); on = false; delete map.draw;
      const before = map.drawn; await new Promise(done => setTimeout(done, 800));
      gaps.sort((a, b) => a - b); work.sort((a, b) => a - b); const at = (list, part) => +list[Math.floor((list.length - 1) * part)].toFixed(1);
      return { drawn, twice, frames: gaps.length, usual: at(gaps, .5), slow: at(gaps, .95), script: at(work, .95), long: window.long, idle: map.drawn - before, shift: +window.shift.toFixed(3) };
    });
    console.log(name, JSON.stringify(got));
    assert(got.drawn > 5138 * 0.3 && got.drawn < 5138, "the blocks are not there"); assert(Math.abs(got.twice / got.drawn - 2) < 0.01, "the copy is not there");
    assert(got.script < 8, "a frame takes the page too long"); assert.equal(got.idle, 0, "it draws while nothing moves"); assert(got.shift < 0.1, "the page jumps"); await close(page);
  };

  await Promise.all([story(), story({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }), story({ reducedMotion: "reduce" }),
    story({}, () => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (kind, ...rest) { return kind === "webgl" ? null : get.call(this, kind, ...rest); }; }), rough(), fits(390, 664), fits(375, 553), fits(360, 640), fits(320, 568), fits(430, 740), fits(844, 390)]);
  await smooth("a desktop", {}); await smooth("a phone", { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true });
  assert.deepEqual(problems, []); console.log("OK"); await browser.close(); server.close();
})().catch(error => { console.error(error); process.exit(1); });
