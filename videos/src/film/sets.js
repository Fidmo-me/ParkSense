// AI-DRAFT: the 3D places: home, hallway, daughter's flat, winter park, road, space, workbench.
import * as THREE from "three";
import { cyl, FONT, makeBelt, mat, mesh, rbox, sign, tex } from "./gear.js";
import { rng } from "./util.js";

const NOISE = `
float h(vec3 p){p=fract(p*.3183099+.1);p*=17.;return fract(p.x*p.y*p.z*(p.x+p.y+p.z));}
float n3(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);
return mix(mix(mix(h(i),h(i+vec3(1,0,0)),f.x),mix(h(i+vec3(0,1,0)),h(i+vec3(1,1,0)),f.x),f.y),mix(mix(h(i+vec3(0,0,1)),h(i+vec3(1,0,1)),f.x),mix(h(i+vec3(0,1,1)),h(i+vec3(1,1,1)),f.x),f.y),f.z);}
float fbm(vec3 p){float a=.5,s=0.;for(int i=0;i<6;i++){s+=a*n3(p);p=p*2.03+7.1;a*=.5;}return s;}`;

function sky(scene, top = "#1c74e0", low = "#bfe3ff") {
  const m = new THREE.ShaderMaterial({
    side: THREE.BackSide, depthWrite: false, fog: false, uniforms: { top: { value: new THREE.Color(top) }, low: { value: new THREE.Color(low) }, t: { value: 0 } },
    vertexShader: "varying vec3 v;void main(){v=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}",
    fragmentShader: `varying vec3 v;uniform vec3 top,low;uniform float t;${NOISE}
void main(){vec3 d=normalize(v);float y=max(d.y,0.);vec3 c=mix(low,top,pow(y,.55));
vec2 q=d.xz/(d.y+.18)*1.5;float f=fbm(vec3(q+t*.03,3.));float l=fbm(vec3(q+vec2(.12,-.1)+t*.03,3.));
float a=smoothstep(.5,.68,f)*smoothstep(.02,.16,d.y);c=mix(c,mix(vec3(1.),vec3(.72,.8,.92),smoothstep(0.,.14,l-.5)),a*.95);gl_FragColor=vec4(c,1.);}`,
  });
  const o = new THREE.Mesh(new THREE.SphereGeometry(400, 48, 32), m);
  scene.add(o);
  return (t) => (m.uniforms.t.value = t);
}

function sun(scene, pos, power, area, color = 0xfff0d8, look = [0, 0, 0], size = 4096) {
  const l = new THREE.DirectionalLight(color, power);
  l.position.set(...pos);
  l.target.position.set(...look);
  l.castShadow = true;
  l.shadow.mapSize.set(size, size);
  Object.assign(l.shadow.camera, { left: -area, right: area, top: area, bottom: -area, near: 0.5, far: 120 });
  l.shadow.bias = -0.0004;
  l.shadow.normalBias = 0.02;
  l.shadow.radius = 5;
  scene.add(l, l.target);
  return l;
}

// ---------- textures ----------
const woodTex = (a, b, rep) => tex(1024, 1024, (c) => {
  const r = rng(3);
  for (let i = 0; i < 8; i++) for (let j = -1; j < 3; j++) {
    const y = i * 128, x = j * 512 + (i % 2) * 256, k = r();
    c.fillStyle = `hsl(${a[0] + k * 6},${a[1]}%,${a[2] + k * 9}%)`;
    c.fillRect(x, y, 510, 126);
    c.strokeStyle = b; c.globalAlpha = 0.2;
    for (let n = 0; n < 12; n++) { c.lineWidth = 1 + r() * 2.5; const q = y + r() * 124, w = r() * 8; c.beginPath(); c.moveTo(x, q); c.bezierCurveTo(x + 170, q + w, x + 340, q - w, x + 510, q); c.stroke(); }
    c.globalAlpha = 1;
  }
}, rep);
const wallTex = (bg, fg, rep) => tex(256, 256, (c) => {
  c.fillStyle = bg; c.fillRect(0, 0, 256, 256); c.strokeStyle = fg; c.lineWidth = 7; c.lineCap = "round";
  for (const [x, y] of [[64, 64], [192, 192]]) for (const k of [-1, 1]) {
    c.beginPath(); c.moveTo(x, y + 34); c.quadraticCurveTo(x + k * 4, y - 30, x + k * 26, y - 26); c.quadraticCurveTo(x + k * 44, y - 12, x + k * 24, y + 2); c.stroke();
  }
}, rep);
const rugTex = (bg = "#b3202c") => tex(1536, 1024, (c, w, h) => {
  c.fillStyle = "#f2e3c0"; c.fillRect(0, 0, w, h);
  c.fillStyle = "#14315f"; c.fillRect(36, 36, w - 72, h - 72);
  c.fillStyle = "#f5b83d"; c.fillRect(150, 150, w - 300, h - 300);
  c.fillStyle = bg; c.fillRect(170, 170, w - 340, h - 340);
  const horn = (x, y, s, col, a) => {
    c.save(); c.translate(x, y); c.rotate(a); c.strokeStyle = col; c.lineWidth = s * 0.2; c.lineCap = "round";
    for (const k of [-1, 1]) { c.beginPath(); c.moveTo(0, s * 0.7); c.bezierCurveTo(0, -s * 0.5, k * s * 0.5, -s * 0.9, k * s * 0.8, -s * 0.35); c.bezierCurveTo(k * s * 0.9, 0, k * s * 0.45, s * 0.1, k * s * 0.42, -s * 0.22); c.stroke(); }
    c.restore();
  };
  for (let i = 0; i < 12; i++) { horn(130 + i * 116, 96, 40, "#f5b83d", 0); horn(130 + i * 116, h - 96, 40, "#f5b83d", Math.PI); }
  for (let i = 0; i < 6; i++) { horn(96, 220 + i * 116, 40, "#f5b83d", -Math.PI / 2); horn(w - 96, 220 + i * 116, 40, "#f5b83d", Math.PI / 2); }
  for (const x of [430, 768, 1106]) {
    c.save(); c.translate(x, h / 2); c.rotate(Math.PI / 4); c.fillStyle = "#14315f"; c.fillRect(-120, -120, 240, 240); c.strokeStyle = "#f5b83d"; c.lineWidth = 12; c.strokeRect(-120, -120, 240, 240); c.restore();
    for (let a = 0; a < 4; a++) horn(x + Math.sin((a * Math.PI) / 2) * 60, h / 2 - Math.cos((a * Math.PI) / 2) * 60, 62, "#f2e3c0", (a * Math.PI) / 2);
    for (let a = 0; a < 4; a++) horn(x + Math.sin((a * Math.PI) / 2) * 235, h / 2 - Math.cos((a * Math.PI) / 2) * 235, 50, "#f5b83d", (a * Math.PI) / 2);
  }
});
const picture = (kind) => (c, w, h) => {
  c.fillStyle = "#7a4a22"; c.fillRect(0, 0, w, h); c.fillStyle = "#e7c58a"; c.fillRect(14, 14, w - 28, h - 28); c.save(); c.beginPath(); c.rect(26, 26, w - 52, h - 52); c.clip();
  if (kind === "steppe") {
    const g = c.createLinearGradient(0, 0, 0, h); g.addColorStop(0, "#3fa7ff"); g.addColorStop(1, "#dff3ff"); c.fillStyle = g; c.fillRect(0, 0, w, h);
    c.fillStyle = "#ffd23f"; c.beginPath(); c.arc(w * 0.75, h * 0.3, h * 0.1, 0, 7); c.fill();
    c.fillStyle = "#8f9fd0"; c.beginPath(); c.moveTo(0, h * 0.65); for (let i = 0; i <= 8; i++) c.lineTo((i * w) / 8, h * (i % 2 ? 0.38 : 0.6)); c.lineTo(w, h); c.lineTo(0, h); c.fill();
    c.fillStyle = "#86b64b"; c.fillRect(0, h * 0.64, w, h); c.fillStyle = "#fff"; c.beginPath(); c.arc(w * 0.32, h * 0.74, h * 0.12, Math.PI, 0); c.fill(); c.fillStyle = "#c0392b"; c.fillRect(w * 0.29, h * 0.66, w * 0.05, h * 0.08);
  } else {
    c.fillStyle = "#f7e9d0"; c.fillRect(0, 0, w, h); c.fillStyle = "#15131a"; c.textAlign = "center"; c.font = `900 ${h * 0.16}px ${FONT}`; c.fillText("КОВЁР", w * 0.3, h * 0.34); c.fillText("ДЕД", w * 0.74, h * 0.34);
    c.font = `900 ${h * 0.42}px ${FONT}`; c.fillStyle = "#d62839"; c.fillText(kind.split(":")[0], w * 0.3, h * 0.82); c.fillStyle = "#1f6feb"; c.fillText(kind.split(":")[1], w * 0.74, h * 0.82); c.fillStyle = "#15131a"; c.fillText(":", w * 0.53, h * 0.78);
  }
  c.restore();
};

