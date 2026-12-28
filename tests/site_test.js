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
  const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--font-render-hinting=none"] }), problems = [];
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
    await page.click("#enter"); assert.match(await text(page, "#term"), /best 2026-039 ms/); await page.click("#enter");
    await page.click("#order"); await page.waitForFunction(() => /A big order/.test(document.querySelector("#term").textContent));
    await page.click("#enter"); await page.waitForFunction(() => /2026-07/.test(document.querySelector("#term").textContent));
    await page.click("#steps button:nth-child(5)"); assert.match(await text(page, "#fate"), /has not run/);
    await page.click("#steps button:nth-child(6)"); assert.match(await text(page, "#fate"), /exactly once/);
    await close(page);
  };

  // On a phone the maps, what the command did and the buttons are on one screen, at every step, and nothing jumps.
  const fits = async (width, height) => {
    const page = await open({ viewport: { width, height }, deviceScaleFactor: 2, isMobile: true, hasTouch: true, reducedMotion: "reduce" }), tall = new Set(); let least = Infinity;
    for (const id of ["yes", "next", "no", "next", "yes", "next", "yes", "next", "yes"]) {
      await page.waitForSelector(id === "next" ? "#next:not([hidden])" : "#yes:not(:disabled)");
      const [end, high] = await page.evaluate(() => [document.querySelector(".act").getBoundingClientRect().bottom + scrollY, document.querySelector("#stage").offsetHeight]);
      least = Math.min(least, await page.evaluate(() => {
        const says = document.querySelector(".says"), inside = document.createRange();
        return Math.floor(Math.min(...[...says.querySelectorAll("p:not(.path)")].filter(it => it.offsetWidth).map(it => { inside.selectNodeContents(it); return says.clientWidth - inside.getBoundingClientRect().width; })));
      }));
      assert(end <= height, `on ${width}x${height} the buttons end at ${end}`); tall.add(high); await page.evaluate(id => document.getElementById(id).click(), id);
    }
    // Another phone draws the same letters a little wider: a line that only just fits here takes two there.
    if (width >= 360) assert(least >= 8, `on ${width}x${height} a line has ${least} px to spare`);
    if (width >= 360) assert.equal(tall.size, 1, `on ${width}x${height} the page jumps: ${[...tall]}`);
    await close(page);
  };

  // Answered by the keyboard alone: whoever does is never left without a place, and a key held down is one answer.
  const byKeys = async () => {
    const page = await open(), on = () => page.evaluate(() => document.activeElement.id), is = id => page.waitForFunction(id => document.activeElement.id === id, id);
    await ready(page); await page.focus("#no"); await page.keyboard.press("Enter"); await is("next");
    await page.keyboard.press("Enter"); await is("no"); assert.match(await text(page, "#result"), /removes 40 files/);
    await page.keyboard.press("Tab"); await page.keyboard.down("Enter"); const hold = async () => { await page.keyboard.down("Enter"); await page.waitForTimeout(30); };
    for (const until = Date.now() + 20000; Date.now() < until && await on() !== "next";) await hold();
    for (let n = 0; n < 20; n++) await hold();
    await page.keyboard.up("Enter"); assert.equal(await on(), "next"); assert.match(await text(page, "#ask"), /12 ms later/);
    await page.focus("#order"); await page.keyboard.press("Enter"); assert.equal(await on(), "enter"); await page.waitForTimeout(600);
    await page.keyboard.press("Enter"); await page.waitForFunction(() => /2026-07/.test(document.querySelector("#term").textContent)); assert.equal(await on(), "enter");
    // Elsewhere on the page y and n are only letters; and who clicks is not moved about.
    await page.click("#next"); await ready(page); assert.notEqual(await on(), "no");
    await page.evaluate(() => { document.querySelector("#copy").focus({ preventScroll: true }); scrollTo(0, 0); }); await page.keyboard.press("n"); await page.waitForTimeout(100);
    assert.equal(await page.isDisabled("#yes"), false);
    // The mark of where one is stands out from what is behind it.
    const light = color => { const [r, g, b] = color.match(/[\d.]+/g).map(it => (it /= 255) <= .04045 ? it / 12.92 : ((it + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
    for (const id of ["yes", "enter", "play", "copy"]) {
      const [ring, behind] = await page.evaluate(id => {
        document.getElementById(id).focus(); let it = document.getElementById(id).parentElement; while (it && getComputedStyle(it).backgroundColor === "rgba(0, 0, 0, 0)") it = it.parentElement;
        return [getComputedStyle(document.getElementById(id)).outlineColor, getComputedStyle(it).backgroundColor];
      }, id), [low, high] = [light(ring), light(behind)].sort((a, b) => a - b);
      assert((high + .05) / (low + .05) > 3, `${id}: ${ring} on ${behind}`);
    }
    await close(page);
  };

  // Without motion the next button is there at once: the second half of a double click is not for it.
  const twice = async () => {
    const page = await open({ reducedMotion: "reduce" }); await ready(page); await page.dblclick("#no"); await page.waitForTimeout(100);
    assert.equal(await page.isVisible("#next"), true); assert.match(await text(page, "#ask"), /untouched/); await close(page);
  };

  // The graphics card is taken away, for good or for a while; another screen has other pixels; and a bump under the pointer goes down.
  const upset = async () => {
    // Playwright's change of the pixels sends no event, so the page's question is kept, to be answered by hand.
    const page = await open({}, () => { const ask = window.matchMedia.bind(window); window.asked = []; window.matchMedia = what => { const it = ask(what); if (/resolution/.test(what)) asked.push(it); return it; }; });
    const tool = await page.context().newCDPSession(page); await ready(page);
    const blocks = () => page.evaluate(() => { const it = map.canvas, pen = Object.assign(document.createElement("canvas"), { width: it.width, height: it.height }).getContext("2d"); map.draw(); pen.drawImage(it, 0, 0);
      let count = 0; const all = pen.getImageData(0, 0, it.width, it.height).data; for (let n = 3; n < all.length; n += 4) count += all[n] > 200; return count; });
    assert(await blocks() > 3000); const wide = await page.evaluate(() => map.canvas.width);
    await tool.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 2, mobile: false });
    for (let n = 1; n < 3; n++) { await page.evaluate(() => asked.at(-1).dispatchEvent(new Event("change"))); assert.equal(await page.evaluate(() => asked.length), n + 1); }
    assert.equal(await page.evaluate(() => map.canvas.width), wide * 2);
    await page.evaluate(() => { map.hover(200, 100); map.leave(); map.set({ copy: 1 }); }); assert.equal(await page.evaluate(() => map.now.near), 0);
    await page.evaluate(() => { window.card = map.gl.getExtension("WEBGL_lose_context"); card.loseContext(); }); await page.waitForTimeout(200);
    await page.evaluate(() => card.restoreContext()); await page.waitForTimeout(300); assert(await blocks() > 3000); assert(await page.evaluate(() => !!map.gl));
    await page.evaluate(() => card.loseContext()); await page.waitForTimeout(3400); assert(await blocks() > 3000, "the map stays empty"); assert(await page.evaluate(() => !map.gl));
    await close(page);
  };

  const without = async () => {
    const page = await open({ javaScriptEnabled: false }); assert(await page.isVisible("#stage a[href*=readme]")); assert(!await page.isVisible("#yes")); assert(await page.isVisible("#code")); await close(page);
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
    story({}, () => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (kind, ...rest) { return kind === "webgl" ? null : get.call(this, kind, ...rest); }; }), rough(), byKeys(), twice(), upset(), without(), fits(390, 664), fits(375, 553), fits(360, 640), fits(320, 568), fits(430, 740), fits(844, 390)]);
  await smooth("a desktop", {}); await smooth("a phone", { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true });
  assert.deepEqual(problems, []); console.log("OK"); await browser.close(); server.close();
})().catch(error => { console.error(error); process.exit(1); });
