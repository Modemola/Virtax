// A machine: a glass-edged slab with 5,138 blocks, one for each file the command would have deleted. One draw call for all
// blocks; the graphics card moves them, from a few numbers.
import * as T from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";

export const Files = 5138, Shop = 45, Build = 40, Columns = 86, Pitch = 0.1, Wide = 8.6, Deep = 6.1;
const Yours = new T.Color("#3d5aff"), Danger = new T.Color("#ff4b2b"), Gold = new T.Color("#ffd60a"), Kept = new T.Color("#70de9e"), Glass = new T.Color("#a4acd8");

const blocks = (() => {
  const box = new T.BoxGeometry(0.078, 0.1, 0.078); box.translate(0, 0.05, 0);
  // No side that is never seen: the bottom, unless it flies. (It is dark then, and small.)
  const it = new T.InstancedBufferGeometry(); it.index = box.index; it.attributes.position = box.attributes.position; it.attributes.normal = box.attributes.normal;
  let dice = 7; const roll = () => (dice = Math.imul(dice, 1103515245) + 12345 >>> 0) / 2 ** 32;
  const home = new Float32Array(Files * 4); let at = 0;
  const put = (x, y, kind) => { home.set([(x - Columns / 2 + 0.5) * Pitch, (y - 30) * Pitch, roll(), kind], at++ * 4); };
  for (let n = 0; n < Shop; n++) put(n % 9, n / 9 | 0, n < Shop - Build ? 1 : 2);
  for (let y = 0; at < Files; y++) for (let x = 0; x < Columns && at < Files; x++) if (x > 9 || y > 5) put(x, y, 0);
  it.setAttribute("home", new T.InstancedBufferAttribute(home, 4)); it.instanceCount = Files;
  it.boundingSphere = new T.Sphere(new T.Vector3(), 14);
  return it;
})();

const place = /* glsl */`
  attribute vec4 home; uniform float wipe, build, gone, rise, wave;
  float dot_(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
  float soft(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(dot_(i), dot_(i + vec2(1., 0.)), f.x), mix(dot_(i + vec2(0., 1.)), dot_(i + 1.), f.x), f.y); }
  // Like a town seen from above: high in some quarters, low in others.
  float height(vec2 p, float seed) { float quarter = soft(p * 1.15 + 3.); return .45 + 4.6 * pow(quarter, 3.) * (.35 + .65 * fract(seed * 13.7)) + .5 * fract(seed * 5.3); }
  float ease(float t) { t = clamp(t, 0., 1.); return t * t * t * (t * (t * 6. - 15.) + 10.); }
  mat3 turned(float a, float b) { float c = cos(a), s = sin(a), d = cos(b), e = sin(b); return mat3(c, 0., -s, 0., 1., 0., s, 0., c) * mat3(1., 0., 0., 0., d, e, 0., -e, d); }
  // Where a block is, how it is turned and how large, and how hot: its hit runs from the front left corner over the slab.
  void placed(out vec3 at, out mat3 turn, out float big, out float heat) {
    float seed = home.z, other = fract(seed * 7.31), more = fract(seed * 31.7);
    float far = clamp((home.x + 4.3) / 8.6 * .62 + (home.y + 3.) / 6. * .22 + seed * .16, 0., 1.);
    float hit = clamp((wipe - far * .62) / .38, 0., 1.);
    if (home.w > 1.5) hit = max(hit, clamp((build - seed * .4) / .6, 0., 1.));
    float off = clamp((gone - more * .55) / .45, 0., 1.);
    heat = hit; big = (1. - ease((hit - .45) / .55)) * (1. - ease(off)) * ease(clamp(rise * 1.6 - far * .6, 0., 1.));
    at = vec3(home.x, 0., home.y);
    at += vec3((seed - .35) * 2.2, 2.7 * hit * (.5 + other) - 1.7 * hit * hit, (other - .5) * 1.8) * hit;
    at.y += off * (.5 + other) * .9; at.xz += (vec2(seed, other) - .5) * off * .8;
    at.y += .32 * exp(-pow((far - wave) * 16., 2.));
    turn = turned((seed - .5) * 9. * hit + (other - .5) * 3. * off, (other - .5) * 11. * hit);
    big *= 1.;
  }`;

