// The ten scenes. Each draws its second t, from t alone: nothing is kept from one frame to the next.
import { Machine, Yours, Danger, Kept, Gold, Glass, Wide } from "./slab.js";
import { Ink, ease, between } from "./pen.js";

export const FPS = 60;
const at = (screens, t) => screens.findLast(one => one[0] <= Math.round(t * FPS) || one === screens[0])[1];
const mix = (a, b, t) => Array.isArray(a) ? a.map((v, n) => v + (b[n] - v) * t) : a + (b - a) * t;
const blend = (a, b, t) => a.clone().lerp(b, t);

export class Film {
  constructor(stage, pen, terms) { this.stage = stage; this.pen = pen; this.terms = terms; this.machines = Array.from({ length: 6 }, () => new Machine(stage.scene)); this.scenes = [this.hook, this.agent, this.how, this.typing, this.twice, this.changed, this.inside, this.killed, this.figures, this.end]; }
  // The room goes dark behind what is to be read, and the windows come up in it.
  veil(t) { this.pen.box(0, 0, 1920, 1080, { fill: `rgba(9,13,43,${0.8 * ease(t, 0, 0.45)})`, edge: null, radius: 0 }); this.pen.c.globalAlpha = 0.15 + 0.85 * ease(t, 0, 0.35); }
  // Every machine a scene does not speak of is away.
  put(...states) { this.state = JSON.stringify(states); this.machines.forEach((one, n) => one.set(states[n] || { show: false })); }
  label(text, spot, colour, alpha = 1, size = 34, align = "center") { const [x, y] = this.stage.spot(...spot); this.pen.with(alpha, () => this.pen.text(text, x, y, { size, align, fill: colour, shade: true })); }

  hook(t) {
    const { pen, stage } = this, copied = ease(t, 2.4, 3.7), wipe = Math.min(1, Math.max(0, (t - 7.2) / 3.6)), apart = 5.1;
    stage.look([0, 19.5, 27], [0, 0, 0], { fov: 24, shift: [0, 0.1], focus: 0.4 });
    this.put({ at: mix([0, 0, 0], [-apart, 0, 0], copied) },
      { at: [mix(0, apart, copied), Math.sin(copied * Math.PI) * 1.6 + 0.01, 0], show: copied > 0, colour: blend(Yours, Glass, copied), wipe, glow: 0.8 });
    pen.window(96, 58, 1728, t < 6.6 ? 172 : 332, "you, in `already ask`", Ink.yours);
    pen.terminal(at(this.terms.hook, t), 124, 118, { size: 28, rows: t < 6.6 ? [6, 7, 8] : [0, 1, 2, 3, 4, 15] });
    this.label("your machine", [-apart, 0, 4.0], Ink.yours, ease(t, 3.6, 4.0)); this.label("a copy", [apart, 0, 4.0], wipe > 0.05 ? "#ff7a60" : Ink.soft, ease(t, 3.6, 4.0));
    pen.caption(t, [[0.3, "An AI agent wants to clean up old build files."], [3.95, "Looks harmless."], [5.2, "Do you say yes?", Ink.gold], [7.2, "It would have deleted 5,138 files, the database among them."], [12.9, "We know, because it already ran. In a copy.", Ink.kept]],
      "A real model (Qwen3 8B) chose its own commands. We planted the trap; the person's answers are scripted.", 950);
  }

  agent(t) {
    const { pen, stage } = this, agent = (t >= 6.4 && t < 10.4) || t >= 26.5, near = 1 + 0.018 * (t / 33);
    stage.look([0, 19, 27], [0, 0, 0], { shift: [0, 0.2], blur: 1.6 }); this.put({ at: [0, -0.4, 0], dim: 0.35, glow: 0.5, build: ease(t, 14.3, 15.4) });
    this.veil(t);
    pen.c.save(); pen.c.translate(960, 450); pen.c.scale(near, near); pen.c.translate(-960, -450);
    pen.window(96, 62, 1728, 766, agent ? "the agent" : "you, in `already ask`", agent ? Ink.gold : Ink.yours); pen.terminal(at(this.terms[agent ? "agent" : "person"], t), 124, 122, { size: 28, cursor: !agent }); pen.c.restore();
    pen.caption(t, [[0, "Say no, and nothing happened to your machine."], [6.4, "The agent hears what its command would have done,\nand why you refused."], [10.6, "So it tries something smaller: just the 40 old build files."], [15.0, "Say yes, and the copy becomes your machine, 12 ms later."], [20.5, "It goes on: the database is migrated, the report runs."], [26.5, "The job is done, and the shop is still there.", Ink.kept]], "Real run. The waits for the model to think are cut.", 920);
  }

