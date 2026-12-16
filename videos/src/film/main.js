// AI-DRAFT: renders frame(t): the 3D scene, then comic effects, captions and labels on top.
import * as THREE from "three";
import { EffectComposer } from "three/addons/postprocessing/EffectComposer.js";
import { RenderPass } from "three/addons/postprocessing/RenderPass.js";
import { GTAOPass } from "three/addons/postprocessing/GTAOPass.js";
import { UnrealBloomPass } from "three/addons/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/addons/postprocessing/OutputPass.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { cyl, FONT, makeCar, makePhone, makeTorso, mat, mesh } from "./gear.js";
import { Puppet, shape } from "./puppet.js";
import { getSet } from "./sets.js";
import { SHOTS } from "./shots.js";
import { back, clamp, lerp, out, ramp, rng, smooth } from "./util.js";

const W = 1080, H = 1920, INK = "#15131a";
const timeline = await (await fetch("/build/timeline.json")).json();
const lines = Object.fromEntries(timeline.lines.map((l) => [l.id, l]));
const word = (id, i) => lines[id].words[i].a;

const renderer = new THREE.WebGLRenderer({ antialias: false, powerPreference: "high-performance" });
renderer.setSize(W, H, false);
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFSoftShadowMap;
renderer.toneMapping = THREE.NeutralToneMapping;
renderer.toneMappingExposure = 0.94;
const env = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.04).texture;
const camera = new THREE.PerspectiveCamera(45, W / H, 0.05, 900);
const composer = new EffectComposer(renderer, new THREE.WebGLRenderTarget(W, H, { type: THREE.HalfFloatType, samples: 4 }));
const pass = new RenderPass(new THREE.Scene(), camera);
const ao = new GTAOPass(new THREE.Scene(), camera, W, H);
ao.updateGtaoMaterial({ radius: 0.35, distanceExponent: 1.4, thickness: 1, scale: 1.1, samples: 12 });
const bloom = new UnrealBloomPass(new THREE.Vector2(W, H), 0.22, 0.45, 1.9);
composer.addPass(pass);
composer.addPass(ao);
composer.addPass(bloom);
composer.addPass(new OutputPass());

const view = document.querySelector("canvas");
const g = view.getContext("2d");
g.lineJoin = g.lineCap = "round";

// ---------- shot times ----------
const CUT = 0.06; // cut slightly before the word
const starts = SHOTS.map(({ at: [id, i] }) => (i < 0 ? lines[id].start + i : i === 0 ? lines[id].start - CUT : word(id, i) - CUT));
starts[0] = 0;
const ends = starts.map((_, i) => starts[i + 1] ?? timeline.duration);
export const cues = SHOTS.flatMap((s, i) => [["cut", starts[i]], ...(s.sfx ?? []).map(([n, dt]) => [n, +(typeof dt === "function" ? dt(word) : starts[i] + dt).toFixed(3)])]);

// ---------- toolkit used by the shots ----------
const A = new Puppet(), B = new Puppet(), C = new Puppet(1024);
const torso = makeTorso(), phone = makePhone(), car = makeCar();
const finger = new THREE.Group();
{
  const m = mat(0x15131a, 0.45), arm = cyl(0.1, 0.12, 5, m, 0, 0, 2.6);
  arm.rotation.x = Math.PI / 2;
  finger.add(arm, mesh(new THREE.SphereGeometry(0.24, 30, 20), m, 0, 0, 0.25), mesh(new THREE.CapsuleGeometry(0.085, 0.28, 8, 20), m, 0, 0, 0.02).rotateX(Math.PI / 2), mesh(new THREE.CapsuleGeometry(0.07, 0.2, 8, 20), m, -0.2, 0.1, 0.2).rotateZ(0.9));
  torso.add(finger);
}
const props = [A.root, B.root, C.root, torso, phone, car];
const v = new THREE.Vector3();
const put = (o, pos, rot, sc) => { o.position.set(...pos); o.rotation.set(...rot); o.scale.setScalar(sc); o.visible = true; k.scene.add(o); o.updateMatrixWorld(true); };
const outline = (text, x, y, size, fill = "#fff", w = 0.2) => {
  g.font = `900 ${size}px ${FONT}`; g.textAlign = "center"; g.lineWidth = size * w; g.strokeStyle = INK; g.strokeText(text, x, y); g.fillStyle = fill; g.fillText(text, x, y);
};
const later = []; // overlay jobs, run after the 3D picture is copied

