// All that is flat: terminals, captions, labels. Drawn in a frame of 1920 by 1080, at whatever size is asked for.
export const Ink = { text: "#eef0ff", soft: "#a4acd8", yours: "#8297ff", blue: "#3d5aff", danger: "#ff4b2b", gold: "#ffd60a", kept: "#70de9e", panel: "#0b1033", line: "#2f3875" };
const Terminal = { default: "#dfe3f8", red: "#ff6a4e", green: Ink.kept, brown: Ink.gold };  // red a little lighter than elsewhere: it is read as text
export const ease = (t, a, b) => { t = Math.min(1, Math.max(0, (t - a) / (b - a))); return t * t * t * (t * (t * 6 - 15) + 10); };
export const between = (t, a, b, fade = 0.4) => ease(t, a, a + fade) * (1 - ease(t, b - fade, b));

export class Pen {
  constructor(canvas, scale) { this.c = canvas.getContext("2d"); this.scale = scale; }
  clear() { this.c.setTransform(1, 0, 0, 1, 0, 0); this.c.clearRect(0, 0, 1e5, 1e5); this.c.setTransform(this.scale, 0, 0, this.scale, 0, 0); this.c.globalAlpha = 1; }
  with(alpha, draw) { if (alpha <= 0.003) return; const before = this.c.globalAlpha; this.c.globalAlpha = before * alpha; draw(); this.c.globalAlpha = before; }
  text(text, x, y, { size = 44, font = "Figtree", weight = 600, fill = Ink.text, align = "left", shade = false } = {}) {
    const c = this.c; c.font = `${weight} ${size}px ${font}, Signs`; c.textAlign = align; c.textBaseline = "alphabetic"; c.fillStyle = fill;
    if (shade) { c.shadowColor = "rgba(5,8,30,.9)"; c.shadowBlur = 16 * this.scale; } c.fillText(text, x, y); c.shadowBlur = 0; return c.measureText(text).width;
  }
  box(x, y, w, h, { fill = "rgba(11,16,51,.94)", edge = Ink.line, radius = 18, wide = 2 } = {}) { const c = this.c; c.beginPath(); c.roundRect(x, y, w, h, radius); if (fill) { c.fillStyle = fill; c.fill(); } if (edge) { c.strokeStyle = edge; c.lineWidth = wide; c.stroke(); } }
  // A window with a name, and in it what the terminal showed. rows: which of its lines are seen; all others are cut off, none is changed.
  window(x, y, w, h, title, colour) { this.box(x, y, w, h); if (title) { this.c.beginPath(); this.c.arc(x + 34, y + 32, 7, 0, 7); this.c.fillStyle = colour; this.c.fill(); this.text(title, x + 54, y + 42, { size: 28, fill: colour }); } }
  terminal(screen, x, y, { size = 29, high = 1.42, rows, cursor = false, blink = true } = {}) {
    const c = this.c; c.font = `400 ${size}px Mono, Signs`; const wide = c.measureText("m").width, line = Math.round(size * high); c.textAlign = "left"; c.textBaseline = "alphabetic";
    for (const [column, row, text, colour, bold, guess] of screen.runs) {
      const at = rows ? rows.indexOf(row) : row; if (at < 0) continue;
      c.font = `${bold ? 700 : 400} ${size}px Mono, Signs`; c.fillStyle = guess ? "#929bcb" : Terminal[colour] || Terminal.default;
      // Letter by letter in its cell, as a terminal does.
      let n = 0; for (const letter of text) { if (letter !== " ") c.fillText(letter, x + (column + n) * wide, y + at * line + size); n++; }
    }
    if (cursor) { const at = rows ? rows.indexOf(screen.cursor[1]) : screen.cursor[1]; if (at >= 0 && blink) { c.fillStyle = Ink.kept; c.globalAlpha *= 0.9; c.fillRect(x + screen.cursor[0] * wide - size * 0.12, y + at * line + size * 0.1, Math.max(3, size * 0.1), size * 1.12); c.globalAlpha /= 0.9; } }
  }
  // The caption of this second: [[from, text, colour], ...]; and what must be said in small.
  caption(t, lines, small, y = 938) {
    const now = lines.findLast(line => t >= line[0]); if (now) { const next = lines[lines.indexOf(now) + 1]; this.with(ease(t, now[0], now[0] + 0.25) * (next ? 1 - ease(t, next[0] - 0.18, next[0]) : 1), () => { const rows = now[1].split("\n"); rows.forEach((row, n) => this.text(row, 960, y + (n - (rows.length - 1) / 2) * 56, { size: 46, align: "center", fill: now[2] || Ink.text, shade: true })); }); }
    if (small) this.text(small, 960, 1022, { size: 28, weight: 500, fill: Ink.soft, align: "center", shade: true });
  }
}
