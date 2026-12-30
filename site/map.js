// The disk map: 5,138 files as blocks, in the machine and in its copy. All motion is worked out on the graphics card from a
// handful of numbers, so a frame costs the page almost nothing, and no frame is drawn when nothing moves.
const Files = 5138, Shop = 45, Build = 40;  // of the 5,138, 45 are in /shop, and 40 of those in /shop/build

class DiskMap {
  constructor(canvas, placed) {
    this.canvas = canvas; this.placed = placed;
    // copy: the copy comes out of the machine. wipe, build: its files go. drop: it is thrown away. move: it takes the machine's place.
    this.now = { copy: 0, wipe: 0, build: 0, drop: 0, move: 0, grown: 0, growing: 0, near: 0, ring: 0 }; this.touch = [0, 0];
    this.had = false;  // the build files are gone from the machine itself
    this.moves = new Set(); this.frame = 0; this.drawn = 0;
    this.seed = Float32Array.from({ length: Files }, (_, n) => (Math.sin(n * 127.1) * 43758.5453) % 1).map(Math.abs);
    this.gl = canvas.getContext("webgl", { alpha: true, antialias: false, powerPreference: "low-power" });
    canvas.addEventListener("webglcontextlost", event => { event.preventDefault(); this.wait(); });
    canvas.addEventListener("webglcontextrestored", () => { clearTimeout(this.lost); if (!this.gl) return; if (!this.setup()) this.plainly(); this.fit(); });
    if (!this.gl || !this.setup()) this.plainly();
    this.resized = new ResizeObserver(() => this.fit()); this.fit(); this.resized.observe(this.canvas.parentElement);
    // On another screen, or zoomed, the pixels are others though the page may be as large.
    const finer = () => matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener("change", () => { this.fit(); finer(); }, { once: true }); finer();
  }

  // No graphics card to be had, or one that will not take this: a canvas of its own, drawn plainly.
  plainly() { const plain = this.canvas.cloneNode(); this.gl = null; this.canvas.replaceWith(plain); this.canvas = plain; this.flat = plain.getContext("2d"); }

  // The browser took the graphics card away. It mostly gives it back soon; if it does not while the page is looked at, it goes on without.
  wait() { clearTimeout(this.lost); this.lost = setTimeout(() => { if (document.hidden) return this.wait(); this.plainly(); this.fit(); }, 3000); }