  how(t) {
    const { pen, stage } = this, open = ease(t, 2.6, 4.0) * (1 - ease(t, 12.0, 13.3)), copied = ease(t, 5.0, 6.4), runs = ease(t, 10.0, 11.2), yes = ease(t, 14.4, 15.7), apart = 5.9;
    const low = open;  // it is seen more from the side while it stands open
    stage.look(mix([0, 19, 27], [0, 14.5, 33], low), mix([0, 0, 0], [0, 2.9, 0], low), { fov: 24.5, shift: [0, -0.05], focus: 0.52, blur: 0.8 });
    this.machines[0].opened(); this.machines[1].opened();
    this.put({ at: [mix(0, -apart, copied), 0, -1.6 * yes], open, dim: 1 - 0.68 * yes, colour: blend(Yours, Glass, yes), glow: 1 - 0.6 * yes },
      { at: [mix(0, apart, copied) - 0.9 * yes, Math.sin(copied * Math.PI) * 0.9 + 0.01, 1.2 * yes], open, show: copied > 0, colour: blend(blend(Yours, Glass, copied), Yours, yes).lerp(Kept, between(t, 10, 14.2, 0.8)), glow: 0.8 + 0.5 * yes + 0.4 * between(t, 10, 14.2, 0.8), build: runs });
    ["files", "memory", "programs", "shell"].forEach((name, n) => this.label(name, [mix(0, 0, copied), n * 2.05 + 0.05, 2.6], Ink.text, between(t, 6.0 + n * 0.45, 12.2), 36));
    this.label("your machine", [-apart, 0, 4.6], Ink.yours, between(t, 6.3, 14.5), 38); this.label("a copy", [apart, 0, 4.6], Ink.soft, between(t, 6.3, 14.5), 38);
    this.label("before: stopped, and kept", [-apart, 0, 3.2], Ink.soft, ease(t, 15.6, 16.0), 36); this.label("your machine", [apart - 0.9, 0, 5.8], Ink.yours, ease(t, 15.6, 16.0), 38);
    this.label("✓ the command ran here", [apart, open * 6.15 + 1.5, -3], Ink.kept, between(t, 11.1, 12.3), 36);
    // Your terminal: a line of light to the machine it speaks to. On a yes it goes over to the copy.
    const shown = between(t, 0.4, 2.7) + ease(t, 13.0, 13.5), a = stage.spot(-apart * copied, 0.35, -3.1 - 1.6 * yes), b = stage.spot(apart - 0.9 * yes, 0.35, -3.1 + 1.2 * yes), end = mix(a, b, yes);
    pen.with(shown, () => { const c = pen.c; c.lineCap = "round"; for (const [wide, colour] of [[14, "rgba(112,222,158,.18)"], [5, Ink.kept]]) { c.strokeStyle = colour; c.lineWidth = wide; c.beginPath(); c.moveTo(960, 150); c.bezierCurveTo(960, 250, end[0], 200, end[0], end[1]); c.stroke(); } c.fillStyle = Ink.kept; c.beginPath(); c.arc(end[0], end[1], 11, 0, 7); c.fill(); pen.box(800, 82, 320, 68, { edge: Ink.kept, fill: "#0b1033" }); pen.text(t > 13.7 && t < 15.9 ? "yes" : "your terminal", 960, 127, { size: 36, align: "center", fill: Ink.kept }); });
    pen.caption(t, [[0.2, "Already: an undo button you press\nbefore the command runs."], [4.8, "Virtax copies the whole running machine:\nshell, programs, memory and files."], [10.0, "The command runs in the copy."], [12.1, "Say yes, and you don't run it again.\nThe copy becomes your machine.", Ink.kept]], null, 956);
  }