// ---------- furniture ----------
function plant(x, z, s = 1) {
  const g = new THREE.Group(), leaf = mat(0x2f9e4f, 0.6, { side: THREE.DoubleSide }), r = rng(x * 10 + 50);
  g.add(cyl(0.2, 0.14, 0.34, mat(0xf2f2ee, 0.5), 0, 0.17, 0));
  for (let i = 0; i < 22; i++) {
    const sh = new THREE.Shape(); sh.moveTo(0, 0); sh.quadraticCurveTo(0.12, 0.3, 0, 0.62); sh.quadraticCurveTo(-0.12, 0.3, 0, 0);
    const l = mesh(new THREE.ShapeGeometry(sh), leaf, 0, 0.32, 0); l.rotation.set(0, i * 2.4, 0); l.rotateX(0.25 + r() * 0.9); l.scale.setScalar(0.7 + r() * 0.6); g.add(l);
  }
  g.position.set(x, 0, z); g.scale.setScalar(s);
  return g;
}
function armchair(color) {
  const g = new THREE.Group(), m = mat(color, 0.9);
  g.add(rbox(0.95, 0.3, 0.9, 0.1, m, 0, 0.35, 0), rbox(0.95, 0.85, 0.25, 0.11, m, 0, 0.8, -0.38), rbox(0.2, 0.45, 0.9, 0.09, m, -0.5, 0.55, 0), rbox(0.2, 0.45, 0.9, 0.09, m, 0.5, 0.55, 0), rbox(0.45, 0.4, 0.14, 0.07, mat(0xffd23f, 0.9), 0.05, 0.72, -0.2));
  for (const x of [-0.4, 0.4]) for (const z of [-0.35, 0.35]) g.add(cyl(0.03, 0.02, 0.2, mat(0x5b3a20), x, 0.1, z));
  return g;
}
function table(w = 1.3, d = 0.75, h = 0.72) {
  const g = new THREE.Group(), m = mat(0xa8672f, 0.5);
  g.add(rbox(w, 0.06, d, 0.03, m, 0, h, 0));
  for (const x of [-1, 1]) for (const z of [-1, 1]) g.add(cyl(0.035, 0.025, h, m, x * (w / 2 - 0.1), h / 2, z * (d / 2 - 0.1)));
  return g;
}
function teaSet() {
  const g = new THREE.Group(), w = mat(0xffffff, 0.2), b = mat(0x1f6feb, 0.3);
  const pot = mesh(new THREE.SphereGeometry(0.15, 40, 28), w, 0, 0.14, 0); pot.scale.y = 0.85;
  const spout = cyl(0.022, 0.045, 0.2, w, 0.18, 0.17, 0); spout.rotation.z = -0.8;
  const han = mesh(new THREE.TorusGeometry(0.08, 0.017, 12, 30), w, -0.17, 0.15, 0);
  g.add(pot, spout, han, cyl(0.07, 0.08, 0.03, b, 0, 0.27, 0), mesh(new THREE.SphereGeometry(0.025, 16, 12), b, 0, 0.3, 0), mesh(new THREE.TorusGeometry(0.146, 0.011, 8, 50), b, 0, 0.13, 0).rotateX(Math.PI / 2));
  for (const [x, z] of [[0.36, 0.08], [-0.36, 0.12]]) g.add(mesh(new THREE.SphereGeometry(0.075, 30, 16, 0, 7, Math.PI / 2, Math.PI / 2), mat(0xffffff, 0.2, { side: THREE.DoubleSide }), x, 0.08, z), mesh(new THREE.CircleGeometry(0.068, 30), mat(0xb5651d, 0.2), x, 0.066, z).rotateX(-Math.PI / 2));
  const r = rng(2); g.add(cyl(0.16, 0.1, 0.05, b, 0.05, 0.03, 0.26));
  for (let i = 0; i < 12; i++) { const k = rbox(0.075, 0.055, 0.06, 0.02, mat(0xe0a04a, 0.8), 0.05 + (r() - 0.5) * 0.2, 0.07 + r() * 0.07, 0.26 + (r() - 0.5) * 0.17); k.rotation.set(r() * 3, r() * 3, r() * 3); g.add(k); }
  return g;
}
function books(w) {
  const g = new THREE.Group(), r = rng(11); let x = -w / 2;
  while (x < w / 2 - 0.05) { const t = 0.035 + r() * 0.045, h = 0.2 + r() * 0.12; g.add(rbox(t, h, 0.18, 0.008, mat(new THREE.Color().setHSL(r(), 0.65, 0.5), 0.8), x + t / 2, h / 2, 0)); x += t + 0.004; }
  return g;
}