// The blocks' own part of three's standard material, so that they take the same light and shadow as all else.
function dress(material, uniforms, depth) {
  material.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader = shader.vertexShader.replace("#include <common>", `#include <common>\n${place}\nvarying vec4 look; varying float low;`)
      .replace("#include <begin_vertex>", `vec3 at_; mat3 turn_; float big_, heat_; placed(at_, turn_, big_, heat_);
        float tall_ = home.w > .5 ? 3.2 : height(home.xy, home.z);
        vec3 transformed = at_ + turn_ * (position * vec3(1., tall_, 1.) * big_); look = vec4(home.z, home.w, heat_, big_); low = position.y * 10.;`)
      .replace("#include <beginnormal_vertex>", `vec3 at0; mat3 turn0; float big0, heat0; placed(at0, turn0, big0, heat0); vec3 objectNormal = turn0 * normal;`);
    if (depth) return;
    shader.fragmentShader = shader.fragmentShader.replace("#include <common>", "#include <common>\nvarying vec4 look; varying float low; uniform vec3 tint; uniform float dim;")
      .replace("#include <color_fragment>", `
        vec3 plain = mix(vec3(.24, .29, .46), vec3(.74, .79, .94), look.x * look.x), shop = vec3(1., .62, .0);
        plain = mix(plain, plain * tint * 1.7, .3);
        diffuseColor.rgb = look.y > .5 ? shop : plain;
        diffuseColor.rgb *= mix(.22, 1., smoothstep(0., .95, low)) * dim;  // its neighbours stand in its light: ambient occlusion, worked out beforehand`)
      .replace("#include <emissivemap_fragment>", `
        float hot = smoothstep(0., .1, look.z);
        diffuseColor.rgb = mix(diffuseColor.rgb, vec3(1., .07, .025), hot);
        totalEmissiveRadiance += mix(vec3(1.5, 1.15, .55), vec3(1.25, .085, .03), smoothstep(.04, .22, look.z)) * hot * (1. - look.z * .55);
        if (look.y > .5) totalEmissiveRadiance += vec3(.30, .19, 0.) * dim * (1. - hot);`);
  };
  return material;
}

const shape = (w, d, r) => { const s = new T.Shape(), x = w / 2, y = d / 2; s.moveTo(-x + r, -y); s.lineTo(x - r, -y); s.quadraticCurveTo(x, -y, x, -y + r); s.lineTo(x, y - r); s.quadraticCurveTo(x, y, x - r, y); s.lineTo(-x + r, y); s.quadraticCurveTo(-x, y, -x, y - r); s.lineTo(-x, -y + r); s.quadraticCurveTo(-x, -y, -x + r, -y); return s; };
const ring = (grow, tall) => { const s = shape(Wide + 0.5 + grow, Deep + 0.5 + grow, 0.28), hole = shape(Wide + 0.36 + grow, Deep + 0.36 + grow, 0.22); s.holes.push(hole); const g = new T.ExtrudeGeometry(s, { depth: tall, bevelEnabled: false, curveSegments: 10 }); g.rotateX(-Math.PI / 2); return g; };
const plateShape = new RoundedBoxGeometry(Wide + 0.5, 0.2, Deep + 0.5, 4, 0.09), wall = ring(0, 0.34), rim = ring(0.004, 0.022);

const plateSkin = new T.MeshStandardMaterial({ color: "#111a4d", roughness: 0.42, metalness: 0.35 });

export class Plate {
  // One level of a machine: a plate with a glass wall, whose upper edge glows in the machine's colour.
  constructor() {
    this.group = new T.Group();
    this.base = new T.Mesh(plateShape, plateSkin.clone()); this.base.position.y = -0.1; this.base.castShadow = this.base.receiveShadow = true;
    this.glass = new T.Mesh(wall, new T.MeshPhysicalMaterial({ color: "#8ea2ff", transparent: true, opacity: 0.16, roughness: 0.08, metalness: 0, clearcoat: 1, side: T.DoubleSide, depthWrite: false }));
    this.rim = new T.Mesh(rim, new T.MeshBasicMaterial({ color: Yours })); this.rim.position.y = 0.33;
    this.foot = new T.Mesh(rim, new T.MeshBasicMaterial({ color: Yours })); this.foot.position.y = -0.03;
    this.group.add(this.base, this.glass, this.rim, this.foot);
  }
  light(colour, strong) { this.rim.material.color.copy(colour).multiplyScalar(strong); this.foot.material.color.copy(colour).multiplyScalar(strong * 0.35); }
}

