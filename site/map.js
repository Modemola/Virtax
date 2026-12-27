// The disk map: 5,138 files as blocks, in the machine and in its copy. All motion is worked out on the graphics card from a
// handful of numbers, so a frame costs the page almost nothing, and no frame is drawn when nothing moves.
const Files = 5138, Shop = 45, Build = 40;  // of the 5,138, 45 are in /shop, and 40 of those in /shop/build

class DiskMap {
  constructor(canvas, placed) {
    this.canvas = canvas; this.placed = placed;
    // copy: the copy comes out of the machine. wipe, build: its files go. drop: it is thrown away. move: it takes the machine's place.
    this.now = { copy: 0, wipe: 0, build: 0, drop: 0, move: 0, grown: 0, growing: 0 };
    this.had = false;  // the build files are gone from the machine itself
    this.moves = new Set(); this.frame = 0; this.drawn = 0;
    this.seed = Float32Array.from({ length: Files }, (_, n) => (Math.sin(n * 127.1) * 43758.5453) % 1).map(Math.abs);
    this.gl = canvas.getContext("webgl", { alpha: true, antialias: false, powerPreference: "low-power" });
    if (this.gl) this.setup(); else this.flat = canvas.getContext("2d");
    canvas.addEventListener("webglcontextlost", event => event.preventDefault());
    canvas.addEventListener("webglcontextrestored", () => { this.setup(); this.fit(); });
    this.resized = new ResizeObserver(() => this.fit()); this.fit(); this.resized.observe(canvas);
  }