  typing(t) {
    const { pen, stage } = this; stage.look([0, 19, 27], [0, 0, 0], { shift: [0, 0.26], blur: 1.4 });
    this.put({ at: [-5.1, -0.4, 0], dim: 0.5, glow: 0.7 }, { at: [5.1, -0.4, 0], dim: 0.5, glow: 0.7, colour: Glass }); this.veil(t);
    pen.window(96, 150, 1728, 560, "you, typing in `already`", Ink.yours); pen.terminal(at(this.terms.typing, t), 140, 224, { size: 29.5, high: 1.5, cursor: true });
    pen.caption(t, [[0.2, "It works for your own typing too. In grey: the command it guesses,\nand its real result, before you have typed anything."], [8.8, "Press Enter, and it is already done.", Ink.kept]], "Real run, real time.", 850);
  }

  twice(t) {
    const { pen, stage, terms } = this, second = 11 + t * 2.5; stage.look([0, 19, 27], [0, 0, 0], { shift: [0, 0.26], blur: 1.4 }); this.put({ at: [0, -0.4, 0], dim: 0.3, glow: 0.5 }); this.veil(t);
    [["plain", "a plain terminal", Ink.soft], ["already", "Already", Ink.kept]].forEach(([name, title, colour], n) => {
      const x = 96 + n * 878, waited = terms.waits[name].reduce((sum, [from, to]) => sum + Math.max(0, Math.min(second, to) - from), 0), now = terms.waits[name].some(([from, to]) => second >= from && second < to);
      pen.window(x, 62, 850, 780, title, colour); pen.c.save(); pen.c.beginPath(); pen.c.rect(x, 100, 832, 600); pen.c.clip(); pen.terminal(at(terms[`twice_${name}`], t), x + 26, 118, { size: 28, high: 1.38, cursor: true }); pen.c.restore();
      pen.text("waited", x + 26, 802, { size: 32, fill: Ink.soft }); pen.text(`${waited.toFixed(1)} s`, x + 824, 806, { size: 60, font: "Unbounded", weight: 700, align: "right", fill: n ? Ink.kept : now ? Ink.gold : Ink.text });
      pen.c.fillStyle = "#1a2258"; pen.c.fillRect(x + 26, 718, 798, 10); pen.c.fillStyle = n ? Ink.kept : Ink.gold; pen.c.fillRect(x + 26, 718, 798 * waited / 25, 10);
    });
    pen.caption(t, [[0.2, "The same work, twice: restore a database, migrate it, run a report."], [7, "Already runs up to three commands ahead, each in a copy of the last."], [15, "When its guesses are right, the waiting is gone.", Ink.kept]], "Real runs on a GitHub test machine, shown 2.5 times as fast. A best case: it knows what comes next.", 920);
  }

  changed(t) {
    const { pen, stage, terms } = this, order = 5.5, typed = order + terms.marks.typing - terms.marks.order, gone = Math.min(1, Math.max(0, (t - order - 0.5) / 1.8));
    stage.look([0, 16, 24], [0, 0, 0], { fov: 24, shift: [0, 0.105], focus: 0.4, blur: 0.8 });
    this.put({ at: [-4.3, 0, 0], size: 0.84, wave: t > order ? (t - order) * 1.1 - 0.1 : -9 }, { at: [4.3, 0, 0], size: 0.84, colour: Glass, gone, glow: 1 - gone, dim: 1 - 0.6 * gone });
    pen.window(96, 62, 1728, 262, "you, typing in `already`", Ink.yours); pen.terminal(at(terms.changed, t), 140, 126, { size: 29.5, high: 1.45, cursor: true });
    this.label("your machine", [-4.3, 0, 3.4], Ink.yours); this.label(gone > 0.4 ? "thrown away" : "the copy", [4.3, 0, 3.4], Ink.soft);
    pen.with(ease(t, order, order + 0.3), () => { pen.box(96, 350, 1728, 62, { edge: Ink.gold }); pen.text("from elsewhere: a big order comes in, for July", 960, 393, { size: 36, align: "center", fill: Ink.gold }); });
    pen.caption(t, [[0.2, "What if something changes while you look?"], [order, "The guess is no longer true, so it is thrown away at once."], [typed, "The command then runs as in any terminal, and the answer is right."], [typed + 7.5, "Before using a copy, Already freezes the machine and checks again.\nIf something it watches has changed, the copy is not used."]], "Real run, real time.", 942);
  }