/** A room 8 x 7 m, open towards the camera; the sun comes through the left window. */
function room({ wall, wall2, floor = [28, 52, 46], rug, warm = 1.15, windowView = "#9fd4ff" }) {
  const s = new THREE.Scene(), W = 4, D = 3, H = 3;
  s.background = new THREE.Color(windowView);
  const f = mesh(new THREE.PlaneGeometry(8, 9), mat(0xffffff, 0.45, { map: woodTex(floor, "#2b1608", [2.2, 2.6]) }), 0, 0, 1.5); f.rotation.x = -Math.PI / 2; s.add(f);
  const wm = mat(0xffffff, 0.95, { map: wallTex(wall, wall2, [1, 1]) });
  const block = (w, h, d, x, y, z) => {
    const b = mesh(new THREE.BoxGeometry(w, h, d), wm, x, y, z), uv = b.geometry.attributes.uv, l = Math.max(w, d);
    for (let i = 0; i < uv.count; i++) uv.setXY(i, uv.getX(i) * l * 1.6, uv.getY(i) * h * 1.6);
    s.add(b);
  };
  block(8.4, H, 0.2, 0, H / 2, -D - 0.1);
  block(0.2, 0.9, 9, -W - 0.1, 0.45, 1.5); block(0.2, 0.5, 9, -W - 0.1, H - 0.25, 1.5);
  block(0.2, H, 2.2, -W - 0.1, H / 2, -1.9); block(0.2, H, 4, -W - 0.1, H / 2, 4);
  block(0.2, H, 9, W + 0.1, H / 2, 1.5);
  const white = mat(0xe9e6df, 0.6);
  for (const z of [-0.8, 0.6, 2]) s.add(rbox(0.12, 1.62, 0.07, 0.02, white, -W, 1.7, z));
  for (const y of [0.92, 1.75, 2.5]) s.add(rbox(0.12, 0.07, 2.8, 0.02, white, -W, y, 0.6));
  s.add(rbox(0.34, 0.06, 3, 0.02, white, -W + 0.1, 0.88, 0.6));
  s.add(rbox(8, 0.14, 0.05, 0.02, white, 0, 0.07, -D + 0.02), rbox(0.05, 0.14, 9, 0.02, white, W - 0.02, 0.07, 1.5));
  const cur = mat(0xfff0c2, 0.9, { side: THREE.DoubleSide });
  for (const z of [-1.05, 2.25]) { const p = new THREE.PlaneGeometry(0.75, 2.3, 60, 1); for (let i = 0; i < p.attributes.position.count; i++) p.attributes.position.setZ(i, 0.06 * Math.sin(p.attributes.position.getX(i) * 40)); p.computeVertexNormals(); const c = mesh(p, cur, -W + 0.14, 1.55, z); c.rotation.y = Math.PI / 2; s.add(c); }
  const ceil = new THREE.Mesh(new THREE.PlaneGeometry(8.4, 9.4), mat(0xfdf6ea, 1)); ceil.rotation.x = Math.PI / 2; ceil.position.set(0, H, 1.4); s.add(ceil);
  for (const [w, d, x, z] of [[8, 0.12, 0, -D + 0.05], [0.12, 9, W - 0.05, 1.5]]) s.add(rbox(w, 0.12, d, 0.04, white, x, H - 0.06, z));
  if (rug) {
    const p = new THREE.PlaneGeometry(3.6, 2.3, 160, 20), a = p.attributes.position;
    for (let i = 0; i < a.count; i++) { const x = a.getX(i), y = a.getY(i); a.setZ(i, 0.02 + 0.115 * Math.exp(-(((x + 1.25 + 0.06 * Math.sin(y * 3)) / 0.1) ** 2)) + 0.004 * Math.sin(x * 9) * Math.sin(y * 7)); }
    p.computeVertexNormals();
    const r = mesh(p, mat(0xffffff, 0.95, { map: rugTex(), side: THREE.DoubleSide })); r.rotation.x = -Math.PI / 2; r.position.set(0.55, 0, 0); s.add(r);
  }
  s.add(new THREE.HemisphereLight(0xffffff, 0xd9a878, 1.0));
  sun(s, [-9, 6.2, 2.6], 3.3, 7, 0xffe2b0, [0, 0, 0]);
  const key = sun(s, [2.5, 6, 9], warm, 7, 0xfff4e6, [0, 0.5, -1]); key.shadow.radius = 9;
  s.environmentIntensity = 0.4;
  return s;
}

function home() {
  const s = room({ wall: "#2f9c95", wall2: "#4db3ab", rug: true });
  const t = table(); t.position.set(2.45, 0, -0.9); const tea = teaSet(); tea.position.set(0, 0.75, 0); t.add(tea); s.add(t);
  const ch = armchair(0xe8b04a); ch.position.set(-2.7, 0, -1.9); ch.rotation.y = 0.5; s.add(ch);
  s.add(plant(3.4, -2.3, 1.3), plant(-3.5, -0.6, 0.9));
  const shelf = new THREE.Group(), wood = mat(0x8a5128, 0.6);
  for (const y of [0, 0.5, 1]) { shelf.add(rbox(1.5, 0.05, 0.28, 0.01, wood, 0, y, 0)); if (y < 1) { const b = books(1.0); b.position.set(y ? -0.15 : 0.15, y + 0.03, 0); shelf.add(b); } }
  for (const x of [-0.74, 0.74]) shelf.add(rbox(0.05, 1.05, 0.28, 0.01, wood, x, 0.5, 0)); shelf.position.set(1.7, 1.45, -2.84); s.add(shelf);
  const p = sign(1.15, 0.8, picture("steppe")); p.position.set(-0.6, 2.15, -2.96); s.add(p);
  const a = sign(0.95, 0.66, picture("0:0")), b = sign(0.95, 0.66, picture("1:0")); for (const q of [a, b]) { q.position.set(0.45, 1.5, -2.95); s.add(q); }
  const lamp = new THREE.Group(); lamp.add(cyl(0.18, 0.2, 0.04, wood, 0, 0.02, 0), cyl(0.02, 0.02, 1.6, wood, 0, 0.8, 0), mesh(new THREE.CylinderGeometry(0.16, 0.28, 0.34, 40, 1, true), new THREE.MeshStandardMaterial({ color: 0xffe9b8, emissive: 0xffc860, emissiveIntensity: 0.5, side: THREE.DoubleSide }), 0, 1.65, 0)); lamp.position.set(-1.75, 0, -2.6); s.add(lamp);
  return { scene: s, score: (n) => { a.visible = !n; b.visible = !!n; } };
}