// What stands on the three upper levels. Merged into one mesh each.
function things(kind) {
  const many = kind === "memory" ? 24 * 17 : kind === "programs" ? 7 : 1, mesh = new T.InstancedMesh(new RoundedBoxGeometry(1, 1, 1, 2, 0.07), new T.MeshStandardMaterial({ roughness: 0.38, metalness: 0.2 }), many), o = new T.Object3D(), c = new T.Color();
  let dice = 41; const roll = () => (dice = Math.imul(dice, 1103515245) + 12345 >>> 0) / 2 ** 32;
  for (let n = 0; n < many; n++) {
    if (kind === "memory") { const x = n % 24, y = n / 24 | 0, tall = 0.06 + 0.2 * roll() ** 3; o.position.set((x - 11.5) * 0.355, tall / 2, (y - 8) * 0.355); o.scale.set(0.3, tall, 0.3); c.set("#5166d8").lerp(new T.Color("#b9c5ff"), roll() ** 2); }
    else if (kind === "programs") { const w = [2.4, 1.7, 2.9, 3.2, 1.9, 2.1, 1.6][n], x = [-3, -0.55, 2.15, -2.6, 0.35, 2.75, -3.4][n], z = [-1.9, -1.9, -1.9, 0, 0, 0, 1.9][n]; o.position.set(x, 0.2, z); o.scale.set(w, 0.4, 1.4); c.set(n === 3 ? "#ffc21a" : "#7f92f5"); }
    else { o.position.set(0, 0.03, 0); o.scale.set(8, 0.06, 5.5); c.set("#0a0f30"); }
    o.updateMatrix(); mesh.setMatrixAt(n, o.matrix); mesh.setColorAt(n, c);
  }
  mesh.castShadow = mesh.receiveShadow = true; return mesh;
}
// The shell's level shows a prompt: a sign for a terminal, not one that is said to be real.
const prompt = (() => { const c = document.createElement("canvas"); c.width = 1024; c.height = 704; const p = c.getContext("2d"); p.strokeStyle = "#fff"; p.lineWidth = 40; p.lineCap = p.lineJoin = "round"; p.beginPath(); p.moveTo(150, 170); p.lineTo(320, 320); p.lineTo(150, 470); p.stroke(); p.beginPath(); p.moveTo(420, 480); p.lineTo(680, 480); p.stroke(); return new T.CanvasTexture(c); })();

export class Machine {
  constructor(scene) {
    this.group = new T.Group(); scene.add(this.group); this.uniforms = { wipe: { value: 0 }, build: { value: 0 }, gone: { value: 0 }, rise: { value: 1 }, wave: { value: -9 }, tint: { value: new T.Color(1, 1, 1) }, dim: { value: 1 } };
    this.files = new Plate(); this.group.add(this.files.group); this.levels = [this.files];
    this.blocks = new T.Mesh(blocks, dress(new T.MeshStandardMaterial({ roughness: 0.45, metalness: 0.1 }), this.uniforms)); this.blocks.castShadow = this.blocks.receiveShadow = true;
    this.blocks.customDepthMaterial = dress(new T.MeshDepthMaterial({ depthPacking: T.RGBADepthPacking }), this.uniforms, true);
    this.blocks.position.y = 0.005; this.files.group.add(this.blocks); this.skins = [];
  }
  opened() {  // the three levels above the files, made only for a scene that shows them
    if (this.levels.length > 1) return;
    for (const kind of ["memory", "programs", "shell"]) {
      const plate = new Plate(), on = things(kind); plate.group.add(on); this.skins.push(on.material);
      if (kind === "shell") { const sign = new T.Mesh(new T.PlaneGeometry(7.6, 5.2), new T.MeshBasicMaterial({ map: prompt, transparent: true, color: Kept, depthWrite: false })); sign.rotation.x = -Math.PI / 2; sign.position.y = 0.075; plate.group.add(sign); this.sign = sign; }
      this.levels.push(plate); this.group.add(plate.group);
    }
  }
  // state: at [x,y,z], tilt, open 0..1, dim 0..1, colour, glow, and the numbers of the blocks
  set({ at = [0, 0, 0], turn = 0, size = 1, open = 0, dim = 1, colour = Yours, glow = 1, wipe = 0, build = 0, gone = 0, rise = 1, wave = -9, show = true }) {
    this.group.visible = show; if (!show) return;
    this.group.position.set(...at); this.group.rotation.y = turn; this.group.scale.setScalar(size);
    Object.entries({ wipe, build, gone, rise, wave, dim }).forEach(([name, value]) => { this.uniforms[name].value = value; });
    this.uniforms.tint.value.copy(colour).lerp(new T.Color(1, 1, 1), 0.35);
    this.levels.forEach((plate, n) => { plate.light(colour, glow * dim * 1.5); plate.base.material.color.set("#111a4d").multiplyScalar(0.4 + 0.6 * dim); if (n) { plate.group.position.y = n * 2.05 * open + 0.02 * n; plate.group.visible = open > 0.004; } });
    this.skins.forEach(skin => skin.color.setScalar(0.25 + 0.75 * dim)); if (this.sign) this.sign.material.color.copy(Kept).multiplyScalar(dim);
  }
}
export { Yours, Danger, Gold, Kept, Glass };