  setup() {
    const gl = this.gl, make = (type, text) => { const it = gl.createShader(type); gl.shaderSource(it, text); gl.compileShader(it); return it; };
    const program = this.program = gl.createProgram();
    gl.attachShader(program, make(gl.VERTEX_SHADER, `
      attribute vec2 home; attribute float seed; attribute float kind; attribute float light;
      uniform vec2 size, a, b, touch; uniform mediump float shade; uniform float columns, cell, side, copy, wipe, build, drop, move, had, grown, growing, near, ring;
      varying vec4 paint; varying vec4 look;  // look: cosine and sine of its turn, how much light and shadow it has, and how much of its side is seen
      float ease(float t) { t = clamp(t, 0., 1.); return t * t * (3. - 2. * t); }
      // Each block starts a little later than the one before it: spread is how much of the time that takes.
      float late(float t, float when, float spread) { return ease((t - when * spread) / (1. - spread)); }
      void main() {
        vec2 in_a = a + (home + .5) * cell, in_b = b + (home + .5) * cell, at = in_a;
        float across = clamp(home.x / columns, 0., 1.), big = 1., up = 0., turn = 0., heat = 0., other = fract(seed * 7.31);
        vec3 plain = mix(vec3(.50, .60, 1.), vec3(.97, .98, 1.), light), shop = vec3(1., .84, .04);
        vec3 tone = kind > .5 ? shop : plain; float seen = 1., built = kind > 1.5 && kind < 2.5 ? 1. : 0.;
        if (side > .5) {
          float t = late(copy, seed * .4 + across * .6, .55), fly = sin(t * 3.1416);
          at = mix(in_a, in_b, t); up = fly * (.5 + other); turn = (seed - .5) * 5. * fly;
          seen = step(.001, copy);
          float hit = late(wipe, clamp(length(home) * cell / 700., 0., 1.) * .7 + seed * .3, .7);
          hit = max(hit, built * late(build, seed, .4));
          // It goes white hot, then red; it is thrown up a little, and falls, turning.
          heat = hit; at.x += (seed - .5) * hit * cell * 22.; at.y += (hit * hit * (14. + 30. * other) - hit * 9. * seed) * cell;
          turn += (other - .5) * 11. * hit; big *= (1. + .5 * sin(min(hit * 4., 1.) * 3.1416)) * (1. - ease((hit - .3) / .7));
          float off = late(drop, seed, .5); big *= 1. - off; turn += (seed - .5) * 6. * off; at += (vec2(seed, other) - .5) * off * cell * 16.;
          float back = late(move, seed * .3 + across * .7, .4); at = mix(at, in_a, back); up += sin(back * 3.1416) * (.5 + other);
          if (kind > 2.5) { big *= 1. + max(grown, growing) * .87; up += sin(growing * 3.1416) * .5; }
        } else {
          big *= 1. - late(move, seed, .5); if (kind > 2.5) big *= 1. + grown * .87;
          up += sin(late(copy, seed * .4 + across * .6, .55) * 3.1416) * .22;  // it is lifted a little as it is read
        }
        big *= 1. - built * had;
        // Near the pointer blocks rise; from where it was pressed, or where a copy lands, a wave goes out.
        float far = distance(at, touch), wave = far / (cell * 90.) - ring * 1.25;
        up += near * .55 * exp(-far * far / (cell * cell * 60.)) + step(.001, ring) * (1. - ring) * .8 * exp(-wave * wave * 220.);
        tone = mix(tone, vec3(1.), clamp(up * .55, 0., .6));
        tone = mix(tone, vec3(1., .96, .74), clamp(heat * 9., 0., 1.)); tone = mix(tone, vec3(1., .294, .169), clamp(heat * 6. - .7, 0., 1.));
        paint = vec4(tone, seen); at.y -= up * cell * 5.;
        if (shade > .5) { at += vec2(up * 3., up * 9.) * cell; paint = vec4(.02, .04, .22, seen * .34 * clamp(up * 4., 0., 1.)); }
        float glow = 0.;
        if (shade > 1.5) {  // instead of a shadow, what burns throws light: it is added to what lies below
          glow = smoothstep(.04, .2, heat) * (1. - smoothstep(.35, .85, heat)); big = 4.6 * step(.01, glow); turn = 0.; up = 0.; paint = vec4(vec3(1., .30, .07) * glow * .5, seen * step(.01, glow));
        }
        big *= 1. + up * .75; turn += up * (other - .5) * .5;
        float turned = step(.01, abs(turn)), wide = max(floor(cell * .8), 1.) * big;
        look = vec4(cos(turn), sin(turn), clamp((wide - 2.5) * .5, 0., 1.), clamp((wide - 4.) * .3, 0., 1.)); if (turned < .5) look.xy = vec2(0.);
        gl_Position = vec4(at / size * 2. - 1., 0., 1.); gl_Position.y *= -1.;
        gl_PointSize = wide * (turned > .5 ? (abs(look.x) + abs(look.y)) * 1.04 : 1.);  // no larger than the turned square needs
        if (big < .02 || paint.a < .01) gl_Position = vec4(2., 2., 0., 1.);
      }`));
    gl.attachShader(program, make(gl.FRAGMENT_SHADER, `
      precision mediump float; varying vec4 paint; varying vec4 look; uniform mediump float shade;
      void main() {
        vec2 at = gl_PointCoord - .5; float cover = 1., side = 0.;
        if (shade > 1.5) { float fall = max(0., 1. - dot(at, at) * 4.); gl_FragColor = vec4(paint.rgb * fall * fall, 0.); return; }
        if (look.x != 0. || look.y != 0.) {  // turned: the square is found within a larger one, with soft edges
          at = vec2(at.x * look.x + at.y * look.y, at.y * look.x - at.x * look.y) * (abs(look.x) + abs(look.y)) * 1.04;
          cover = 1. - smoothstep(.44, .52, max(abs(at.x), abs(at.y)));
          side = look.w * max(smoothstep(.16, .22, at.y), .55 * smoothstep(.2, .26, at.x));  // a turning block shows two of its sides
        }
        // The light comes from the upper left.
        vec3 tone = paint.rgb * (1. - (at.x + at.y) * .42 * look.z * (1. - shade)) * (1. - vec3(.52, .46, .26) * side); float strong = paint.a * cover;
        gl_FragColor = vec4(min(tone, 1.) * strong, strong);
      }`));
    gl.linkProgram(program); if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) return false;
    gl.useProgram(program); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.spot = {}; for (const name of ["size", "a", "b", "columns", "cell", "side", "shade", "touch", "had", ...Object.keys(this.now)]) this.spot[name] = gl.getUniformLocation(program, name);
    this.buffer = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    ["home", "seed", "kind", "light"].forEach((name, n) => { const at = gl.getAttribLocation(program, name); gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, n ? 1 : 2, gl.FLOAT, false, 20, [0, 8, 12, 16][n]); });
    return true;
  }

  // Lays both maps out side by side for the room there is.
  fit() {
    // The canvas is as tall as the maps need and no more, for its size is what a frame costs; `over` is room to fly on each side.
    const over = 26, wide = this.canvas.parentElement.clientWidth, high = this.canvas.parentElement.clientHeight; if (!wide || high <= 0) return;
    const dpr = Math.min(devicePixelRatio || 1, 2), label = 30, gap = Math.max(14, wide * .05)
    const edge = 7, w = (wide - gap) / 2 - 2 * edge, h = high - label - edge;
    // Whole pixels of the screen, so that all blocks and all gaps look alike.
    const holds = cell => Math.floor(w / cell) * Math.floor(h / cell) >= Files + 21;  // 21: the gap around the shop
    let cell = Math.ceil(Math.sqrt(w * h / Files) * dpr) / dpr; while (cell > 1 / dpr && !holds(cell)) cell -= 1 / dpr;
    const columns = Math.floor(w / cell);
    const tall = Math.ceil((Files + 21) / columns) * cell, below = label + tall + edge;
    this.shape = { over, dpr, cell, wide: columns * cell, high: tall, a: [edge, over + label], b: [Math.round((wide + gap) / 2) + edge, over + label] };
    this.shape.spare = Math.floor(high - below);  // what whole pixels leave unused, for the page to close up
    const full = high - this.shape.spare + 2 * over; this.canvas.style.height = `${full}px`; this.canvas.width = Math.round(wide * dpr); this.canvas.height = Math.round(full * dpr);
    // The shop's files stand together in the corner: 9 across, 5 down. The rest fills what is left, row by row.
    const data = this.data = new Float32Array(Files * 5); let at = 0;
    // Files lie in drifts, some lighter, some darker, and the light falls in from the upper left.
    const light = (x, y, seed) => Math.min(1, Math.max(0, .66 + Math.sin(x * .13 + Math.sin(y * .19) * 1.6) * Math.sin(y * .16 + x * .045) * .3 + (seed - .5) * .42 - x / columns * .16));
    const put = (x, y, kind) => { data.set([x, y, this.seed[at], kind, light(x, y, this.seed[at])], at * 5); at++; };
    const rest = []; for (let y = 0; rest.length < Files - Shop; y++) for (let x = 0; x < columns && rest.length < Files - Shop; x++) if (x > 9 || y > 5) rest.push([x, y]);
    let dice = 7; const roll = () => (dice = Math.imul(dice, 1103515245) + 12345 >>> 0) / 2 ** 32;  // not `seed`, which says when each block moves
    for (let n = rest.length - 1; n > 0; n--) { const other = roll() * (n + 1) | 0; [rest[n], rest[other]] = [rest[other], rest[n]]; }
    for (const [x, y] of rest) put(x, y, 0);
    for (let n = Shop - 1; n >= 0; n--) put(n % 9, Math.floor(n / 9), n < Build ? 2 : n === Build ? 3 : 1);
    if (this.gl) { this.gl.viewport(0, 0, this.canvas.width, this.canvas.height); this.gl.bufferData(this.gl.ARRAY_BUFFER, data, this.gl.STATIC_DRAW); }
    this.placed(this.shape); this.draw();
  }

  draw() {
    if (!this.shape) return;
    const { dpr, cell, a, b } = this.shape, gl = this.gl, now = this.now; this.drawn++;
    if (!gl) return this.still();
    if (gl.isContextLost()) return;
    const set = (name, value) => gl.uniform1f(this.spot[name], value);
    gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniform2f(this.spot.size, this.canvas.width, this.canvas.height); gl.uniform2f(this.spot.a, a[0] * dpr, a[1] * dpr); gl.uniform2f(this.spot.b, b[0] * dpr, b[1] * dpr);
    set("cell", cell * dpr); set("columns", this.shape.wide / cell); set("had", this.had ? 1 : 0); for (const name in now) set(name, now[name]);
    gl.uniform2f(this.spot.touch, this.touch[0] * dpr, this.touch[1] * dpr);
    // The blocks are in no order, so the first of them are a fair share: two in five cast a shadow, which looks the same.
    const pass = (side, shade) => { if (shade && this.plain) return; set("side", side); set("shade", shade); gl.drawArrays(gl.POINTS, 0, shade > 1 ? Files / 7 | 0 : shade ? Files * .4 | 0 : Files); };
    const aloft = ["copy", "wipe", "build", "move", "growing"].some(name => now[name] > 0 && now[name] < 1), felt = now.near > 0 || now.ring > 0;
    if (felt) pass(0, 1);
    pass(0, 0);
    if (now.copy > 0) { const burns = now.wipe > 0 && now.wipe < 1 || now.build > 0 && now.build < 1; if (aloft && !burns || felt) pass(1, 1); pass(1, 0); if (burns) pass(1, 2); }
  }

  // Without WebGL: the same picture, without what lies between.
  still() {
    const pen = this.flat, { dpr, cell, a, b } = this.shape, now = this.now;
    pen.setTransform(dpr, 0, 0, dpr, 0, 0); pen.clearRect(0, 0, this.canvas.width, this.canvas.height);
    for (const [side, from] of [[0, a], [1, now.move > .5 ? a : b]]) {
      if (side ? now.copy < .5 || now.drop > .5 : now.move > .5) continue;
      for (let n = 0; n < Files; n++) {
        const [x, y, , kind] = this.data.subarray(n * 5, n * 5 + 4);
        if (kind === 2 && (this.had || side && now.build > .5) || side && now.wipe > .5) continue;
        pen.fillStyle = kind ? "#ffd60a" : "#ccd9ff"; pen.fillRect(from[0] + x * cell, from[1] + y * cell, cell * .74, cell * .74);
      }
    }
  }

  // Takes a number to where it should be, in so many milliseconds. One loop draws for all of them, and ends with the last.
  to(name, value, ms) {
    if (calm.matches || !ms) { this.now[name] = value; this.draw(); return Promise.resolve(); }
    return new Promise(done => {
      this.moves.add({ name, from: this.now[name], value, ms, began: performance.now(), done });
      if (!this.frame) this.frame = requestAnimationFrame(time => this.step(time));
    });
  }

  // Should frames come late, it gives up its shadows, for as long as the page is open.
  watch(time) {
    const gap = time - this.last; this.last = time; if (gap > 250) return;
    this.late = Math.max(0, (this.late || 0) + (gap > 21 ? 1 : -.2)); if (this.late < 3) return;
    this.plain = true;
  }

  step(time) {
    this.frame = 0; this.watch(time);
    for (const it of this.moves) {
      const part = Math.min(1, Math.max(0, (time - it.began) / it.ms)); this.now[it.name] = it.from + (it.value - it.from) * part;
      if (part === 1) { this.moves.delete(it); it.done(); }
    }
    this.draw(); if (!this.moves.size) this.last = -1e9;
    if (this.moves.size) this.frame = requestAnimationFrame(next => this.step(next));
  }

  // A wave from a place in the canvas. Blocks rise where the pointer is, and only its moves are drawn.
  wave(x, y) { this.touch = [x, y]; this.now.ring = 0; for (const it of this.moves) if (it.name === "ring") this.moves.delete(it); return calm.matches ? 0 : this.to("ring", 1, 900).then(() => { this.now.ring = 0; this.draw(); }); }
  hover(x, y) {
    if (calm.matches || this.now.ring) return; this.touch = [x, y]; for (const it of this.moves) if (it.name === "near") this.moves.delete(it); this.now.near = 1;
    if (!this.frame) this.frame = requestAnimationFrame(time => this.step(time));
  }
  leave() { if (this.now.near) this.to("near", 0, 300); }

  set(values) { for (const it of this.moves) { if (it.name === "near") this.now.near = it.value; it.done(); } this.moves.clear(); Object.assign(this.now, values); this.draw(); }
}
const calm = matchMedia("(prefers-reduced-motion: reduce)");