  inside(t) {
    const { pen, stage } = this, go = t / 15, spot = n => [-7.6 + n * 5.3, 0.2 + n * 0.75, 2.6 - n * 2.3];
    stage.look([-3 + 3 * go, 15, 27], [0.2 + 0.6 * go, 0.9, 0], { fov: 27, shift: [0.015, 0.09], focus: 0.4, blur: 0.8 });
    this.put(...[0, 1, 2, 3].map(n => { const come = ease(t, 0.4 + n * 1.5, 1.8 + n * 1.5); return { at: n ? mix(spot(n - 1), spot(n), come) : spot(0), size: 0.62, show: !n || come > 0, colour: n ? blend(Yours, Glass, come) : Yours, wave: (t * 0.4 - n * 0.2) % 1.8 - 0.3 }; }));
    ["your machine", "a copy", "a copy of it", "and of that"].forEach((name, n) => { const p = spot(n); this.label(name, [p[0], p[1], p[2] + 2.75], n ? Ink.soft : Ink.yours, ease(t, 1.6 + n * 1.5, 2.1 + n * 1.5), 34); });
    const facts = [["live captures", "of a running machine, some 0.2 s each here"], ["copies of copies", "up to three commands ahead"], ["commands kept in memory", "the shell lives on in the copy"], ["network closed until yes", "a copy that tried to get out is not used"]];
    facts.forEach(([what, about], n) => pen.with(ease(t, 0.6 + n * 2.6, 1.1 + n * 2.6), () => { const x = 96 + (n % 2) * 880, y = 62 + (n >> 1) * 142; pen.box(x, y, 848, 122); pen.c.fillStyle = Ink.blue; pen.c.fillRect(x + 24, y + 26, 6, 70); pen.text(what, x + 54, y + 54, { size: 38, weight: 700 }); pen.text(about, x + 54, y + 98, { size: 32, weight: 500, fill: Ink.soft }); }));
    pen.caption(t, [[0.2, "Under the hood, all through Virtax's public Rust SDK"]], null, 1000);
  }

  killed(t) {
    const { pen, stage } = this, steps = ["while copying memory", "while the disk is copied", "when the copy is made", "while the machine is held still", "when a yes is given", "when the switch is written down", "while the network opens", "while labels are set", "while names move"], one = n => 1.2 + n * 0.62;
    const now = steps.findLastIndex((_, n) => t >= one(n)), since = now < 0 ? 9 : t - one(now);
    stage.look([-1.5, 16, 24], [0, 0, 0], { fov: 25, shift: [-0.225, 0.02], focus: 0.52, blur: 0.8 }); this.put({ at: [0, 0, 0], turn: 0.22, wave: since * 1.8 - 0.1 });
    pen.text("What if Already itself is killed?", 96, 128, { size: 54, font: "Unbounded", weight: 700 }); this.label("your machine", [0, 0, 4.3], Ink.yours, 1, 38);
    steps.forEach((step, n) => { const lit = ease(t, one(n), one(n) + 0.25), y = 188 + n * 72; pen.with(0.28 + 0.72 * lit, () => { pen.box(1100, y, 724, 60, { edge: lit > 0.5 ? "#4a56a8" : Ink.line }); pen.text(step, 1176, y + 41, { size: 34 }); }); pen.with(lit, () => { pen.c.strokeStyle = Ink.danger; pen.c.lineWidth = 5; pen.c.lineCap = "round"; pen.c.beginPath(); pen.c.moveTo(1124, y + 19); pen.c.lineTo(1146, y + 41); pen.c.moveTo(1146, y + 19); pen.c.lineTo(1124, y + 41); pen.c.stroke(); pen.text("✓", 1770, y + 42, { size: 34, font: "Mono", weight: 700, fill: Ink.kept }); }); });
    pen.caption(t, [[0.2, "We killed it at nine steps."], [6.6, "No command was cut in half or run twice.", Ink.kept]], null, 960);
  }

