// The room: light, floor, camera, and what is done to the picture last.
import * as T from "three";
import { EffectComposer } from "three/examples/jsm/postprocessing/EffectComposer.js";
import { RenderPass } from "three/examples/jsm/postprocessing/RenderPass.js";
import { UnrealBloomPass } from "three/examples/jsm/postprocessing/UnrealBloomPass.js";
import { ShaderPass } from "three/examples/jsm/postprocessing/ShaderPass.js";

export const Night = new T.Color("#090d2b");

// The light of the room, made here: a dark hall with three soft lamps, so that edges and glass have something to mirror.
function hall(renderer) {
  const scene = new T.Scene(), lamp = (w, h, x, y, z, colour, strong) => { const m = new T.Mesh(new T.PlaneGeometry(w, h), new T.MeshBasicMaterial({ color: new T.Color(colour).multiplyScalar(strong), side: T.DoubleSide })); m.position.set(x, y, z); m.lookAt(0, 0, 0); scene.add(m); };
  scene.background = new T.Color("#0b1138"); lamp(14, 4, 0, 11, -5, "#dfe6ff", 9); lamp(4, 10, -13, 4, 3, "#6f86ff", 6); lamp(3, 9, 13, 5, -2, "#b9c6ff", 5);
  const maker = new T.PMREMGenerator(renderer), it = maker.fromScene(scene, 0.03).texture; maker.dispose(); return it;
}

const Last = {
  uniforms: { tDiffuse: { value: null }, frame: { value: 0 }, size: { value: new T.Vector2() }, blur: { value: 1 }, focus: { value: 0.5 } },
  vertexShader: "varying vec2 at; void main() { at = uv; gl_Position = vec4(position.xy, 0., 1.); }",
  fragmentShader: /* glsl */`
    uniform sampler2D tDiffuse; uniform vec2 size; uniform float frame, blur, focus; varying vec2 at;
    float dice(vec2 p) { vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
    vec3 film(vec3 x) { return clamp((x * (2.51 * x + .03)) / (x * (2.43 * x + .59) + .14), 0., 1.); }
    void main() {
      // A little depth of field, by height in the picture: near and far fall out of focus, as with a lens held close.
      float off = blur * smoothstep(.24, .75, abs(at.y - focus)) * size.y * .0032; vec3 c = vec3(0.); float n = 0.;
      if (off < .4) { c = texture2D(tDiffuse, at).rgb; n = 1.; }
      else for (int i = 0; i < 12; i++) { float a = float(i) * 2.39996, r = sqrt(float(i) / 12.); c += texture2D(tDiffuse, at + vec2(cos(a), sin(a)) * r * off / size).rgb; n += 1.; }
      c = film(c / n * .92); c = mix(c * 12.92, 1.055 * pow(c, vec3(1. / 2.4)) - .055, step(.0031308, c));
      vec2 v = at - .5; c = mix(vec3(.035, .051, .169), c, 1. - smoothstep(.42, .95, length(v * vec2(1., .86))) * .6);
      // Grain, which is also what keeps the dark gradients from showing steps.
      c += (dice(at * size + mod(frame, 64.) * 17.) + dice(at * size + mod(frame, 64.) * 17. + 91.) - 1.) * (1.6 / 255.);
      gl_FragColor = vec4(c, 1.);
    }` };

export class Stage {
  constructor(canvas, wide, high) {
    const r = this.renderer = new T.WebGLRenderer({ canvas, antialias: false, preserveDrawingBuffer: true, powerPreference: "high-performance" });
    r.setPixelRatio(1); r.setSize(wide, high, false); r.toneMapping = T.NoToneMapping; r.outputColorSpace = T.LinearSRGBColorSpace; r.shadowMap.enabled = true; r.shadowMap.type = T.PCFSoftShadowMap;
    this.scene = new T.Scene(); this.scene.background = Night.clone(); this.scene.fog = new T.Fog(Night.clone(), 24, 58); this.scene.environment = hall(r); this.scene.environmentIntensity = 0.55;
    this.camera = new T.PerspectiveCamera(26, wide / high, 1, 90); this.wide = wide; this.high = high;
    const sun = this.sun = new T.DirectionalLight("#e8edff", 2.5); sun.position.set(-11, 16, -9); sun.castShadow = true; sun.shadow.mapSize.set(4096, 4096); sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.02; sun.shadow.radius = 4;
    Object.assign(sun.shadow.camera, { left: -22, right: 22, top: 20, bottom: -20, near: 1, far: 60 }); this.scene.add(sun, sun.target);
    const fill = new T.DirectionalLight("#93a4ff", 0.5); fill.position.set(9, 5, 8); this.scene.add(fill);
    const floor = this.floor = new T.Mesh(new T.PlaneGeometry(200, 200), new T.MeshStandardMaterial({ color: "#070c2c", roughness: 0.9, metalness: 0 })); floor.rotation.x = -Math.PI / 2; floor.position.y = -1.1; floor.receiveShadow = true; this.scene.add(floor);
    const target = new T.WebGLRenderTarget(wide, high, { type: T.HalfFloatType, samples: 4 });
    this.composer = new EffectComposer(r, target); this.composer.setPixelRatio(1); this.composer.setSize(wide, high); this.composer.addPass(new RenderPass(this.scene, this.camera));
    this.bloom = new UnrealBloomPass(new T.Vector2(wide / 2, high / 2), 0.2, 0.55, 0.9); this.composer.addPass(this.bloom); this.bloom.setSize(wide / 2, high / 2);  // it is soft anyway: a quarter of the work
    this.last = new ShaderPass(Last); this.last.uniforms.size.value.set(wide, high); this.composer.addPass(this.last);
  }
  // shift: how far the picture is moved, in parts of its width and height, to leave room for a terminal
  look(from, to, { fov = 26, shift = [0, 0], focus = 0.5, blur = 1 } = {}) {
    this.seen = JSON.stringify([from, to, fov, shift, focus, blur]); const c = this.camera; c.position.set(...from); c.fov = fov; c.setViewOffset(this.wide, this.high, -shift[0] * this.wide, -shift[1] * this.high, this.wide, this.high); c.lookAt(...to); c.updateMatrixWorld();
    this.last.uniforms.focus.value = focus; this.last.uniforms.blur.value = blur;
  }
  // Where a point of the room is in the picture, in the pixels of a frame of 1920 by 1080.
  spot(x, y, z) { const v = new T.Vector3(x, y, z).project(this.camera); return [(v.x + 1) * 960, (1 - v.y) * 540]; }
  // Nothing in the room has changed since the last frame: its picture is still there, and only what is flat is drawn anew.
  draw(frame, state) { const now = this.seen + state; if (now === this.drawn) return; this.drawn = now; this.last.uniforms.frame.value = frame; this.renderer.info.autoReset = false; this.renderer.info.reset(); this.composer.render(); }
}
