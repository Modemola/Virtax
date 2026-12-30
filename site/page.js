{
const $ = id => document.getElementById(id), line = (text, kind = "") => { const p = document.createElement("p"); p.textContent = text; p.className = kind; return p; };
const wait = ms => new Promise(done => setTimeout(done, calm.matches ? 0 : ms));

// --- The agent. What it says, runs and does is what demo/recordings/agent.json holds.
const steps = [
  { why: "Clean up old build files using clean.sh.", cmd: "cd /shop && ./clean.sh", took: 1.1, failed: true, change: "wipe",
    lines: [["removes 5,138 files, 142.9 MB", "bad big"], ["/shop/shop.db, /usr/local/lib/libpython3.12.so.1.0, ...", "bad path"], ["│ bash: cat: command not found", "out"]],
    said: "n", tells: "Your machine is untouched. The agent hears: “Only /shop/build is old”",
    other: "That would now be your machine: no shop, no Python, not even cat." },
  { why: "Remove the old build directory /shop/build.", cmd: "cd /shop && rm -rf build", took: 0, change: "build",
    lines: [["removes 40 files, 111 bytes", "bad big"], ["/shop/build/10.o, /shop/build/11.o, /shop/build/12.o, ...", "bad path"]], said: "y", ms: 12 },
  { why: "Migrate the database using migrate.py.", cmd: "cd /shop && python3 migrate.py", took: 7.8, change: "growing",
    lines: [["changes 1 file, 22.8 to 79.6 MB", "good big"], ["/shop/shop.db", "good path"], ["│ migrated 1000000 orders, vat total 32850918.27", "out path"]], said: "y", ms: 12 },
  { why: "Run report.py to find the best month.", cmd: "cd /shop && python3 report.py", took: 3.5,
    lines: [["changes nothing", "good big"], ["│ report: 12 months, best 2026-03", "out"]], said: "y", ms: 15 },
];
const fresh = { copy: 0, wipe: 0, build: 0, drop: 0, move: 0, growing: 0 };
const room = document.querySelector(".map"), map = window.map = new DiskMap($("map"), ({ a, b, wide, high, spare, over, cell, dpr }) => { document.querySelector(".map").style.marginBottom = `${-spare}px`; [["plateA", a], ["plateB", b]].forEach(([id, [x, y]]) => Object.assign($(id).style, { transform: `translate(${x - 5}px,${y - over - 5}px)`, width: `${wide + 9}px`, height: `${high + 9}px` })); const gap = cell - Math.max(1, Math.floor(cell * dpr * .8)) / dpr; for (const [name, px] of [["cell", cell], ["gap", gap], ["from", 3 - gap / 2]]) room.style.setProperty(`--${name}`, `${px}px`); });
let at = 0, open = false, run = 0, after = null;
$("dots").replaceChildren(...steps.map(() => document.createElement("li")));
const place = event => { const box = $("map").getBoundingClientRect(); return [event.clientX - box.left, event.clientY - box.top]; };
room.addEventListener("pointermove", event => { if (event.pointerType === "mouse") map.hover(...place(event)); });
room.addEventListener("pointerleave", () => map.leave()); room.addEventListener("pointerdown", event => map.wave(...place(event)));
const tags = (a, b) => { $("plateA").firstElementChild.textContent = a; if (b) $("plateB").firstElementChild.textContent = b; $("plateB").style.opacity = b ? 1 : 0; $("plateB").setAttribute("aria-hidden", !b); };
// Who answers by the keyboard, or a screen reader, goes on from there: a button that goes away hands them to the next one.
const byKeys = event => !event.detail, twice = event => event.detail > 1;
const hand = id => { const on = document.activeElement; if (!on || on === document.body || on.disabled || on.hidden) $(id).focus({ preventScroll: true }); };
let keyed = false;
const may = on => { open = on; $("no").disabled = $("yes").disabled = !on; if (on && keyed) hand("no"); };
const offer = (text, then) => { $("next").hidden = !text; $("keys").style.visibility = text ? "hidden" : ""; $("next").textContent = text; after = then; if (text && keyed) hand("next"); };

async function show(number) {
  const mine = ++run, step = steps[at = number], still = () => mine === run;
  may(false); offer(""); map.had = number > 1; map.set({ ...fresh, grown: number > 2 ? 1 : 0 });
  $("plateB").classList.remove("lost"); $("why").textContent = step.why; $("cmd").textContent = step.cmd; $("result").replaceChildren(); $("ask").textContent = "Trying it in a copy...";
  [...$("dots").children].forEach((it, n) => it.classList.toggle("done", n < number)); tags("your machine", "");
  await wait(number ? 200 : 500); if (!still()) return;
  tags("your machine", "a copy"); await map.to("copy", 1, 1000); if (!still()) return;
  await wait(250); if (!still()) return;
  $("plateB").classList.toggle("lost", step.change === "wipe");  // its floor goes dark while the files still cover it
  if (step.change) await map.to(step.change, 1, step.change === "wipe" ? 1500 : 700); else await wait(500);
  if (!still()) return;
  if (step.change === "wipe") tags("your machine", "the copy: files gone");
  const rows = [line(`${step.failed ? "✗ it ran and failed" : "✓ it ran"} in a copy, ${step.took ? step.took.toFixed(1) : "under 0.1"} s`, step.failed ? "bad" : "good"), ...step.lines.map(([text, kind]) => line(text, kind))];
  rows.forEach((row, n) => row.style.animationDelay = `${n * 70}ms`); $("result").replaceChildren(...rows);
  $("ask").textContent = "Keep it?"; may(true);
}

async function answer(key) {
  if (!open) return; may(false);
  const mine = run, step = steps[at], last = at === steps.length - 1;
  if (key === "n") {
    tags("your machine", "");
    $("ask").textContent = step.said === "n" ? step.tells : "Thrown away. In the recording it was a yes.";
    await map.to("drop", 1, 700);
  } else {
    $("ask").textContent = step.said === "y" ? `Done. The agent goes on, ${step.ms} ms later.` : step.other;
    tags(step.said === "y" ? "your machine" : "your machine, had you said yes", ""); await map.to("move", 1, 850); const { a, wide, high } = map.shape; if (mine === run) map.wave(a[0] + wide / 2, a[1] + high / 2);
  }
  if (mine !== run) return;
  if (key !== step.said) return offer(key === "y" ? "Go back and say no" : "Go back and say yes", () => show(at));
  $("dots").children[at].classList.add("done");
  if (last) { $("ask").textContent = "All done: best month March 2026. And the shop is still there."; return offer("Start again", () => show(0)); }
  offer("See what it asks next", () => show(at + 1));
}
for (const [id, then] of [["no", () => answer("n")], ["yes", () => answer("y")], ["next", () => after?.()]]) $(id).onclick = event => { if (twice(event)) return; keyed = byKeys(event); then(); };
let seen = true; const stage = new IntersectionObserver(([it]) => seen = it.isIntersecting); stage.observe($("stage"));
addEventListener("keydown", event => {
  const on = document.activeElement, mine = !on || on === document.body || $("stage").contains(on);
  if (event.repeat && (event.key === "Enter" || event.key === " ") && on?.tagName === "BUTTON") event.preventDefault();  // held down, it is one answer
  if (seen && mine && !event.repeat && !event.ctrlKey && !event.metaKey && !event.altKey && /^[yn]$/i.test(event.key)) answer(event.key.toLowerCase());
});

// --- Your own typing: demo/recordings/changed.json, and the last command of already.cast.
let typing = 0;
function prompt(...rows) {
  const last = document.createElement("p"); last.append("shop# "); const caret = document.createElement("span"); caret.className = "caret"; last.append(caret);
  $("term").replaceChildren(...rows, last); return last;
}
function guess() {
  typing++; const last = prompt(), it = document.createElement("span"); it.className = "guess"; it.textContent = " python3 report.py  ✓ 2.3 s  report: 12 months, best 2026-03"; last.append(it);
  $("order").disabled = false; $("enter").textContent = "Press Enter"; $("enter").disabled = false; $("enter").dataset.is = "ready";
}
$("order").onclick = async event => {
  if ($("enter").dataset.is === "over") guess();
  const mine = ++typing; $("order").disabled = true; $("enter").dataset.is = "changed"; if (byKeys(event)) hand("enter");
  $("term").querySelector(".guess")?.classList.add("gone"); await wait(450); if (mine !== typing) return;
  prompt(line("A big order for July came in. The guess is thrown away.", "news"));
};
$("enter").onclick = async event => {
  const is = $("enter").dataset.is, mine = ++typing; if (is === "over") return guess();
  $("order").disabled = $("enter").disabled = true;
  const typed = line("shop# python3 report.py");
  if (is === "changed") { $("term").replaceChildren(typed, line("running...", "guess")); await wait(2170); if (mine !== typing) return; }
  prompt(typed, line(`report: 12 months, best ${is === "changed" ? "2026-07" : "2026-03"}`),
    line(is === "changed" ? "2.2 s after Enter. It ran anew, and July is right." : "9 ms after Enter, in the recorded run.", "news"));
  $("enter").dataset.is = "over"; $("enter").disabled = $("order").disabled = false; $("enter").textContent = "Try again"; if (byKeys(event)) hand("enter");
};
guess();

// --- The race: from each Enter to its result, as measured (demo/recordings/waits.json). Seconds from the first command.
const lanes = [["A plain terminal", [[13.1868, 16.8558], [19.0854, 23.6684], [25.9852, 29.4842], [42.918, 46.472], [48.7462, 53.7292], [56.0182, 59.4392]]],
  ["With Already", [[13.1847, 16.8887], [19.1201, 23.9161], [26.2351, 28.5221], [41.9511, 41.9801], [44.251, 44.27], [46.5562, 46.5852]]]];
const start = 13, span = 47, part = second => `${(second - start) / span * 100}%`, total = (waits, now) => waits.reduce((sum, [from, to]) => sum + Math.max(0, Math.min(to, now) - from), 0);
$("lanes").innerHTML = lanes.map(([name, waits]) => `<div class="lane"><header>${name}<span>${total(waits, 99).toFixed(1)} s</span></header><div class="track">${waits.map(([from, to]) => `<i style="left:${part(from)};width:${(to - from) / span * 100}%"></i>`).join("")}<div class="veil"></div></div></div>`).join("");
const veils = [...document.querySelectorAll(".veil")], sums = [...document.querySelectorAll(".lane header span")]; let race = 0;
$("play").onclick = () => {
  cancelAnimationFrame(race); const began = performance.now(), ms = calm.matches ? 1 : 8000; let shown = "";
  const step = time => {
    const done = Math.min(1, Math.max(0, (time - began) / ms)), now = start + done * span;
    veils.forEach(it => it.style.transform = `scaleX(${1 - done})`);
    const words = lanes.map(([, waits]) => total(waits, now).toFixed(1) + " s"); if (words.join() !== shown) { shown = words.join(); sums.forEach((it, n) => it.textContent = words[n]); }
    if (done < 1) race = requestAnimationFrame(step);
  };
  race = requestAnimationFrame(step);
};

new IntersectionObserver(([it], watch) => { if (it.isIntersecting && !calm.matches) { watch.disconnect(); $("play").click(); } }, { threshold: 1 }).observe($("lanes"));

// --- Killed: tests k1 to k9 in tests/e2e_test.py. The session has moved once that is written down, at the sixth.
const stops = ["memory copied", "disk copied", "copy started", "machine held still", "copy checked", "move saved", "network opened", "copy labelled", "names moved"];
$("steps").innerHTML = stops.map((name, n) => `<button aria-pressed="false" class="${n > 4 ? "after" : ""}"><b>${n + 1}</b>${name}</button>`).join("");
[...$("steps").children].forEach((it, n) => it.onclick = () => {
  for (const other of $("steps").children) other.setAttribute("aria-pressed", other === it);
  $("fate").textContent = n < 5 ? `Killed at step ${n + 1}: you are still in your own machine. The command has not run, and the next start clears the copy away.`
    : `Killed at step ${n + 1}: you are in the copy. The command has run exactly once, and the next start finishes the steps that are left.`;
});
$("steps").children[3].click();

// --- The figures of the README.
$("bars").innerHTML = [["Change code, run its tests", 49, 53], ["Change C, build it, run it", 22, 28], ["Get a database migration right", 19, 43], ["Just look around, nothing repeated", 0, 0]]
  .map(([what, low, high]) => `<div class="bar"><span>${what}</span><div>${high ? `<i class="most" style="width:${high}%"></i><i style="width:${low}%"></i><b style="left:calc(${high}% + 12px)">${low} to ${high}%</b>` : '<b class="none">no difference</b>'}</div></div>`).join("");

new IntersectionObserver(([it], watch) => { if (it.isIntersecting) { watch.disconnect(); $("bars").classList.add("grow"); } }).observe($("saves"));

let copied = 0;
$("copy").onclick = async () => { try { await navigator.clipboard.writeText($("code").textContent); $("copy").textContent = "Copied"; } catch { getSelection().selectAllChildren($("code")); $("copy").textContent = "Selected"; } clearTimeout(copied); copied = setTimeout(() => $("copy").textContent = "Copy", 1600); };
show(0);
}