const k = {
  A, B, C, word,
  cam(pos, look, fov = 45, roll = 0) {
    const t = k.t, n = 0.006;
    camera.up.set(0, 1, 0);
    camera.fov = fov;
    camera.position.set(pos[0] + n * Math.sin(t * 2.1), pos[1] + n * Math.sin(t * 2.7 + 1), pos[2]);
    camera.lookAt(...look);
    camera.rotateZ(roll);
    camera.updateProjectionMatrix();
    camera.updateMatrixWorld();
    k.eye = camera.position.toArray();
  },
  camUp(pos, look, fov, roll) { k.cam(pos, look, fov, 0); camera.up.set(0, 0, -1); camera.lookAt(...look); camera.rotateZ(roll); camera.updateMatrixWorld(); },
  px(p) { v.set(...p).project(camera); return [(v.x * 0.5 + 0.5) * W, (0.5 - v.y * 0.5) * H]; },
  on(obj, p = [0, 0, 0]) { v.set(...p); obj.localToWorld(v); return k.px(v.toArray()); },
  torso(pos, rot, { led, power = 2.5, press = 0, explode = 0 }) {
    put(torso, pos, rot, 0.16);
    torso.belt.led(led, power);
    torso.belt.pose({ press, explode });
    finger.visible = false;
  },
  finger(p, show) { finger.visible = show > 0; finger.position.set(lerp(1.6, 0, p), lerp(-1.1, -0.1, p), lerp(4.2, 2.42, p)); finger.rotation.set(0.25, 0.5 * (1 - p) + 0.35, 0); },
  phoneAt(pos, rot, sc, screen) { put(phone, pos, rot, sc); if (screen) phone.show(...screen); else phone.show("call", { t: 0 }), (phone.children[1].visible = false); if (screen) phone.children[1].visible = true; },
  car(pos, spin, tilt) { put(car, pos, [0, 0, tilt], 1); car.spin(spin); },
  beltPx() { const o = torso.belt.group, a = k.on(o, [0, 0, 0.5]), b = k.on(o, [0.75, 0, 0.5]), c = k.on(o, [0, 0.57, 0.5]); return { a, r: Math.hypot(b[0] - a[0], b[1] - a[1]), rot: Math.atan2(b[1] - a[1], b[0] - a[0]), c }; },

  // ---- comic effects (screen space) ----
  fx(fn) { later.push(fn); },
  rings(s, col, n, speed) { k.fx(() => { const { a, r } = k.beltPx(); for (let i = 0; i < 4; i++) { const u = (s * speed * 0.25 + i / 4) % 1; g.globalAlpha = (1 - u) * 0.9; g.lineWidth = 16 * (1 - u) + 3; g.strokeStyle = col; for (const q of [0, Math.PI]) { g.beginPath(); g.arc(a[0], a[1], r * (1.25 + u * 1.1), q - 0.75, q + 0.75); g.stroke(); } } g.globalAlpha = 1; }); },
  handRings(p, s, col) { k.fx(() => { const a = k.px(p); for (let i = 0; i < 3; i++) { const u = (s * 1.6 + i / 3) % 1; g.globalAlpha = 1 - u; g.lineWidth = 12; g.strokeStyle = col; for (const q of [0, Math.PI]) { g.beginPath(); g.arc(a[0], a[1], 90 + 150 * u, q - 0.7, q + 0.7); g.stroke(); } } g.globalAlpha = 1; }); },
  badge(text, y, u, col) { k.fx(() => { const z = back(clamp(u * 5)); if (z <= 0.01) return; g.save(); g.translate(W / 2, y); g.rotate(-0.03); g.scale(z, z); g.font = `900 78px ${FONT}`; const w = g.measureText(text).width + 90; g.beginPath(); g.roundRect(-w / 2, -70, w, 130, 34); g.fillStyle = col; g.fill(); g.lineWidth = 11; g.strokeStyle = INK; g.stroke(); g.fillStyle = "#fff"; g.textAlign = "center"; g.fillText(text, 0, 24); g.restore(); }); },
  count(n, frac, x, y, z) { k.fx(() => { const pulse = 1 + 0.05 * Math.max(0, Math.sin(k.t * 12)); g.save(); g.translate(x, y); g.scale(z * pulse, z * pulse); g.beginPath(); g.arc(0, 0, 175, 0, 7); g.fillStyle = "rgba(20,18,28,.82)"; g.fill(); g.lineWidth = 44; g.strokeStyle = INK; g.stroke(); g.lineWidth = 28; g.strokeStyle = "#4a3038"; g.stroke(); g.strokeStyle = "#ff3b30"; g.beginPath(); g.arc(0, 0, 175, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * frac); g.stroke(); outline(String(n), 0, 62, 180, "#fff", 0.1); g.restore(); }); },
  watch(sec, done) { k.fx(() => { g.save(); g.translate(540, 400); g.beginPath(); g.roundRect(-230, -95, 460, 180, 44); g.fillStyle = done ? "#16a34a" : "#7c4fe0"; g.fill(); g.lineWidth = 12; g.strokeStyle = INK; g.stroke(); g.fillStyle = "#fff"; g.textAlign = "center"; g.font = `900 118px ${FONT}`; g.fillText(`${sec.toFixed(1)} с`, 0, 38); g.restore(); }); },
  beltEyes(angry, show, calm) { k.eyes(() => k.beltPx(), angry, show, calm); },
  eyes(where, angry, show, calm) { k.fx(() => { if (show <= 0) return; const { c, r, rot } = where(); g.save(); g.translate(...c); g.rotate(rot > 2 ? rot - Math.PI : rot); g.scale(r * back(show), r * back(show)); for (const q of [-1, 1]) { shape(g, "#fff", (p) => p.ellipse(q * 0.3, -0.2, 0.25, 0.3, 0, 0, 7), 0.045); const bl = Math.sin(k.t * 2.3) > 0.97; shape(g, INK, (p) => p.ellipse(q * 0.3 + 0.05 * Math.sin(k.t * 3) * (1 - angry) - q * 0.06 * angry, -0.15, 0.1, bl ? 0.02 : 0.12, 0, 0, 7), 0); shape(g, "#fff", (p) => p.arc(q * 0.3 + 0.03, -0.2, 0.033, 0, 7), 0); if (calm) { g.save(); g.beginPath(); g.ellipse(q * 0.3, -0.2, 0.25, 0.3, 0, 0, 7); g.clip(); shape(g, "#1f6feb", (p) => p.rect(q * 0.3 - 0.3, -0.6, 0.6, 0.4), 0.04); g.restore(); } g.lineWidth = 0.11; g.strokeStyle = INK; g.beginPath(); const dy = lerp(0, 0.17, angry); g.moveTo(q * 0.54, -0.62 - dy * 0.3 + (calm ? 0.05 : 0)); g.lineTo(q * 0.1, -0.62 + dy + (calm ? 0.05 : 0)); g.stroke(); } g.restore(); }); },
  rugEyes(angry, show, sc = 1) { k.eyes(() => { const a = k.px([-0.69, 0.13, 0.42]), b = k.px([-0.69, 0.13, 0.62]), q = k.px([-0.5, 0.13, 0.42]); return { c: a, r: Math.hypot(q[0] - a[0], q[1] - a[1]) * 1.5 * sc, rot: 0 * b[0] }; }, angry, show); },
  graph(u, hitAt) { k.fx(() => { const x0 = 90, w = 900, y = 420, f = (q) => { const d = q - hitAt; return d < 0 ? 22 * Math.sin(q * 70) + 12 * Math.sin(q * 131) : 250 * Math.exp(-d * 26) * Math.cos(d * 95) + 2 * Math.sin(q * 90); }; g.beginPath(); g.roundRect(50, 170, 980, 470, 40); g.fillStyle = "rgba(16,20,40,.86)"; g.fill(); g.lineWidth = 11; g.strokeStyle = INK; g.stroke(); g.lineWidth = 2; g.strokeStyle = "rgba(140,180,255,.25)"; for (let i = 1; i < 10; i++) { g.beginPath(); g.moveTo(50 + i * 98, 180); g.lineTo(50 + i * 98, 630); g.stroke(); } for (const q of [260, 340, 420, 500, 580]) { g.beginPath(); g.moveTo(60, q); g.lineTo(1020, q); g.stroke(); } g.beginPath(); for (let i = 0; i <= 600 * u; i++) { const q = i / 600; g[i ? "lineTo" : "moveTo"](x0 + q * w, y - f(q)); } g.lineWidth = 13; g.strokeStyle = u > hitAt ? "#ff5a4d" : "#58e0a0"; g.stroke(); g.beginPath(); g.arc(x0 + u * w, y - f(u), 17, 0, 7); g.fillStyle = "#fff"; g.fill(); if (u > hitAt) outline("УДАР", x0 + hitAt * w - 125, 270, 62, "#ff5a4d"); if (u > hitAt + 0.33) outline("тишина", x0 + (hitAt + 0.33) * w + 60, 560, 56, "#9fc4ff"); }); },
  dust(p, s, col = "#f3e2c4") { k.fx(() => { const a = k.px(p), r = rng(5), u = out(s * 1.8); g.globalAlpha = clamp(1.6 - s * 2.2); for (let i = 0; i < 14; i++) { const an = -Math.PI * r(), d = (130 + 300 * r()) * u, q = (26 + 60 * r()) * (0.5 + u * 0.7); g.beginPath(); g.arc(a[0] + Math.cos(an) * d * 1.3, a[1] + Math.sin(an) * d * 0.5 - 10, q, 0, 7); g.fillStyle = col; g.fill(); g.lineWidth = 7; g.strokeStyle = INK; g.stroke(); } g.globalAlpha = 1; }); },
  stars(p, s) { k.fx(() => { const a = k.px(p); for (let i = 0; i < 5; i++) { const q = s * 5 + (i * Math.PI * 2) / 5, x = a[0] + Math.cos(q) * 125, y = a[1] + Math.sin(q) * 34; k.star(x, y, 30, q, "#ffd23f"); } }); },
  star(x, y, r, a, col) { g.beginPath(); for (let i = 0; i < 10; i++) { const q = a + (i * Math.PI) / 5, d = i % 2 ? r * 0.45 : r; g[i ? "lineTo" : "moveTo"](x + Math.cos(q) * d, y + Math.sin(q) * d); } g.closePath(); g.fillStyle = col; g.fill(); g.lineWidth = 6; g.strokeStyle = INK; g.stroke(); },
  spark(p, u) { k.fx(() => { const a = k.px(p); g.globalAlpha = 1 - u * 0.6; for (let i = 0; i < 9; i++) { const q = (i * Math.PI * 2) / 9, d = 60 + 130 * out(u); g.beginPath(); g.moveTo(a[0] + Math.cos(q) * d, a[1] + Math.sin(q) * d); g.lineTo(a[0] + Math.cos(q) * (d + 70), a[1] + Math.sin(q) * (d + 70)); g.lineWidth = 22; g.strokeStyle = INK; g.stroke(); g.lineWidth = 11; g.strokeStyle = "#ffd23f"; g.stroke(); } g.globalAlpha = 1; }); },
  glint(p, s) { k.fx(() => { const a = k.px(p), z = 1 + 0.3 * Math.sin(s * 12); for (const q of [0, Math.PI / 2]) { g.beginPath(); g.ellipse(a[0], a[1], 170 * z, 10, q, 0, 7); g.fillStyle = "rgba(255,255,255,.95)"; g.fill(); } }); },
  flash(col, s) { k.fx(() => { g.globalAlpha = 0.5 * clamp(1 - s * 3); g.fillStyle = col; g.fillRect(0, 0, W, H); g.globalAlpha = 1; }); },
  speed(u) { k.fx(() => { const r = rng(Math.floor(k.t * 15)); g.globalAlpha = 0.5; for (let i = 0; i < 26; i++) { const a = r() * 7, d = 820 + r() * 300; g.beginPath(); g.moveTo(540 + Math.cos(a) * d, 900 + Math.sin(a) * d * 1.3); g.lineTo(540 + Math.cos(a - 0.012) * 1600, 900 + Math.sin(a - 0.012) * 2000); g.lineTo(540 + Math.cos(a + 0.012) * 1600, 900 + Math.sin(a + 0.012) * 2000); g.fillStyle = "#fff"; g.fill(); } g.globalAlpha = 1; }); },
  say(text, p, u) { k.fx(() => { if (u <= 0) return; const a = k.px(p); g.font = `900 50px ${FONT}`; const w = g.measureText(text).width + 70, x = clamp(a[0], w / 2 + 30, W - w / 2 - 30); g.save(); g.translate(x, a[1] - 70); g.scale(back(u), back(u)); g.lineWidth = 10; g.strokeStyle = INK; g.fillStyle = "#fff"; g.beginPath(); g.moveTo(-24, 40); g.lineTo(a[0] - x, 100); g.lineTo(28, 40); g.stroke(); g.fill(); g.beginPath(); g.roundRect(-w / 2, -54, w, 104, 46); g.stroke(); g.fill(); g.beginPath(); g.moveTo(-20, 38); g.lineTo(24, 38); g.lineTo(10, 58); g.fill(); g.fillStyle = INK; g.textAlign = "center"; g.fillText(text, 0, 16); g.restore(); }); },
  tagOn(obj, text, u) { k.fx(() => { if (u <= 0) return; obj.updateWorldMatrix(true, false); const a = k.on(obj); g.save(); g.translate(a[0] - 250, a[1] - 190); g.lineWidth = 12; g.strokeStyle = INK; g.beginPath(); g.moveTo(60, 40); g.lineTo(215, 165); g.stroke(); g.scale(back(u), back(u)); g.font = `900 64px ${FONT}`; const w = g.measureText(text).width + 60; g.beginPath(); g.roundRect(-w / 2, -55, w, 105, 26); g.fillStyle = "#ff5a3c"; g.fill(); g.stroke(); g.fillStyle = "#fff"; g.textAlign = "center"; g.fillText(text, 0, 21); g.restore(); }); },
  beams(p, sats, u, s) { k.fx(() => { const a = k.px(p); sats.forEach((o, i) => { const q = clamp(u * 2 - i * 0.3); if (q <= 0) return; o.updateWorldMatrix(true, false); const b = k.on(o, [0, -0.5, 0]); g.setLineDash([34, 24]); g.lineDashOffset = -s * 160; g.lineWidth = 20; g.strokeStyle = INK; g.beginPath(); g.moveTo(...b); g.lineTo(lerp(b[0], a[0], q), lerp(b[1], a[1], q)); g.stroke(); g.lineWidth = 11; g.strokeStyle = "#5dffb0"; g.stroke(); g.setLineDash([]); }); const z = 1 + 0.25 * Math.sin(s * 14); g.beginPath(); g.arc(a[0], a[1], 30 * z, 0, 7); g.fillStyle = "#ff3b30"; g.fill(); g.lineWidth = 10; g.strokeStyle = "#fff"; g.stroke(); if (u > 0.8) outline("Нашёл!", a[0] + 10, a[1] - 95, 78); }); },
  smoke(p, s) { k.fx(() => { const a = k.px(p); for (let i = 0; i < 5; i++) { const u = (s * 0.7 + i / 5) % 1; g.globalAlpha = 0.5 * (1 - u); g.beginPath(); g.arc(a[0] + 25 * Math.sin(u * 6 + i), a[1] - 260 * u, 14 + 34 * u, 0, 7); g.fillStyle = "#fff"; g.fill(); } g.globalAlpha = 1; }); },
  // ---- drawn on the puppet's own canvas ----
  thumb(q, [x, y]) {
    q.save(); q.translate(x, y); q.rotate(-0.12);
    shape(q, "#fff", (p) => { p.moveTo(-0.11, 0.0); p.quadraticCurveTo(-0.1, -0.06, -0.075, -0.13); p.quadraticCurveTo(-0.055, -0.2, -0.01, -0.185); p.quadraticCurveTo(0.03, -0.165, 0.01, -0.08); p.lineTo(0.0, 0.02); }, 0.02);
    shape(q, "#fff", (p) => p.roundRect(-0.12, -0.065, 0.16, 0.18, 0.05), 0.02);
    for (let i = 0; i < 4; i++) shape(q, "#fff", (p) => p.roundRect(-0.03, -0.075 + i * 0.047, 0.125 - Math.abs(i - 1.2) * 0.012, 0.052, 0.026), 0.014);
    q.restore();
  },
  goo(q, feet, s) { for (const [x, y] of feet) { shape(q, "#ff6fb5", (p) => p.ellipse(x + 0.04, 0.005, 0.17, 0.028, 0, 0, 7), 0.016); for (let i = 0; i < 5; i++) { const a = x - 0.06 + i * 0.05, h = y + 0.02; q.strokeStyle = "#ff6fb5"; q.lineWidth = 0.022 - 0.1 * y; q.beginPath(); q.moveTo(a, -h + 0.01); q.quadraticCurveTo(a + 0.015 * Math.sin(s * 9 + i), -h / 2, a + (i - 2) * 0.02, 0.005); q.stroke(); } } },
  endCard(u) { k.fx(() => { if (u <= 0) return; g.globalAlpha = smooth(u); g.fillStyle = "rgba(13,24,52,.8)"; g.fillRect(0, 0, W, H); g.save(); g.translate(0, 60 * (1 - out(u))); outline("ParkSense", 540, 620, 150, "#fff", 0.14); g.textAlign = "center"; g.fillStyle = "#9fc4ff"; g.font = "700 50px 'Segoe UI'"; g.fillText("пояс, который не молчит", 540, 705); g.beginPath(); g.roundRect(110, 800, 860, 230, 40); g.fillStyle = "#ffd23f"; g.fill(); g.lineWidth = 10; g.strokeStyle = INK; g.stroke(); g.fillStyle = INK; g.font = `900 58px ${FONT}`; g.fillText("Учебный прототип.", 540, 895); g.fillText("Не медицинский прибор.", 540, 975); g.fillStyle = "#c9d8f5"; g.font = "600 34px 'Segoe UI'"; ["Это симуляция: устройство ещё собираем.", "Анимация: Claude Code, three.js.", "Голос: ElevenLabs (Roger)."].forEach((x, i) => g.fillText(x, 540, 1120 + i * 52)); g.restore(); g.globalAlpha = 1; }); },
};

