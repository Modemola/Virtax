// Bots that use every part of the demo page at random, for some minutes, each on another kind of screen. Looks for errors,
// for a page that is stuck, and for memory, nodes, listeners, timers or buffers that only ever grow.
//     node tests/site_soak.js [minutes] [seed]        needs Playwright. SITE=folder tests another copy of the page
const { chromium } = require("playwright"), http = require("http"), fs = require("fs"), path = require("path");
const minutes = +process.argv[2] || 1, first = +process.argv[3] || Date.now() % 1e6, site = process.env.SITE || path.join(__dirname, "../site");
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".jpg": "image/jpeg" };
const server = http.createServer((ask, answer) => {
  const file = path.join(site, ask.url === "/" ? "index.html" : path.normalize(ask.url.split("?")[0]));
  fs.readFile(file, (error, data) => error ? answer.writeHead(404).end() : answer.writeHead(200, { "Content-Type": types[path.extname(file)] || "" }).end(data));
});
const sleep = ms => new Promise(done => setTimeout(done, ms));
const phone = { isMobile: true, hasTouch: true, deviceScaleFactor: 2 };
const bots = [
  ["desktop", { viewport: { width: 1280, height: 800 } }],
  ["phone", { viewport: { width: 390, height: 664 }, ...phone }],
  ["small phone, dark", { viewport: { width: 320, height: 568 }, ...phone, colorScheme: "dark" }],
  ["less motion", { viewport: { width: 1024, height: 768 }, reducedMotion: "reduce" }],
  ["no graphics card", { viewport: { width: 820, height: 1100 } }, "flat"],
];

// Counts what the page takes and never gives back. Runs before the page's own code.
function count(flat) {
  const now = window.taken = { timers: 0, frames: 0, buffers: 0, programs: 0, shaders: 0 };
  const { setTimeout: later, clearTimeout: never, requestAnimationFrame: frame, cancelAnimationFrame: none } = window, timers = new Set(), frames = new Set();
  window.setTimeout = (run, ...rest) => { const id = later(() => { timers.delete(id); now.timers = timers.size; run(); }, ...rest); timers.add(id); now.timers = timers.size; return id; };
  window.clearTimeout = id => { timers.delete(id); now.timers = timers.size; never(id); };
  window.requestAnimationFrame = run => { const id = frame(time => { frames.delete(id); now.frames = frames.size; run(time); }); frames.add(id); now.frames = frames.size; return id; };
  window.cancelAnimationFrame = id => { frames.delete(id); now.frames = frames.size; none(id); };
  if (flat) { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (kind, ...rest) { return kind === "webgl" ? null : get.call(this, kind, ...rest); }; return; }
  for (const what of ["Buffer", "Program", "Shader"]) { const name = what.toLowerCase() + "s", make = WebGLRenderingContext.prototype[`create${what}`]; WebGLRenderingContext.prototype[`create${what}`] = function (...all) { now[name]++; return make.apply(this, all); }; }
}