function hall() {
  const s = room({ wall: "#d9785a", wall2: "#e58e70", floor: [24, 40, 38] });
  const d = new THREE.Group(), m = mat(0x2c5aa0, 0.5), w = mat(0xfff6e6, 0.5);
  d.add(rbox(1.15, 2.3, 0.1, 0.02, w, 0, 1.15, 0), rbox(0.95, 2.1, 0.12, 0.02, m, 0, 1.06, 0.02));
  for (const [y, h] of [[1.55, 0.8], [0.6, 0.75]]) d.add(rbox(0.66, h, 0.05, 0.02, mat(0x3a6fc0, 0.5), 0, y, 0.07));
  d.add(mesh(new THREE.SphereGeometry(0.05, 24, 16), mat(0xffd56b, 0.2, { metalness: 0.9 }), -0.37, 1.05, 0.13));
  d.position.set(2.6, 0, -2.9); s.add(d);
  const matt = mesh(new THREE.PlaneGeometry(1.1, 0.6), mat(0xffffff, 1, { map: tex(660, 360, (c) => { c.fillStyle = "#6b4a2b"; c.fillRect(0, 0, 660, 360); c.strokeStyle = "#e9d3a6"; c.lineWidth = 14; c.strokeRect(24, 24, 612, 312); c.fillStyle = "#e9d3a6"; c.textAlign = "center"; c.font = `900 96px ${FONT}`; c.fillText("НЕ СПЕШИ", 330, 215); }) })); matt.rotation.x = -Math.PI / 2; matt.position.set(2.6, 0.015, -2.2); s.add(matt);
  const rack = new THREE.Group(); rack.add(rbox(1.3, 0.1, 0.06, 0.02, mat(0x7b4a25), 0, 1.75, 0));
  [[-0.45, 0x8b5cf6], [0, 0x33524a], [0.45, 0xe8b04a]].forEach(([x, c]) => { const k = rbox(0.34, 0.85, 0.16, 0.08, mat(c, 0.95), x, 1.28, 0.1); rack.add(k, cyl(0.02, 0.02, 0.12, mat(0xd8dde6, 0.3), x, 1.74, 0.07).rotateX(Math.PI / 2)); }); rack.position.set(0.5, 0, -2.95); s.add(rack);
  const p = sign(0.9, 0.65, picture("steppe")); p.position.set(-1.3, 1.8, -2.96); s.add(p);
  s.add(plant(-2.6, -2.3, 1.4));
  const bench = rbox(1.2, 0.12, 0.4, 0.04, mat(0xb5793f, 0.6), 0.5, 0.42, -2.7); s.add(bench, rbox(0.08, 0.4, 0.36, 0.02, mat(0x7b4a25), 0, 0.2, -2.7), rbox(0.08, 0.4, 0.36, 0.02, mat(0x7b4a25), 1, 0.2, -2.7));
  return { scene: s };
}

function flat() {
  const s = room({ wall: "#f2b84b", wall2: "#f7c96c", floor: [32, 30, 60], warm: 1.1 });
  const sofa = new THREE.Group(), m = mat(0x2aa198, 0.95);
  sofa.add(rbox(2.5, 0.35, 0.95, 0.12, m, 0, 0.35, 0), rbox(2.5, 0.8, 0.3, 0.13, m, 0, 0.75, -0.38), rbox(0.26, 0.55, 0.95, 0.12, m, -1.25, 0.5, 0), rbox(0.26, 0.55, 0.95, 0.12, m, 1.25, 0.5, 0));
  for (const [x, c] of [[-0.85, 0xe8374a], [0.85, 0xffffff]]) { const k = rbox(0.5, 0.45, 0.16, 0.08, mat(c, 0.95), x, 0.75, -0.16); k.rotation.z = x * 0.15; sofa.add(k); } sofa.position.set(0, 0, -1.9); s.add(sofa);
  const t = table(1.1, 0.6, 0.42); t.position.set(0.2, 0, -0.3); s.add(t);
  s.add(plant(-2.6, -2.2, 1.5), plant(2.9, -2.3, 1.1));
  const p = sign(1.3, 0.9, picture("steppe")); p.position.set(0, 2.05, -2.96); s.add(p);
  return { scene: s };
}