// ---------- captions ----------
const groups = timeline.lines.flatMap((l) => {
  const o = []; let c = null;
  for (const w of l.words) {
    const joined = c ? `${c.w} ${w.w}` : w.w;
    if (c && !/[.,:!?]$/.test(c.w) && joined.length <= 12 && c.n < 3 && (c.w.length <= 3 || w.w.length <= 4)) { c.w = joined; c.b = w.b; c.n++; } else o.push((c = { ...w, n: 1 }));
  }
  o.forEach((x, i) => { if (o[i + 1]) x.b = o[i + 1].a; else x.b += 0.1; });
  return o;
});
function captions(t) {
  const c = groups.find((x) => t >= x.a && t < x.b);
  if (!c) return;
  const z = lerp(0.82, 1, back(ramp(t - c.a, 0, 0.11)));
  g.save();
  g.translate(W / 2, 1360);
  g.scale(z, z);
  g.shadowColor = "rgba(0,0,0,.45)"; g.shadowBlur = 16; g.shadowOffsetY = 8;
  g.font = `900 104px ${FONT}`;
  const fit = Math.min(1, 980 / g.measureText(c.w).width);
  g.scale(fit, fit);
  outline(c.w, 0, 0, 104, "#fff", 0.2);
  g.restore();
}

let lastShot = -1;
export function frame(t) {
  let i = starts.findLastIndex((x) => t >= x);
  if (i < 0) i = 0;
  const shot = SHOTS[i], s = t - starts[i];
  for (const o of props) { o.visible = false; o.removeFromParent(); }
  later.length = 0;
  Object.assign(k, { t, S: getSet(shot.set), start: starts[i], len: ends[i] - starts[i] });
  k.scene = k.S.scene;
  k.scene.environment = env;
  k.S.score?.(false);
  shot.draw(k, s, clamp(s / k.len));
  k.scene.updateMatrixWorld();
  pass.scene = ao.scene = k.scene;
  ao.enabled = shot.set !== "space";
  if (i !== lastShot) { composer.render(); renderer.getContext().finish(); } // the first frame of a new scene can come out incomplete
  lastShot = i;
  composer.render();
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.drawImage(renderer.domElement, 0, 0, W, H);
  for (const fn of later) { g.save(); fn(); g.restore(); }
  const end = shot === SHOTS.at(-1) && s > 0.75;
  if (!end) captions(t);
  if (!end) {
    g.font = "800 30px 'Segoe UI'"; g.textAlign = "center"; g.beginPath(); g.roundRect(W / 2 - 112, 44, 224, 52, 26); g.fillStyle = "rgba(20,18,28,.62)"; g.fill(); g.fillStyle = "#fff"; g.fillText("СИМУЛЯЦИЯ", W / 2, 81);
  }
}

window.film = {
  duration: timeline.duration, cues, starts,
  async shot(t, q = 0.93) {
    frame(t);
    const b = new Uint8Array(await (await new Promise((r) => view.toBlob(r, "image/jpeg", q))).arrayBuffer());
    let s = "";
    for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768));
    return btoa(s);
  },
};