(async () => {
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--js-flags=--expose-gc"] });
  const at = `http://127.0.0.1:${server.address().port}/`, problems = [], end = Date.now() + minutes * 6e4;
  console.log(`${bots.length} bots, ${minutes} min, seed ${first}`);

  await Promise.all(bots.map(async ([name, options, flat], number) => {
    let dice = first + number * 7919; const random = below => (dice = Math.imul(dice ^ dice >>> 15, 0x2c1b3c6d) + 0x9e3779b9 | 0, (dice >>> 8) % below), pick = all => all[random(all.length)];
    const context = await browser.newContext({ ...options, permissions: ["clipboard-write"] }), page = await context.newPage(), done = {}, last = []; let leaving = false;
    const wrong = what => { if (problems.length < 20) problems.push(`${name}: ${what}\n    after: ${last.slice(-12).join(", ")}`); };
    page.on("pageerror", error => wrong(`error: ${error.stack}`)); page.on("console", said => { if (["error", "warning"].includes(said.type()) && !/GPU stall|GL Driver Message/.test(said.text())) wrong(`console: ${said.text()}`); });
    page.on("requestfailed", ask => { if (ask.url().startsWith(at) && !leaving) wrong(`not loaded: ${ask.url()}`); }); page.on("response", got => { if (got.status() >= 400 && !got.url().endsWith("favicon.ico")) wrong(`${got.status()} for ${got.url()}`); });
    await context.route(url => !url.href.startsWith(at), route => route.fulfill({ status: 204 }));  // a link that leads away leads nowhere
    await page.addInitScript(count, flat); await page.addInitScript(() => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (kind, ...rest) { const it = get.call(this, kind, ...rest); if (it && kind === "webgl") window.card = it; return it; }; });
    await page.goto(at); const inside = await context.newCDPSession(page); await inside.send("Performance.enable");
    const sizes = [options.viewport, { width: options.viewport.height, height: options.viewport.width }, { width: options.viewport.width + 37, height: options.viewport.height - 41 }];

    const acts = {
      // Any button there is, those further down too, and now and then twice at once.
      button: async () => { const what = await page.evaluate(([one, twice]) => { const all = [...document.querySelectorAll("button")].filter(it => !it.disabled && !it.hidden && getComputedStyle(it).visibility !== "hidden"); const it = all[one % all.length]; if (!it) return; it.click(); if (twice) it.click(); return it.id || it.textContent; }, [random(1000), !random(5)]); done[`button ${what}`] = (done[`button ${what}`] || 0) + 1; },
      story: () => page.evaluate(key => { const next = document.getElementById("next"); if (!next.hidden) next.click(); else document.getElementById(key).click(); }, pick(["no", "yes"])),
      key: () => page.keyboard.press(pick(["y", "n", "Y", "Tab", "Tab", "Enter", "Space", "Control+y", "Escape", "Shift+Tab"])),
      pointer: async () => { const box = await page.evaluate(() => { const it = document.getElementById("map").getBoundingClientRect(); return [it.x, it.y, it.width, it.height]; }), x = box[0] + random(1000) / 1000 * box[2], y = box[1] + random(1000) / 1000 * box[3]; if (y < 1) return; if (options.hasTouch) await page.touchscreen.tap(x, y); else { await page.mouse.move(x, y, { steps: 1 + random(8) }); if (!random(3)) await page.mouse.click(x, y); if (!random(3)) await page.mouse.move(1, 1); } },
      scroll: () => page.evaluate(part => scrollTo(0, part * document.documentElement.scrollHeight), random(100) / 100),
      resize: () => page.setViewportSize(pick(sizes)),
      motion: () => page.emulateMedia({ reducedMotion: pick(["reduce", "no-preference"]) }),
      scheme: () => page.emulateMedia({ colorScheme: pick(["dark", "light"]) }),
      link: () => page.evaluate(n => { const all = document.querySelectorAll('nav a[href^="#"]'); all[n % all.length].click(); }, random(9)),
      // The graphics card is taken away, as a phone does with a page in the background, and given back.
      card: async () => { if (flat || random(4)) return; await page.evaluate(ms => new Promise(back => { const it = window.taking ||= card.getExtension("WEBGL_lose_context"); if (card.isContextLost()) return back(); it.loseContext(); setTimeout(() => { it.restoreContext(); setTimeout(back, 60); }, ms); }), random(300)); },
      away: async () => { if (random(5)) return; leaving = true; await page.goto(`${at}fonts/README.md`); await sleep(random(300)); await page.goBack({ waitUntil: "load" }); leaving = false; },
      wait: () => sleep(random(1500)),
    };
    const often = ["button", "button", "button", "story", "story", "story", "key", "key", "pointer", "scroll", "resize", "motion", "scheme", "link", "card", "away", "wait"];

    // Left alone, the page comes to rest: something can be pressed, nothing is drawn, no timer runs on.
    const rests = async () => {
      let is; for (let n = 0; n < 50; n++) {
        is = await page.evaluate(() => ({ open: !document.getElementById("next").hidden || !document.getElementById("yes").disabled, enter: !document.getElementById("enter").disabled, moves: map.moves.size, frame: map.frame, ...taken,
          wide: document.documentElement.scrollWidth - innerWidth, rows: document.getElementById("result").children.length, a: getComputedStyle(document.getElementById("plateA")).width, bad: Object.values(map.now).some(it => !(it >= 0 && it <= 1)) }));
        if (is.open && is.enter && !is.moves && !is.frames && !is.timers) break; await sleep(300);
      }
      if (!is.open) wrong("neither yes, no nor next can be pressed"); if (!is.enter) wrong("Enter cannot be pressed"); if (is.moves || is.frames) wrong(`it never stops drawing: ${JSON.stringify(is)}`);
      if (is.timers) wrong(`${is.timers} timers run on`); if (is.wide > 0) wrong(`${is.wide}px wider than the screen`); if (is.bad) wrong("a number of the map is out of its range");
      if (!flat && !await page.evaluate(() => { map.draw(); const at = new Uint8Array(4 * card.drawingBufferWidth * card.drawingBufferHeight); card.readPixels(0, 0, card.drawingBufferWidth, card.drawingBufferHeight, card.RGBA, card.UNSIGNED_BYTE, at); return at.some(it => it) || map.now.wipe === 1 || card.isContextLost(); })) wrong("the map is empty");
    };
    const measure = async () => {
      await page.emulateMedia({ reducedMotion: options.reducedMotion || "no-preference" }); await rests();
      for (let n = 0; n < 3; n++) await inside.send("HeapProfiler.collectGarbage");
      const { metrics } = await inside.send("Performance.getMetrics"), of = key => metrics.find(it => it.name === key).value;
      return { kb: Math.round(of("JSHeapUsedSize") / 1024), nodes: of("Nodes"), listeners: of("JSEventListeners"), ...await page.evaluate(() => ({ buffers: taken.buffers, programs: taken.programs, drawn: map.drawn })) };
    };

    const seen = []; let acted = 0, next = 0;
    while (Date.now() < end) {
      if (Date.now() >= next) { seen.push(await measure()); next = Date.now() + Math.max(8000, minutes * 6e4 / 12); }
      const what = pick(often); last.push(what); if (last.length > 30) last.shift(); acted++; done[what] = (done[what] || 0) + 1;
      try { await acts[what](); } catch (error) { wrong(`${what}: ${error.message.split("\n")[0]}`); if (problems.length > 10) break; }
      if (random(3)) await sleep(random(250));
    }
    seen.push(await measure());
    console.log(`${name}: ${acted} acts, ${seen.at(-1).drawn} frames\n  ${Object.entries(done).filter(([it]) => it.startsWith("button")).map(([it, n]) => `${it.slice(7)} ${n}`).join(", ")}\n  kB ${seen.map(it => it.kb).join(" ")}\n  nodes ${seen.map(it => it.nodes).join(" ")}\n  listeners ${seen.map(it => it.listeners).join(" ")}, buffers ${seen.at(-1).buffers}`);
    // The first measure is of a page nothing was done to yet: what counts is from the second on.
    if (seen.length > 4) for (const [what, most] of [["kb", 400], ["nodes", 150], ["listeners", 5]]) {
      const half = seen.slice(1), early = Math.max(...half.slice(0, Math.ceil(half.length / 2)).map(it => it[what])), late = Math.min(...half.slice(Math.ceil(half.length / 2)).map(it => it[what]));
      if (late > early + most) wrong(`${what} only grow: ${seen.map(it => it[what]).join(" ")}`);
    }
    await context.close();
  }));
  await browser.close(); server.close();
  if (problems.length) { console.log(`\n${problems.length} problems:\n${problems.join("\n")}`); process.exit(1); }
  console.log("OK");
})().catch(error => { console.error(error); process.exit(1); });