// ---------- outside ----------
const snowMat = (rep) => mat(0xffffff, 0.75, {
  map: tex(512, 512, (c) => { const r = rng(8), d = c.createImageData(512, 512); for (let i = 0; i < d.data.length; i += 4) { const v = 228 + r() * 16; d.data[i] = v - 10; d.data[i + 1] = v - 2; d.data[i + 2] = 255; d.data[i + 3] = 255; } c.putImageData(d, 0, 0); }, rep),
});
function ground(size, hill, m) {
  const p = new THREE.PlaneGeometry(size, size, 220, 220), a = p.attributes.position;
  for (let i = 0; i < a.count; i++) a.setZ(i, hill(a.getX(i), -a.getY(i)));
  p.computeVertexNormals();
  const o = mesh(p, m); o.rotation.x = -Math.PI / 2;
  return o;
}
function firs(list) {
  const g = new THREE.Group(), trunk = mat(0x6b4426), m = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.9, side: THREE.DoubleSide });
  const make = (seed) => {
    const o = new THREE.Group(), r = rng(seed); o.add(cyl(0.12, 0.18, 1, trunk, 0, 0.4, 0));
    for (let k = 0; k < 7; k++) {
      const R = 1.45 - k * 0.19, h = 1.0, n = 44, geo = new THREE.ConeGeometry(R, h, n, 4, true), a = geo.attributes.position, col = [];
      for (let i = 0; i < a.count; i++) {
        const y = a.getY(i) / h + 0.5, an = Math.atan2(a.getZ(i), a.getX(i)), j = 1 + (1 - y) * 0.22 * Math.sign(Math.sin(an * 11 + k)) * Math.abs(Math.sin(an * 11 + k)) ** 0.5;
        a.setXYZ(i, a.getX(i) * j, a.getY(i) - (1 - y) ** 2 * 0.25 * j + (r() - 0.5) * 0.05, a.getZ(i) * j);
        const w = THREE.MathUtils.smoothstep(y + (r() - 0.5) * 0.35, 0.3, 0.62), c = new THREE.Color(0x1f7a48).lerp(new THREE.Color(0xffffff), w); col.push(c.r, c.g, c.b);
      }
      geo.setAttribute("color", new THREE.Float32BufferAttribute(col, 3)); geo.computeVertexNormals(); o.add(mesh(geo, m, 0, 1.2 + k * 0.55, 0));
    }
    return o;
  };
  const kinds = [make(1), make(2), make(3)];
  list.forEach(([x, z, s], i) => { const o = kinds[i % 3].clone(); o.position.set(x, -0.1, z); o.scale.setScalar(s); o.rotation.y = i * 1.3; g.add(o); });
  return g;
}
function baiterek() {
  const g = new THREE.Group(), w = mat(0xf6f8fb, 0.4), n = 18;
  const rad = (y) => 2.1 + 5.2 * Math.max(0, (y - 22) / 40) ** 2.2 * 2.2 + 1.6 * Math.max(0, (10 - y) / 10) ** 2;
  for (const dir of [-1, 1]) for (let i = 0; i < n; i++) {
    const pts = []; for (let k = 0; k <= 24; k++) { const y = (k / 24) * 60, a = (i / n) * Math.PI * 2 + dir * y * 0.018; pts.push(new THREE.Vector3(Math.cos(a) * rad(y), y, Math.sin(a) * rad(y))); }
    g.add(mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(pts), 40, 0.2, 5), w));
  }
  for (const y of [12, 24, 36, 46, 54]) g.add(mesh(new THREE.TorusGeometry(rad(y), 0.22, 8, 60), w, 0, y, 0).rotateX(Math.PI / 2));
  g.add(cyl(1.5, 1.5, 60, mat(0xdfe8f2, 0.3), 0, 30, 0), mesh(new THREE.SphereGeometry(6.6, 48, 32), mat(0xffb81c, 0.18, { metalness: 0.65, envMapIntensity: 1.6, emissive: 0x8a5200, emissiveIntensity: 0.5 }), 0, 60, 0));
  return g;
}
function houses(list) {
  const g = new THREE.Group();
  const skins = [["#d9b98a", "#6fb4e8"], ["#e9eef5", "#3b78b8"], ["#c96f4a", "#ffe3a0"], ["#7fa8d8", "#dff1ff"]].map(([b, w]) => tex(256, 512, (c) => {
    const r = rng(b.length + w.charCodeAt(2)); c.fillStyle = b; c.fillRect(0, 0, 256, 512); for (let y = 0; y < 14; y++) for (let x = 0; x < 6; x++) { c.fillStyle = r() > 0.8 ? "#fff2c0" : w; c.fillRect(12 + x * 41, 10 + y * 36, 27, 23); }
  }));
  list.forEach(([x, z, w, h, k]) => {
    g.add(mesh(new THREE.BoxGeometry(w, h, w), mat(0xffffff, 0.6, { map: skins[k % 4] }), x, h / 2, z), rbox(w + 0.5, 0.7, w + 0.5, 0.3, mat(0xffffff), x, h + 0.3, z));
  });
  return g;
}
function flakes(scene, n, box, size = 0.035) {
  const r = rng(77), base = Array.from({ length: n }, () => [r() * box[0], r() * box[1], r() * box[2], r()]), geo = new THREE.BufferGeometry(), a = new Float32Array(n * 3);
  geo.setAttribute("position", new THREE.BufferAttribute(a, 3));
  const dot = tex(64, 64, (c) => { c.fillStyle = "#fff"; c.beginPath(); c.arc(32, 32, 26, 0, 7); c.fill(); });
  const p = new THREE.Points(geo, new THREE.PointsMaterial({ map: dot, size, transparent: true, depthWrite: false })); p.frustumCulled = false; scene.add(p);
  return (t) => { base.forEach(([x, y, z, k], i) => { a[i * 3] = ((x + 0.5 * Math.sin(t + k * 9) + t * 0.3) % box[0]) - box[0] / 2; a[i * 3 + 1] = (((y - t * (0.7 + k * 0.5)) % box[1]) + box[1]) % box[1]; a[i * 3 + 2] = z - box[2] / 2; }); geo.attributes.position.needsUpdate = true; };
}
const outdoor = (s) => {
  s.fog = new THREE.Fog(0xcfe6fb, 45, 230);
  s.add(new THREE.HemisphereLight(0xcfe6ff, 0xc9d8f0, 0.95));
  s.environmentIntensity = 0.45;
};

