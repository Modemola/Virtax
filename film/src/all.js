// all.js [scale] [every nth frame]: renders the scenes that changed since they were last rendered, two at a time.
const { execFile } = require("child_process"), { createHash } = require("crypto"), fs = require("fs"), path = require("path"), at = f => path.join(__dirname, f), [, , scale = "1", step = "1"] = process.argv;
const text = fs.readFileSync(at("scenes.js"), "utf8"), names = ["hook", "agent", "how", "typing", "twice", "changed", "inside", "killed", "figures", "end"];
const parts = text.split(/^  (?=(?:hook|agent|how|typing|twice|changed|inside|killed|figures|end)\(t\) \{)/m), shared = parts[0] + ["slab.js", "stage.js", "pen.js", "main.js", "render.js"].map(f => fs.readFileSync(at(f), "utf8")).join("") + scale + step;
const terms = JSON.parse(fs.readFileSync(at("../build/terms.json"), "utf8")), uses = { hook: ["hook"], agent: ["agent", "person"], typing: ["typing"], twice: ["twice_plain", "twice_already", "waits"], changed: ["changed", "marks"] };
const todo = names.map((name, n) => ({ n: n + 1, hash: createHash("sha256").update(shared + parts[n + 1] + JSON.stringify((uses[name] || []).map(key => terms[key]))).digest("hex"), out: at(`../build/scene-${n + 1}.mp4`) }))
  .filter(one => !(fs.existsSync(one.out) && fs.existsSync(one.out + ".hash") && fs.readFileSync(one.out + ".hash", "utf8") === one.hash)).sort((a, b) => [3, 6, 7, 1, 8, 10, 2, 5, 4, 9].indexOf(a.n) - [3, 6, 7, 1, 8, 10, 2, 5, 4, 9].indexOf(b.n));
console.log("to render:", todo.map(one => one.n).join(" ") || "nothing"); let failed = false;
const work = async () => { for (let one; (one = todo.shift());) await new Promise(done => execFile("node", [at("render.js"), one.n, one.out, scale, step], (error, said, wrong) => { console.log((said + wrong).trim()); if (error) failed = true; else fs.writeFileSync(one.out + ".hash", one.hash); done(); })); };
Promise.all([work(), work()]).then(() => process.exit(failed ? 1 : 0));