  setup() {
    const gl = this.gl, make = (type, text) => { const it = gl.createShader(type); gl.shaderSource(it, text); gl.compileShader(it); return it; };
    const program = this.program = gl.createProgram();
    gl.attachShader(program, make(gl.VERTEX_SHADER, `
      attribute vec2 home; attribute float seed; attribute float kind;
      uniform vec2 size, a, b; uniform float cell, side, copy, wipe, build, drop, move, had, grown, growing;
      varying vec4 paint;
      float ease(float t) { t = clamp(t, 0., 1.); return t * t * (3. - 2. * t); }
      // Each block starts a little later than the one before it: spread is how much of the time that takes.
      float late(float t, float when, float spread) { return ease((t - when * spread) / (1. - spread)); }
      void main() {
        vec2 in_a = a + (home + .5) * cell, in_b = b + (home + .5) * cell, at = in_a;
        float across = home.x * cell / max(1., abs(b.x - a.x) + abs(b.y - a.y)), big = 1.;
        vec3 plain = vec3(.80, .85, 1.), shop = vec3(1., .84, .04), red = vec3(1., .294, .169);
        paint = vec4(kind > .5 ? shop : plain, 1.);
        float gone = kind > 1.5 && kind < 2.5 ? had : 0.;
        if (side > .5) {
          float t = late(copy, seed * .4 + across * .6, .55);
          at = mix(in_a, in_b, t) + vec2(0., -sin(t * 3.1416) * cell * (2. + 9. * seed));
          paint.a = step(.001, copy);
          float hit = late(wipe, clamp(length(home) * cell / 700., 0., 1.) * .7 + seed * .3, .7);
          if (kind > 1.5 && kind < 2.5) hit = max(hit, late(build, seed, .4));
          paint.rgb = mix(paint.rgb, red, clamp(hit * 5., 0., 1.));
          at.y += hit * hit * cell * (6. + 26. * seed); at.x += (seed - .5) * hit * cell * 14.; big *= 1. - ease((hit - .35) / .65);
          float off = late(drop, seed, .5); big *= 1. - off; at += (vec2(seed, fract(seed * 7.)) - .5) * off * cell * 10.;
          at = mix(at, in_a, late(move, seed * .3 + across * .7, .4));
          if (kind > 2.5) big *= 1. + max(grown, growing) * 1.6;
        } else {
          big *= 1. - late(move, seed, .5);
          if (kind > 2.5) big *= 1. + grown * 1.6;
        }
        big *= 1. - gone;
        gl_Position = vec4(at / size * 2. - 1., 0., 1.); gl_Position.y *= -1.;
        gl_PointSize = max(floor(cell * .8), 1.) * big; if (big < .02) gl_Position = vec4(2., 2., 0., 1.);
      }`));
    gl.attachShader(program, make(gl.FRAGMENT_SHADER, "precision mediump float; varying vec4 paint; void main() { gl_FragColor = vec4(paint.rgb * paint.a, paint.a); }"));
    gl.linkProgram(program); gl.useProgram(program); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.spot = {}; for (const name of ["size", "a", "b", "cell", "side", "had", ...Object.keys(this.now)]) this.spot[name] = gl.getUniformLocation(program, name);
    this.buffer = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, this.buffer);
    ["home", "seed", "kind"].forEach((name, n) => { const at = gl.getAttribLocation(program, name); gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, n ? 1 : 2, gl.FLOAT, false, 16, [0, 8, 12][n]); });
  }

  // Lays both maps out for the room there is: side by side, or one above the other.
  fit() {
    const wide = this.canvas.clientWidth, high = this.canvas.clientHeight; if (!wide || !high) return;
    const dpr = Math.min(devicePixelRatio || 1, 2), beside = wide > 620, label = 30, gap = beside ? Math.max(28, wide * .05) : 0;
    const edge = 7, w = (beside ? (wide - gap) / 2 : wide) - 2 * edge, h = (beside ? high : high / 2) - label - edge;
    // Whole pixels of the screen, so that all blocks and all gaps look alike.
    const holds = cell => Math.floor(w / cell) * Math.floor(h / cell) >= Files + 21;  // 21: the gap around the shop
    let cell = Math.ceil(Math.sqrt(w * h / Files) * dpr) / dpr; while (cell > 1 / dpr && !holds(cell)) cell -= 1 / dpr;
    const columns = Math.floor(w / cell);
    this.canvas.width = Math.round(wide * dpr); this.canvas.height = Math.round(high * dpr);
    const tall = Math.ceil((Files + 21) / columns) * cell, below = label + tall + edge;
    this.shape = { dpr, cell, wide: columns * cell, high: tall, a: [edge, label], b: beside ? [Math.round((wide + gap) / 2) + edge, label] : [edge, Math.round(below + label)] };
    this.shape.spare = Math.floor(high - (beside ? below : 2 * below));  // what whole pixels leave unused, for the page to close up
    // The shop's files stand together in the corner: 9 across, 5 down. The rest fills what is left, row by row.
    const data = this.data = new Float32Array(Files * 4); let at = 0;
    const put = (x, y, kind) => { data.set([x, y, this.seed[at], kind], at * 4); at++; };
    for (let n = 0; n < Shop; n++) put(n % 9, Math.floor(n / 9), n < Build ? 2 : n === Build ? 3 : 1);
    for (let y = 0; at < Files; y++) for (let x = 0; x < columns && at < Files; x++) if (x > 9 || y > 5) put(x, y, 0);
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
    set("cell", cell * dpr); set("had", this.had ? 1 : 0); for (const name in now) set(name, now[name]);
    set("side", 0); gl.drawArrays(gl.POINTS, 0, Files);
    if (now.copy > 0) { set("side", 1); gl.drawArrays(gl.POINTS, 0, Files); }
  }

  // Without WebGL: the same picture, without what lies between.
  still() {
    const pen = this.flat, { dpr, cell, a, b } = this.shape, now = this.now;
    pen.setTransform(dpr, 0, 0, dpr, 0, 0); pen.clearRect(0, 0, this.canvas.width, this.canvas.height);
    for (const [side, from] of [[0, a], [1, now.move > .5 ? a : b]]) {
      if (side ? now.copy < .5 || now.drop > .5 : now.move > .5) continue;
      for (let n = 0; n < Files; n++) {
        const [x, y, , kind] = this.data.subarray(n * 4, n * 4 + 4);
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

  step(time) {
    this.frame = 0;
    for (const it of this.moves) {
      const part = Math.min(1, Math.max(0, (time - it.began) / it.ms)); this.now[it.name] = it.from + (it.value - it.from) * part;
      if (part === 1) { this.moves.delete(it); it.done(); }
    }
    this.draw(); if (this.moves.size) this.frame = requestAnimationFrame(next => this.step(next));
  }

  set(values) { for (const it of this.moves) it.done(); this.moves.clear(); Object.assign(this.now, values); this.draw(); }
}
const calm = matchMedia("(prefers-reduced-motion: reduce)");