function park() {
  const s = new THREE.Scene(); outdoor(s);
  const skyT = sky(s); sun(s, [-14, 16, 12], 2.5, 12, 0xffe6bd, [0, 0, -2]);
  const pathW = (z) => 0.35 * Math.sin(z * 0.35);
  s.add(ground(260, (x, z) => { const d = Math.abs(x - pathW(z) * 0 - 0) ; const k = THREE.MathUtils.smoothstep(Math.abs(z), 1.1, 2.2); return k * (0.16 + 0.12 * Math.sin(x * 0.9 + z) * Math.cos(z * 0.7)) + THREE.MathUtils.smoothstep(Math.abs(z), 8, 40) * 1.2 * (0.5 + 0.5 * Math.sin(x * 0.12) * Math.cos(z * 0.1)) + d * 0; }, snowMat([60, 60])));
  const path = mesh(new THREE.PlaneGeometry(60, 2.5), mat(0xb9c4d4, 0.9, { map: tex(1024, 256, (c) => { const r = rng(5); c.fillStyle = "#dbe3ee"; c.fillRect(0, 0, 1024, 256); for (let y = 0; y < 4; y++) for (let x = -1; x < 9; x++) { const v = 170 + r() * 40; c.fillStyle = `rgb(${v},${v + 6},${v + 18})`; c.beginPath(); c.roundRect(x * 128 + (y % 2) * 64 + 5, y * 64 + 5, 118, 54, 10); c.fill(); } c.fillStyle = "rgba(255,255,255,.75)"; for (let i = 0; i < 60; i++) { c.beginPath(); c.ellipse(r() * 1024, r() < 0.5 ? r() * 40 : 216 + r() * 40, 20 + r() * 60, 8 + r() * 12, 0, 0, 7); c.fill(); } }, [12, 1]) }), 0, 0.012, 0); path.rotation.x = -Math.PI / 2; s.add(path);
  const iceShape = new THREE.Shape(), r = rng(21); for (let i = 0; i <= 40; i++) { const a = (i / 40) * Math.PI * 2, q = 1 + 0.16 * Math.sin(a * 3 + 1) + 0.08 * Math.sin(a * 7); iceShape[i ? "lineTo" : "moveTo"](Math.cos(a) * 1.55 * q, Math.sin(a) * 0.72 * q); }
  const ice = mesh(new THREE.ShapeGeometry(iceShape, 40), new THREE.MeshPhysicalMaterial({ color: 0x8fd0f5, roughness: 0.04, metalness: 0.15, clearcoat: 1, envMapIntensity: 2.2 }), 0.2, 0.02, 0.05); ice.rotation.x = -Math.PI / 2; ice.castShadow = false; s.add(ice);
  const trees = []; for (let i = 0; i < 46; i++) { const x = -34 + r() * 68, z = -7 - r() * 34; trees.push([x, z, 0.9 + r() * 0.8]); } trees.push([-4.2, -4.4, 1.1], [5.6, -5, 1.25], [-8, -3.6, 0.9], [9.5, -3.8, 1], [-7, 7, 1], [8, 8, 1.1]); s.add(firs(trees.filter(([x, z]) => !(Math.abs(x - 1.2) < 3.2 && z < -5.5))));
  const b = baiterek(); b.position.set(9, 0, -105); s.add(b);
  s.add(houses([[-32, -95, 13, 40, 0], [-16, -120, 12, 55, 1], [34, -110, 14, 46, 3], [52, -100, 15, 34, 2], [-52, -105, 15, 30, 3], [68, -125, 16, 60, 1], [-70, -120, 18, 48, 2]]));
  const bench = new THREE.Group(), wd = mat(0xb5793f, 0.6), ir = mat(0x23262e, 0.4); for (let i = 0; i < 3; i++) bench.add(rbox(1.7, 0.05, 0.13, 0.02, wd, 0, 0.48, i * 0.15 - 0.15), rbox(1.7, 0.13, 0.05, 0.02, wd, 0, 0.68 + i * 0.16, -0.25)); for (const x of [-0.7, 0.7]) bench.add(rbox(0.06, 0.5, 0.45, 0.02, ir, x, 0.25, 0), rbox(0.06, 0.6, 0.06, 0.02, ir, x, 0.75, -0.29)); bench.add(rbox(1.66, 0.09, 0.44, 0.04, mat(0xffffff), 0, 0.54, 0)); bench.position.set(-2.9, 0.1, -2.1); bench.rotation.y = 0.15; s.add(bench);
  for (const x of [-6, 4.2, 13]) { s.add(cyl(0.05, 0.08, 3.1, ir, x, 1.55, -2.3), mesh(new THREE.SphereGeometry(0.22, 30, 20), new THREE.MeshStandardMaterial({ color: 0xfff6dd, emissive: 0xffe2a0, emissiveIntensity: 0.5 }), x, 3.25, -2.3), mesh(new THREE.SphereGeometry(0.23, 30, 14, 0, 7, 0, 1.1), mat(0xffffff), x, 3.28, -2.3)); }
  const sg = sign(0.8, 0.95, (c, w, h) => { c.fillStyle = "#ffcf24"; c.strokeStyle = "#15131a"; c.lineWidth = 12; c.beginPath(); c.roundRect(8, 8, w - 16, h - 16, 26); c.fill(); c.stroke(); c.fillStyle = "#15131a"; c.textAlign = "center"; c.font = `900 54px ${FONT}`; c.fillText("ОСТОРОЖНО", w / 2, 78, w - 50); c.font = `900 66px ${FONT}`; c.fillText("КАТОК", w / 2, 320, w - 50); c.font = "600 24px 'Segoe UI'"; c.fillText("(случайный)", w / 2, 354); c.lineWidth = 17; c.lineCap = "round"; c.beginPath(); c.arc(112, 130, 20, 0, 7); c.fill(); for (const p of [[128, 155, 165, 205], [165, 205, 235, 175], [165, 205, 230, 225], [138, 168, 95, 190], [138, 168, 185, 140]]) { c.beginPath(); c.moveTo(p[0], p[1]); c.lineTo(p[2], p[3]); c.stroke(); } }); sg.position.set(2.5, 1.25, -1.55); sg.rotation.y = -0.2; s.add(sg, cyl(0.035, 0.035, 1.3, ir, 2.5, 0.6, -1.58));
  const man = new THREE.Group(), sn = mat(0xffffff, 0.8); man.add(mesh(new THREE.SphereGeometry(0.46, 40, 28), sn, 0, 0.4, 0), mesh(new THREE.SphereGeometry(0.33, 40, 28), sn, 0, 1.0, 0), mesh(new THREE.SphereGeometry(0.25, 40, 28), sn, 0, 1.46, 0));
  const eyes = []; for (const x of [-0.09, 0.09]) { const e = mesh(new THREE.SphereGeometry(0.032, 16, 12), mat(0x15131a, 0.3), x, 1.52, 0.225); eyes.push(e); man.add(e); } const nose = mesh(new THREE.ConeGeometry(0.04, 0.28, 16), mat(0xff7a1a), 0, 1.45, 0.36); nose.rotation.x = Math.PI / 2; const mouth = mesh(new THREE.SphereGeometry(0.05, 20, 14), mat(0x15131a), 0, 1.34, 0.21); man.add(nose, mouth, cyl(0.24, 0.2, 0.26, mat(0x2d6cdf, 0.5), 0, 1.76, 0), mesh(new THREE.TorusGeometry(0.21, 0.06, 12, 40), mat(0xe8374a, 0.9), 0, 1.23, 0).rotateX(Math.PI / 2)); for (const k of [-1, 1]) { const a = cyl(0.018, 0.025, 0.6, mat(0x6b4426), k * 0.52, 1.15, 0.05); a.rotation.z = -k * 1.0; man.add(a); } man.position.set(0.9, 0.12, -2.2); s.add(man);
  const fl = flakes(s, 900, [18, 8, 14]);
  return { scene: s, man, update(t, shock = 0) { skyT(t); fl(t); eyes.forEach((e) => e.scale.setScalar(1 + shock * 0.7)); mouth.scale.set(1, 0.35 + 1.1 * shock, 0.6); } };
}