  figures(t) {
    const { pen, stage } = this; stage.look([0, 19, 27], [0, 0, 0], { shift: [0, 0.3], blur: 1.4 }); this.put({ at: [0, -0.4, 0], dim: 0.3, glow: 0.5 }); this.veil(t);
    pen.text("Waiting, over whole work sessions", 96, 128, { size: 54, font: "Unbounded", weight: 700 });
    [["change code, run its tests", 49, 53, "49 to 53% less"], ["a database migration", 19, 43, "19 to 43% less"], ["build C and run it", 22, 28, "22 to 28% less"], ["looking around", 0, 0, "no real difference"]].forEach(([what, least, most, said], n) => {
      const y = 200 + n * 158, grown = ease(t, 0.5 + n * 0.35, 1.6 + n * 0.35), lit = ease(t, 1.0 + n * 0.35, 1.5 + n * 0.35), wide = 1728 / 100; pen.text(what, 96, y + 40, { size: 40 }); pen.with(lit, () => pen.text(said, 1824, y + 40, { size: 44, weight: 800, align: "right", fill: most ? Ink.kept : Ink.soft }));
      for (let k = 0; k < 100; k++) { const saved = 100 - k <= least * grown, maybe = !saved && 100 - k <= most * grown; pen.c.fillStyle = saved ? "#1b3a4a" : maybe ? "#3f8f86" : "#5c71f2"; pen.c.fillRect(96 + k * wide, y + 62, wide - 4, 52); if (saved) { pen.c.strokeStyle = Ink.kept; pen.c.lineWidth = 2; pen.c.strokeRect(97 + k * wide, y + 63, wide - 6, 50); } }
    });
    [["#5c71f2", "still waited"], ["#3f8f86", "saved in the best run"], [Ink.kept, "always saved"]].reduce((x, [colour, said], n) => { pen.c.lineWidth = 2; if (n === 2) { pen.c.fillStyle = "#1b3a4a"; pen.c.fillRect(x, 838, 24, 24); pen.c.strokeStyle = colour; pen.c.strokeRect(x + 1, 839, 22, 22); } else { pen.c.fillStyle = colour; pen.c.fillRect(x, 838, 24, 24); } return x + 36 + pen.text(said, x + 36, 861, { size: 30, weight: 500, fill: Ink.soft }) + 48; }, 96);
    pen.caption(t, [[0.2, "A fifth to a half of the waiting is gone, wrong guesses included."], [7, "Where nothing repeats, it changes almost nothing."]], "Twelve runs of each on GitHub's test machines (looking around: four).", 940);
  }

  end(t) {
    const { pen, stage } = this, still = ease(t, 0, 2.2); stage.look([0, mix(18, 14.5, still), mix(27, 26, still)], [0, 0, 0], { fov: 25, shift: [0, 0.055], focus: 0.5, blur: 1.1 });
    this.put({ at: [mix(-5.3, -5.0, still), 0, -1.2], dim: 0.4, colour: Glass, glow: 0.5, turn: 0.06 }, { at: [mix(4.4, 4.8, still), 0.2, 0], turn: -0.06, wave: t * 0.5 - 0.5 });
    const shade = pen.c.createLinearGradient(0, 0, 0, 1080); shade.addColorStop(0, "rgba(9,13,43,.75)"); shade.addColorStop(0.42, "rgba(9,13,43,.25)"); shade.addColorStop(0.72, "rgba(9,13,43,.35)"); shade.addColorStop(1, "rgba(9,13,43,.92)"); pen.c.fillStyle = shade; pen.c.fillRect(0, 0, 1920, 1080);
    pen.with(ease(t, 0.2, 0.9), () => pen.text("Already", 960, 236, { size: 150, font: "Unbounded", weight: 800, align: "center", shade: true })); pen.with(ease(t, 0.7, 1.3), () => pen.text("An undo button you press before the command runs.", 960, 332, { size: 52, align: "center", fill: Ink.kept, shade: true }));
    pen.with(ease(t, 1.4, 2), () => { pen.text("Try it in your browser", 960, 846, { size: 36, align: "center", fill: Ink.soft, shade: true }); pen.text("modemola.github.io/Virtax", 960, 912, { size: 56, weight: 700, align: "center", shade: true }); pen.text("github.com/Modemola/Virtax", 960, 986, { size: 44, align: "center", fill: Ink.yours, shade: true }); });
  }
}
export const Lengths = [16, 33, 18, 14, 23, 21, 15, 11, 11, 9];
