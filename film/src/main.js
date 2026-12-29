// A page that draws any frame of the film: window.frame(scene, frame).
import { Stage } from "./stage.js"; import { Pen } from "./pen.js"; import { Film, FPS, Lengths } from "./scenes.js";
const scale = Number(new URLSearchParams(location.search).get("scale") || 1), [back, front] = ["back", "front"].map(id => document.getElementById(id));
for (const one of [back, front]) { one.width = 1920 * scale; one.height = 1080 * scale; one.style.width = `${1920 * scale}px`; one.style.height = `${1080 * scale}px`; }
window.ready = (async () => {
  const fonts = [["Unbounded", "unbounded", "200 900"], ["Figtree", "figtree", "300 900"], ["Mono", "mono400", "400"], ["Mono", "mono700", "700"], ["Signs", "mono", "400 700"]];
  for (const [name, file, weight] of fonts) { const it = new FontFace(name, `url(fonts/${file}.woff2)`, { weight }); await it.load(); document.fonts.add(it); }
  const film = new Film(new Stage(back, 1920 * scale, 1080 * scale), new Pen(front, scale), await (await fetch("terms.json")).json());
  window.frame = (scene, frame) => { film.pen.clear(); film.scenes[scene].call(film, frame / FPS); film.stage.draw(frame, film.state); return film.stage.renderer.info.render.calls; };
  window.lengths = Lengths; window.film = film; return true;
})();