function road() {
  const s = new THREE.Scene(); outdoor(s); const skyT = sky(s, "#1c74e0", "#ffe2bd"); const l = sun(s, [-10, 12, 14], 2.5, 14, 0xffe3b5);
  s.add(ground(600, (x, z) => (Math.abs(z) > 4.5 ? 0.2 + 0.2 * Math.sin(x * 0.4) * Math.cos(z * 0.3) : -0.15), snowMat([120, 120])));
  const rd = mesh(new THREE.PlaneGeometry(600, 8), mat(0xffffff, 0.85, { map: tex(512, 512, (c) => { const r = rng(6); c.fillStyle = "#4a5160"; c.fillRect(0, 0, 512, 512); for (let i = 0; i < 5000; i++) { c.fillStyle = `rgba(${r() > 0.5 ? "255,255,255" : "0,0,0"},.08)`; c.fillRect(r() * 512, r() * 512, 3, 3); } c.fillStyle = "#fff"; c.fillRect(0, 14, 512, 12); c.fillRect(0, 486, 512, 12); c.fillStyle = "#ffd23f"; c.fillRect(0, 249, 280, 14); c.fillStyle = "rgba(240,246,255,.7)"; c.fillRect(0, 0, 512, 9); }, [75, 1]) }), 0, 0.01, 0); rd.rotation.x = -Math.PI / 2; s.add(rd);
  const r = rng(31), h = [], f = []; for (let x = -130; x < 260; x += 17) { h.push([x, -24 - r() * 8, 11 + r() * 3, 14 + r() * 26, Math.floor(r() * 4)]); f.push([x + 6, -8.5, 0.8 + r() * 0.4], [x + 12, 9.5 + r() * 3, 0.8 + r() * 0.4]); } s.add(houses(h), firs(f));
  const b = baiterek(); b.position.set(175, 0, -30); b.scale.setScalar(0.8); s.add(b);
  const ir = mat(0x23262e, 0.4); for (let x = -120; x < 260; x += 22) s.add(cyl(0.07, 0.1, 6, ir, x, 3, -5), rbox(0.1, 0.1, 1.8, 0.04, ir, x, 6, -4.2), rbox(0.3, 0.08, 0.6, 0.04, mat(0xfff6dd), x, 5.93, -3.5));
  return { scene: s, update(t, x = 0) { skyT(t); l.position.set(x - 10, 12, 14); l.target.position.set(x, 0, 0); } };
}

function space() {
  const s = new THREE.Scene(); s.background = new THREE.Color(0x060a1e); s.environmentIntensity = 0.5;
  const r = rng(12), g = new THREE.BufferGeometry(), a = []; for (let i = 0; i < 2500; i++) { const v = new THREE.Vector3(r() - 0.5, r() - 0.5, r() - 0.5).normalize().multiplyScalar(150); a.push(v.x, v.y, v.z); } g.setAttribute("position", new THREE.Float32BufferAttribute(a, 3)); s.add(new THREE.Points(g, new THREE.PointsMaterial({ color: 0xffffff, size: 0.5 })));
  const u = { t: { value: 0 } };
  const earth = new THREE.Mesh(new THREE.SphereGeometry(6, 128, 96), new THREE.ShaderMaterial({ uniforms: u, vertexShader: "varying vec3 p,n;void main(){p=position;n=normalize(normalMatrix*normal);gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}", fragmentShader: `varying vec3 p,n;uniform float t;${NOISE}
void main(){vec3 d=normalize(p);float f=fbm(d*2.1+4.2);vec3 c=mix(vec3(.02,.2,.62),vec3(.05,.5,.85),smoothstep(.3,.52,f));float g=fbm(d*9.);c=mix(c,mix(vec3(.2,.6,.22),vec3(.85,.72,.4),smoothstep(.42,.62,g)),smoothstep(.5,.52,f));
float k=fbm(d*4.+vec3(t*.03,0,1.));c=mix(c,vec3(1.),smoothstep(.56,.74,k)*.85);float l=clamp(dot(n,normalize(vec3(-.5,.7,.6)))*.95+.12,0.05,1.);c*=l;c+=vec3(.25,.55,1.)*pow(1.-max(n.z,0.),2.6)*.9;gl_FragColor=vec4(c,1.);}` })); earth.position.y = -6; s.add(earth);
  const halo = new THREE.Mesh(new THREE.SphereGeometry(6.5, 96, 64), new THREE.ShaderMaterial({ side: THREE.BackSide, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, vertexShader: "varying vec3 n;void main(){n=normalize(normalMatrix*normal);gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}", fragmentShader: "varying vec3 n;void main(){gl_FragColor=vec4(.3,.6,1.,1.)*pow(max(-n.z,0.)*1.9,3.5);}" })); halo.position.y = -6; s.add(halo);
  const sats = []; for (let i = 0; i < 4; i++) { const o = new THREE.Group(), pv = mat(0x1d4fd8, 0.25, { metalness: 0.4, map: tex(256, 128, (c) => { c.fillStyle = "#5f8cff"; c.fillRect(0, 0, 256, 128); c.strokeStyle = "#dfe9ff"; c.lineWidth = 5; for (let k = 0; k <= 8; k++) { c.beginPath(); c.moveTo(k * 32, 0); c.lineTo(k * 32, 128); c.stroke(); } for (let k = 0; k <= 4; k++) { c.beginPath(); c.moveTo(0, k * 32); c.lineTo(256, k * 32); c.stroke(); } }) }); o.add(rbox(0.5, 0.6, 0.5, 0.06, mat(0xffc94d, 0.3, { metalness: 0.5 })), rbox(1.3, 0.5, 0.04, 0.01, pv, 1.05, 0, 0), rbox(1.3, 0.5, 0.04, 0.01, pv, -1.05, 0, 0)); const dish = mesh(new THREE.SphereGeometry(0.28, 30, 16, 0, 7, 0, 1.1), mat(0xffffff, 0.4, { side: THREE.DoubleSide }), 0, -0.5, 0); o.add(dish); s.add(o); sats.push(o); }
  s.add(new THREE.HemisphereLight(0xbcd4ff, 0x3a5fb0, 1.4)); const l = new THREE.DirectionalLight(0xffffff, 3); l.position.set(-5, 7, 6); s.add(l);
  return { scene: s, sats, update(t) { u.t.value = t; sats.forEach((o, i) => { const a = -1.1 + i * 0.73; o.position.set(a * 1.0 + 0.1 * Math.sin(t + i), 2.0 + (i % 2) * 0.95 + (i === 1 || i === 2 ? 0.5 : 0), 1.2 - (i % 2) * 0.8); o.rotation.set(0.35, 0.5 + t * 0.2 + i, 0.25 - a * 0.5); o.scale.setScalar(0.42); }); } };
}

function bench() {
  const s = new THREE.Scene(); s.background = new THREE.Color(0x2a3550); s.add(new THREE.HemisphereLight(0xdfe9ff, 0xb07a45, 1.1)); sun(s, [-5, 8, 5], 3.4, 8, 0xffe6bf, [0, 0, 0]); s.environmentIntensity = 0.5;
  const f = mesh(new THREE.PlaneGeometry(16, 10), mat(0xffffff, 0.55, { map: woodTex([30, 55, 50], "#3a1d08", [1.6, 1]) })); f.rotation.x = -Math.PI / 2; s.add(f);
  const bp = mesh(new THREE.PlaneGeometry(5.2, 3.6), mat(0xffffff, 0.9, { map: tex(1300, 900, (c) => { c.fillStyle = "#1c56b8"; c.fillRect(0, 0, 1300, 900); c.strokeStyle = "rgba(255,255,255,.18)"; c.lineWidth = 2; for (let i = 0; i < 1300; i += 50) { c.beginPath(); c.moveTo(i, 0); c.lineTo(i, 900); c.moveTo(0, i); c.lineTo(1300, i); c.stroke(); } c.strokeStyle = "#fff"; c.lineWidth = 6; c.strokeRect(24, 24, 1252, 852); c.strokeRect(90, 520, 360, 260); c.beginPath(); c.arc(270, 660, 80, 0, 7); c.stroke(); c.fillStyle = "#fff"; c.font = `900 70px ${FONT}`; c.fillText("ПОЯС ParkSense", 80, 130); c.font = "600 40px 'Segoe UI'"; c.fillText("собрать  □", 80, 200); c.fillText("проверить  □", 80, 255); c.fillText("ещё раз проверить  □", 80, 310); }) }), 0, 0.012, 0.3); bp.rotation.x = -Math.PI / 2; bp.rotation.z = 0.07; s.add(bp);
  const wall = mesh(new THREE.PlaneGeometry(22, 10), mat(0xffffff, 0.9, { map: tex(512, 512, (c) => { c.fillStyle = "#3d6f8e"; c.fillRect(0, 0, 512, 512); c.fillStyle = "#264a63"; for (let y = 32; y < 512; y += 64) for (let x = 32; x < 512; x += 64) { c.beginPath(); c.arc(x, y, 9, 0, 7); c.fill(); } }, [5, 2.3]) }), 0, 4, -4.2); s.add(wall);
  [[-2.6, 3, 0xe8374a], [-0.4, 3.4, 0xffb020], [2.2, 3, 0x22c55e]].forEach(([x, y, c], i) => { const q = new THREE.Group(); q.add(rbox(0.3, 1.1, 0.2, 0.12, mat(c, 0.5), 0, 0, 0), i === 1 ? mesh(new THREE.TorusGeometry(0.34, 0.11, 14, 40, 4.6), mat(0xcfd5df, 0.25, { metalness: 0.9 }), 0, 0.95, 0) : cyl(0.06, 0.06, 1.2, mat(0xcfd5df, 0.25, { metalness: 0.9 }), 0, 1, 0)); q.position.set(x, y, -4); s.add(q); });
  const belt = makeBelt(); belt.group.rotation.x = -Math.PI / 2; belt.group.position.set(0.3, 1.15, 0.4); s.add(belt.group);
  const iron = new THREE.Group(); iron.add(cyl(0.12, 0.16, 1.3, mat(0xffb020, 0.5), 0, 0.65, 0), cyl(0.06, 0.06, 0.5, mat(0xcfd5df, 0.2, { metalness: 0.9 }), 0, -0.2, 0), cyl(0.05, 0.005, 0.22, mat(0x8a8f9c, 0.3, { metalness: 0.9 }), 0, -0.55, 0)); iron.position.set(2.5, 0.75, 0.6); iron.rotation.z = -0.9; s.add(iron);
  [[0xef4444, 0], [0xffd23f, 1], [0x22c55e, 2], [0x15131a, 3]].forEach(([c, i]) => { const p = [0, 1, 2, 3, 4].map((k) => new THREE.Vector3(-3 + k * 0.5, 0.06 + 0.25 * Math.sin(k * 1.4 + i), -1.1 + i * 0.14 + 0.3 * Math.sin(k + i))); s.add(mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(p), 60, 0.035, 8), mat(c, 0.4))); });
  const r = rng(6); for (let i = 0; i < 9; i++) { const k = new THREE.Group(); k.add(cyl(0.07, 0.07, 0.04, mat(0xcfd5df, 0.25, { metalness: 0.9 }), 0, 0.14, 0, 6), cyl(0.03, 0.03, 0.24, mat(0xcfd5df, 0.3, { metalness: 0.9 }), 0, 0, 0)); k.rotation.set(1.5, 0, r() * 6); k.position.set(-2.2 + r() * 1.3, 0.06, 1.1 + r() * 1.2); s.add(k); }
  return { scene: s, belt };
}

/** Wall with a tear-off calendar. */
function calendar() {
  const s = new THREE.Scene(); s.add(new THREE.HemisphereLight(0xffffff, 0xffe0c0, 1.0)); sun(s, [-3, 5, 6], 2.0, 5); s.environmentIntensity = 0.4;
  s.add(mesh(new THREE.PlaneGeometry(14, 14), mat(0xffffff, 0.95, { map: wallTex("#2f9c95", "#4db3ab", [9, 9]) }), 0, 0, 0));
  const page = (d, n, col) => mesh(new THREE.PlaneGeometry(2, 2.3, 30, 30), mat(0xffffff, 0.8, { side: THREE.DoubleSide, map: tex(1000, 1150, (c) => { c.fillStyle = "#fffdf6"; c.fillRect(0, 0, 1000, 1150); c.fillStyle = col; c.fillRect(0, 0, 1000, 300); c.textAlign = "center"; c.fillStyle = "#fff"; c.font = `900 150px ${FONT}`; c.fillText(d, 500, 205, 920); c.fillStyle = "#15131a"; c.font = `900 640px ${FONT}`; c.fillText(n, 500, 920); }) }));
  const pages = [page("ПОНЕДЕЛЬНИК", "1", "#e8374a"), page("ВТОРНИК", "2", "#1f6feb"), page("СРЕДА", "3", "#8b5cf6")];
  pages.forEach((p, i) => { p.position.set(0, 0, 0.16 - i * 0.02); s.add(p); p.home = p.geometry.attributes.position.array.slice(); });
  s.add(rbox(2.15, 0.22, 0.26, 0.06, mat(0x23262e, 0.4), 0, 1.2, 0.14), rbox(2.1, 2.3, 0.08, 0.02, mat(0xd8d2c4), 0, -0.02, 0.06));
  return { scene: s, /** n pages are gone; a fraction means a page is being torn off */ tear(n) { pages.forEach((p, i) => { const u = Math.min(1, Math.max(0, n - i)), a = p.geometry.attributes.position, h = p.home; p.visible = u < 1; for (let k = 0; k < a.count; k++) { const y = (1.15 - h[k * 3 + 1]) / 2.3, b = Math.sin(Math.min(1, u * 1.6) * 1.5) * y * y; a.setXYZ(k, h[k * 3], h[k * 3 + 1] + b * 1.1, b * 1.5); } a.needsUpdate = true; p.geometry.computeVertexNormals(); p.position.y = 2.6 * u * u - 0.02; p.position.x = 2.4 * u * u; p.rotation.z = -0.9 * u * u; }); } };
}

const makers = { home, hall, flat, park, road, space, bench, calendar };
const cache = {};
export const getSet = (name) => (cache[name] ??= makers[name]());
