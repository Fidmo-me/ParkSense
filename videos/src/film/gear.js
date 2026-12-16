// AI-DRAFT: 3D props: the belt module, phone, car, furniture.
import * as THREE from "three";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import { clamp, lerp, out, ramp, rng } from "./util.js";

export const mat = (color, roughness = 0.7, extra = {}) => new THREE.MeshStandardMaterial({ color, roughness, ...extra });
export const mesh = (geo, m, x = 0, y = 0, z = 0) => {
  const o = new THREE.Mesh(geo, m);
  o.position.set(x, y, z);
  o.castShadow = o.receiveShadow = true;
  return o;
};
export const rbox = (w, h, d, r, m, x, y, z) => mesh(new RoundedBoxGeometry(w, h, d, 4, Math.min(r, w / 2.01, h / 2.01, d / 2.01)), m, x, y, z);
export const cyl = (r1, r2, h, m, x, y, z, n = 40) => mesh(new THREE.CylinderGeometry(r1, r2, h, n), m, x, y, z);
export function tex(w, h, paint, rep) {
  const c = new OffscreenCanvas(w, h);
  paint(c.getContext("2d"), w, h);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 16;
  if (rep) {
    t.wrapS = t.wrapT = THREE.RepeatWrapping;
    t.repeat.set(...rep);
  }
  return t;
}
export const sign = (w, h, paint, px = 400) => {
  const m = mesh(new THREE.PlaneGeometry(w, h), mat(0xffffff, 0.6, { map: tex(w * px, h * px, paint), transparent: true, alphaTest: 0.3, side: THREE.DoubleSide }));
  return m;
};
export const FONT = "'Segoe UI Black', 'Segoe UI', sans-serif";

/** Belt module, width 1.5 units, front towards +z. explode 0..1 takes it apart along z. */
export function makeBelt() {
  const g = new THREE.Group();
  const blue = mat(0x1f6feb, 0.35, { envMapIntensity: 1.2 }), dark = mat(0x1a2440, 0.6);
  const lid = new THREE.Group();
  lid.add(rbox(1.5, 1.14, 0.3, 0.13, blue, 0, 0, 0));
  const label = new THREE.Mesh(new THREE.PlaneGeometry(0.9, 0.16), new THREE.MeshStandardMaterial({
    transparent: true, roughness: 0.5,
    map: tex(900, 160, (c) => { c.fillStyle = "#fff"; c.font = `900 112px ${FONT}`; c.textAlign = "center"; c.fillText("ParkSense", 450, 118); }),
  }));
  label.position.set(-0.12, 0.43, 0.152);
  lid.add(label);
  for (let i = 0; i < 4; i++) for (let j = 0; j < 2; j++) lid.add(cyl(0.02, 0.02, 0.02, dark, -0.62 + j * 0.07, -0.1 - i * 0.07, 0.15, 12).rotateX(Math.PI / 2));
  const ledMat = new THREE.MeshStandardMaterial({ color: 0x3df08a, emissive: 0x3df08a, emissiveIntensity: 2 });
  const led = mesh(new THREE.SphereGeometry(0.05, 20, 14), ledMat, 0.58, 0.43, 0.15);
  led.castShadow = false;
  lid.add(led);
  const ring = mesh(new THREE.TorusGeometry(0.36, 0.045, 16, 60), mat(0x0f3f94, 0.4), 0, -0.1, 0.16);
  lid.add(ring);
  const button = new THREE.Group();
  button.add(cyl(0.33, 0.33, 0.16, mat(0xffffff, 0.35), 0, 0, 0, 60).rotateX(Math.PI / 2));
  const cap = new THREE.Mesh(new THREE.CircleGeometry(0.3, 50), new THREE.MeshStandardMaterial({
    roughness: 0.4,
    map: tex(512, 512, (c) => {
      c.fillStyle = "#fff"; c.fillRect(0, 0, 512, 512);
      c.strokeStyle = "#16a34a"; c.lineWidth = 62; c.lineCap = c.lineJoin = "round";
      c.beginPath(); c.moveTo(150, 265); c.lineTo(228, 345); c.lineTo(370, 178); c.stroke();
    }),
  }));
  cap.position.z = 0.083;
  button.add(cap);
  const gold = mat(0xe8b84a, 0.3, { metalness: 0.8 });
  const base = rbox(1.5, 1.14, 0.2, 0.09, dark);
  const battery = new THREE.Group();
  battery.add(rbox(0.62, 0.8, 0.12, 0.05, mat(0xc7ccd6, 0.3, { metalness: 0.5 })), rbox(0.63, 0.14, 0.125, 0.03, mat(0xffb020), 0, 0.3, 0));
  const pcb = new THREE.Group();
  pcb.add(rbox(1.3, 0.94, 0.04, 0.015, mat(0x0e7a4b, 0.5)));
  pcb.add(rbox(0.42, 0.55, 0.06, 0.02, mat(0xd5d9e0, 0.25, { metalness: 0.9 }), -0.38, 0.12, 0.05));
  pcb.add(rbox(0.46, 0.46, 0.06, 0.02, mat(0xd5d9e0, 0.25, { metalness: 0.9 }), 0.32, 0.18, 0.05));
  pcb.add(rbox(0.16, 0.16, 0.05, 0.01, mat(0x16161c, 0.3), 0.05, -0.26, 0.045));
  const r = rng(4);
  for (let i = 0; i < 26; i++) pcb.add(rbox(0.05, 0.028, 0.03, 0.005, i % 3 ? mat(0xb58a4c) : mat(0x22222a), -0.58 + r() * 1.16, -0.43 + r() * 0.16, 0.035));
  for (let i = 0; i < 12; i++) pcb.add(rbox(0.03, 0.07, 0.03, 0.005, gold, -0.6 + i * 0.055, 0.44, 0.02));
  const sim = new THREE.Group();
  const s = new THREE.Shape();
  s.moveTo(-0.2, -0.26); s.lineTo(0.2, -0.26); s.lineTo(0.2, 0.15); s.lineTo(0.09, 0.26); s.lineTo(-0.2, 0.26); s.closePath();
  sim.add(mesh(new THREE.ExtrudeGeometry(s, { depth: 0.03, bevelSize: 0.01, bevelThickness: 0.008, bevelSegments: 2 }), mat(0xff5a3c, 0.4)));
  sim.add(rbox(0.22, 0.22, 0.02, 0.03, gold, 0, -0.06, 0.045));
  for (const k of [-0.035, 0.035]) sim.add(rbox(0.22, 0.008, 0.024, 0.003, dark, 0, -0.06 + k, 0.046));
  g.add(base, battery, pcb, sim, lid, button);
  const parts = { base, battery, pcb, sim, lid, button, led };
  const api = {
    group: g, parts,
    led(hex, power = 2) { ledMat.color.set(hex); ledMat.emissive.set(hex); ledMat.emissiveIntensity = power; },
    pose({ explode = 0, press = 0 } = {}) {
      const e = explode;
      base.position.set(0, 0, 0.1 - 0.9 * e);
      battery.position.set(-0.3, 0, 0.16 - 0.45 * e);
      pcb.position.set(0, 0, 0.22 + 0.05 * e);
      sim.position.set(0.32, 0.18, 0.28 + 0.75 * e);
      sim.visible = battery.visible = pcb.visible = e > 0.01;
      lid.position.set(0, 1.6 * e, 0.35 + 1.1 * e);
      button.position.set(0, -0.1 + 1.6 * e, 0.54 + 1.9 * e - 0.075 * press);
    },
  };
  api.pose();
  return api;
}

/** Close-up of the waist: knitted cardigan, strap and the belt module. */
export function makeTorso(color = 0xf07b26) {
  const g = new THREE.Group();
  const knit = tex(256, 256, (c) => {
    c.fillStyle = "#888"; c.fillRect(0, 0, 256, 256);
    c.lineWidth = 9; c.lineCap = "round";
    for (let y = -32; y < 288; y += 32) for (let x = 0; x < 256; x += 32) {
      c.strokeStyle = "#eee"; c.beginPath(); c.moveTo(x + 4, y); c.lineTo(x + 16, y + 22); c.lineTo(x + 28, y); c.stroke();
    }
  }, [26, 18]);
  knit.colorSpace = THREE.NoColorSpace;
  const body = mesh(new THREE.CapsuleGeometry(1.75, 5.4, 12, 80), mat(color, 0.95, { bumpMap: knit, bumpScale: 6 }), 0, 1.5, 0);
  const strapTex = tex(512, 64, (c) => {
    c.fillStyle = "#2c2938"; c.fillRect(0, 0, 512, 64);
    c.strokeStyle = "#514c66"; c.setLineDash([10, 7]); c.lineWidth = 3;
    for (const y of [8, 56]) { c.beginPath(); c.moveTo(0, y); c.lineTo(512, y); c.stroke(); }
  }, [5, 1]);
  const strap = mesh(new THREE.CylinderGeometry(1.83, 1.83, 0.74, 90, 1, true), mat(0xffffff, 0.85, { map: strapTex }), 0, 0, 0);
  g.add(body, strap);
  const ink = mat(0x15131a, 0.6), seam = mesh(new THREE.CylinderGeometry(0.035, 0.035, 4.6, 10), mat(0x7a3208), 0.42, 2.7, 1.7);
  g.add(seam);
  for (const q of [-1, 1]) {
    g.add(mesh(new THREE.CapsuleGeometry(0.24, 3, 8, 24), ink, q * 0.75, -4.2, 0));
    const arm = new THREE.CatmullRomCurve3([new THREE.Vector3(q * 1.55, 4.2, 0.2), new THREE.Vector3(q * 2.5, 2.6, 0.3), new THREE.Vector3(q * 2.35, 0.6, 0.5)]);
    g.add(mesh(new THREE.TubeGeometry(arm, 40, 0.21, 16), ink), mesh(new THREE.SphereGeometry(0.34, 24, 18), ink, q * 2.35, 0.5, 0.5));
  }
  for (const y of [1.15, 2.1, 3.05]) g.add(cyl(0.15, 0.15, 0.09, mat(0xfff3d6, 0.4), 0.72, y, 1.63).rotateX(Math.PI / 2));
  const belt = makeBelt();
  belt.group.position.set(0, 0, 1.72);
  g.add(belt.group);
  g.belt = belt;
  return g;
}

// ---------- phone ----------
const W = 640, H = 1320;
const rr = (c, x, y, w, h, r, f) => { c.beginPath(); c.roundRect(x, y, w, h, r); c.fillStyle = f; c.fill(); };
const txt = (c, s, x, y, size, col = "#12203a", weight = 700, align = "left") => {
  c.fillStyle = col; c.textAlign = align; c.font = `${weight} ${size}px 'Segoe UI', sans-serif`; c.fillText(s, x, y);
};
function status(c, dark) {
  txt(c, "11:42", 50, 62, 30, dark ? "#fff" : "#12203a", 700);
  rr(c, 535, 38, 56, 27, 8, dark ? "#fff" : "#12203a");
  rr(c, 250, 22, 140, 40, 20, "#000");
}
function appHead(c, title) {
  rr(c, 0, 0, W, 190, 0, "#1f6feb");
  status(c, true);
  txt(c, title, 44, 150, 50, "#fff", 800);
}
export const SCREENS = {
  sms(c, s) {
    c.fillStyle = "#eef3fb"; c.fillRect(0, 0, W, H);
    rr(c, 0, 0, W, 210, 0, "#ffffff"); status(c, false);
    rr(c, 40, 100, 84, 84, 42, "#1f6feb"); txt(c, "П", 82, 158, 46, "#fff", 800, "center");
    txt(c, "Папин пояс", 148, 156, 42, "#12203a", 800);
    const say = (y, lines, u) => {
      if (u <= 0) return;
      c.save(); c.translate(40, y); c.scale(lerp(0.6, 1, out(u)), lerp(0.6, 1, out(u))); c.globalAlpha = clamp(u * 2);
      rr(c, 0, 0, 520, 50 + lines.length * 56, 34, "#ffffff"); rr(c, 0, 0, 16, 50 + lines.length * 56, 8, "#ef4444");
      lines.forEach((l, i) => txt(c, l, 44, 66 + i * 56, 42, "#12203a", 700));
      c.restore();
    };
    say(260, ["Fall detected.", "Position unknown"], s.first);
    say(460, ["Fall detected.", "Position:", "51.1283,71.4305"], s.second ?? 0);
    rr(c, 40, 1200, 560, 76, 38, "#ffffff"); txt(c, "Сообщение", 76, 1250, 32, "#8a97ad", 500);
  },
  call(c, s) {
    const g = c.createLinearGradient(0, 0, 0, H); g.addColorStop(0, "#17305f"); g.addColorStop(1, "#0a1428"); c.fillStyle = g; c.fillRect(0, 0, W, H); status(c, true);
    for (let i = 0; i < 3; i++) { const u = (s.t * 0.9 + i / 3) % 1; c.globalAlpha = 1 - u; c.beginPath(); c.arc(320, 480, 120 + 150 * u, 0, 7); c.lineWidth = 10; c.strokeStyle = "#5fa0ff"; c.stroke(); }
    c.globalAlpha = 1;
    c.beginPath(); c.arc(320, 480, 125, 0, 7); c.fillStyle = "#1f6feb"; c.fill(); txt(c, (s.name ?? "П")[0], 320, 535, 150, "#fff", 800, "center");
    txt(c, s.name ?? "Папин пояс", 320, 230, 68, "#fff", 800, "center"); txt(c, "входящий звонок", 320, 290, 36, "#a9c4f5", 500, "center");
    const k = 8 * Math.sin(s.t * 40);
    for (const [x, col, r] of [[170, "#ef4444", 2.36], [470, "#22c55e", 0]]) {
      c.beginPath(); c.arc(x, 1090 + (r ? 0 : k), 78, 0, 7); c.fillStyle = col; c.fill();
      c.save(); c.translate(x, 1090 + (r ? 0 : k)); c.rotate(r - 0.6); c.strokeStyle = "#fff"; c.lineWidth = 22; c.lineCap = "round"; c.beginPath(); c.arc(0, -18, 40, 0.5, 2.64); c.stroke(); c.restore();
    }
  },
  map(c, s) {
    c.fillStyle = "#e9f1e4"; c.fillRect(0, 0, W, H);
    c.save(); c.translate(320, 720); const z = lerp(0.75, 1.15, out(s.u)); c.scale(z, z); c.rotate(-0.25);
    const r = rng(9);
    for (let i = -8; i < 9; i++) for (let j = -9; j < 10; j++) if (r() > 0.25) rr(c, i * 150 + 16, j * 130 + 14, 118, 100, 10, r() > 0.75 ? "#bfe3ae" : "#d6dcea");
    c.strokeStyle = "#fff"; c.lineWidth = 34; for (const y of [-260, 130, 390]) { c.beginPath(); c.moveTo(-1400, y); c.lineTo(1400, y); c.stroke(); }
    c.strokeStyle = "#ffd76b"; c.lineWidth = 44; c.beginPath(); c.moveTo(-300, -1500); c.lineTo(-300, 1500); c.stroke();
    c.strokeStyle = "#8fc7ff"; c.lineWidth = 70; c.beginPath(); c.moveTo(-1200, 760); c.quadraticCurveTo(100, 420, 1200, 620); c.stroke();
    rr(c, -110, -120, 260, 240, 30, "#9bd884"); c.restore();
    const d = 1 - out(ramp(s.u, 0.25, 0.5)), p = ramp(s.u, 0.5, 1);
    c.globalAlpha = 1 - p; c.beginPath(); c.arc(320, 720, 40 + 170 * p, 0, 7); c.fillStyle = "#ef4444"; if (p > 0) c.fill(); c.globalAlpha = 1;
    if (s.u > 0.2) {
      c.save(); c.translate(320, 720 - 700 * d); c.scale(1.5, 1.5); c.beginPath(); c.moveTo(0, 0); c.bezierCurveTo(-20, -50, -66, -80, -66, -132); c.arc(0, -132, 66, Math.PI, 0); c.bezierCurveTo(66, -80, 20, -50, 0, 0);
      c.fillStyle = "#ef4444"; c.fill(); c.lineWidth = 9; c.strokeStyle = "#15131a"; c.stroke(); c.beginPath(); c.arc(0, -132, 26, 0, 7); c.fillStyle = "#fff"; c.fill(); c.restore();
    }
    rr(c, 0, 0, W, 190, 0, "#ffffff"); status(c, false); txt(c, "Папа здесь", 320, 152, 54, "#12203a", 800, "center");
    rr(c, 60, 1160, 520, 100, 50, "#1f6feb"); txt(c, "Поехали", 320, 1226, 46, "#fff", 800, "center");
  },
  log(c, s) {
    c.fillStyle = "#f3f6fc"; c.fillRect(0, 0, W, H); appHead(c, "Журнал");
    const row = (y, col, a, b, b2, u) => {
      if (u <= 0) return;
      c.save(); c.globalAlpha = clamp(u * 2); c.translate(lerp(120, 0, out(u)), 0);
      rr(c, 32, y, 576, b2 ? 226 : 180, 28, "#fff"); rr(c, 32, y, 16, b2 ? 226 : 180, 8, col);
      txt(c, a, 78, y + 68, 40, "#12203a", 800); txt(c, b, 78, y + 122, 31, "#4a5a78", 600); if (b2) txt(c, b2, 78, y + 168, 31, "#4a5a78", 600);
      c.restore();
    };
    row(240, "#22c55e", "Отменено вовремя", "Понедельник, 11:42", "никому не отправлено", s.u);
  },
  app(c, s) {
    c.fillStyle = "#f3f6fc"; c.fillRect(0, 0, W, H); appHead(c, "ParkSense");
    rr(c, 32, 225, 576, 450, 28, "#fff"); txt(c, "События по дням", 70, 290, 38, "#12203a", 800);
    const v = [0, 1, 1, 0, 2, 1, 1], d = ["чт", "пт", "сб", "вс", "пн", "вт", "ср"];
    for (const k of [0, 1, 2]) { c.fillStyle = "#e3e9f4"; c.fillRect(110, 590 - k * 110, 460, 3); txt(c, String(k), 78, 602 - k * 110, 28, "#7b8aa6", 600); }
    v.forEach((n, i) => { const h = n * 110 * out(ramp(s.u, 0.05 + i * 0.04, 0.3 + i * 0.04)); if (n) rr(c, 122 + i * 64, 590 - h, 42, h, 8, i === 6 ? "#8b5cf6" : "#1f6feb"); txt(c, d[i], 143 + i * 64, 636, 28, "#4a5a78", 600, "center"); });
    const u = ramp(s.u, 0.2, 0.4);
    if (u > 0) { c.save(); c.globalAlpha = u; c.translate(0, 60 * (1 - out(u))); rr(c, 32, 710, 576, 232, 28, "#fff"); rr(c, 32, 710, 16, 232, 8, "#8b5cf6"); txt(c, "Событие: застывание", 78, 782, 42, "#12203a", 800); txt(c, "Длительность 6.4 с,", 78, 842, 34, "#4a5a78", 600); txt(c, "координаты неизвестны", 78, 888, 34, "#4a5a78", 600); c.restore(); }
    rr(c, 32, 980, 576, 110, 28, "#e6effe"); txt(c, "Экспорт CSV", 320, 1048, 38, "#1f6feb", 800, "center");
    txt(c, "Только данные. Не диагноз.", 320, 1170, 32, "#7b8aa6", 600, "center");
  },
};
export function makePhone() {
  const g = new THREE.Group();
  g.add(rbox(0.74, 1.46, 0.08, 0.04, mat(0x1c1b24, 0.3, { metalness: 0.4 })));
  const c = new OffscreenCanvas(W, H), x = c.getContext("2d"), t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 16;
  const scr = new THREE.Mesh(new THREE.PlaneGeometry(0.68, 1.4), new THREE.MeshBasicMaterial({ map: t, transparent: true }));
  scr.position.z = 0.0415;
  g.add(scr);
  g.show = (kind, s) => {
    x.setTransform(1, 0, 0, 1, 0, 0);
    x.clearRect(0, 0, W, H);
    x.save(); x.beginPath(); x.roundRect(0, 0, W, H, 60); x.clip();
    SCREENS[kind](x, s);
    x.restore();
    t.needsUpdate = true;
  };
  return g;
}

// ---------- car ----------
export function makeCar(color = 0xe8374a) {
  const g = new THREE.Group(), paint = mat(color, 0.25, { envMapIntensity: 1.4 }), dark = mat(0x1b1b22, 0.6), glass = mat(0x9fd2ef, 0.1, { transparent: true, opacity: 0.35 });
  const ex = (pts, w, m, holes = []) => {
    const s = new THREE.Shape(pts.map((p) => new THREE.Vector2(...p)));
    for (const h of holes) s.holes.push(new THREE.Path(h.map((p) => new THREE.Vector2(...p))));
    const geo = new THREE.ExtrudeGeometry(s, { depth: w, bevelSize: 0.06, bevelThickness: 0.06, bevelSegments: 4 });
    geo.translate(0, 0, -w / 2);
    return mesh(geo, m);
  };
  g.add(ex([[-2, 0.45], [2.05, 0.45], [2.1, 0.8], [1.9, 1.0], [1.05, 1.12], [-1.95, 1.12], [-2.05, 0.8]], 1.6, paint));
  const cab = [[-1.75, 1.12], [-1.45, 1.86], [0.35, 1.86], [1.1, 1.12]];
  for (const z of [-0.77, 0.77]) { const side = ex(cab, 0.03, paint, [[[-1.5, 1.2], [-1.33, 1.74], [-0.55, 1.74], [-0.55, 1.2]], [[-0.42, 1.2], [-0.42, 1.74], [0.3, 1.74], [0.86, 1.2]]]); side.position.z = z; g.add(side); }
  g.add(rbox(1.85, 0.1, 1.5, 0.05, paint, -0.55, 1.88, 0));
  const ws = mesh(new THREE.PlaneGeometry(1.4, 1.02), glass, 0.74, 1.49, 0); ws.rotation.set(0, Math.PI / 2, 0); ws.rotateX(-0.78); g.add(ws);
  for (const z of [-1, 1]) {
    for (const x of [-1.25, 1.3]) {
      const w = new THREE.Group();
      w.add(cyl(0.4, 0.4, 0.26, dark).rotateX(Math.PI / 2), cyl(0.24, 0.24, 0.28, mat(0xd8dde6, 0.3, { metalness: 0.6 }), 0, 0, 0, 6).rotateX(Math.PI / 2));
      w.position.set(x, 0.4, z * 0.8); w.name = "wheel"; g.add(w);
    }
    g.add(rbox(0.12, 0.2, 0.36, 0.05, new THREE.MeshStandardMaterial({ color: 0xfff6d0, emissive: 0xfff0b0, emissiveIntensity: 1.5 }), 2.1, 0.83, z * 0.58));
    g.add(rbox(0.1, 0.18, 0.3, 0.04, mat(0xb01020, 0.3), -2.08, 0.9, z * 0.6));
    g.add(rbox(0.18, 0.14, 0.12, 0.05, paint, 0.85, 1.25, z * 0.98));
  }
  g.add(rbox(0.1, 0.14, 1.7, 0.04, dark, 2.12, 0.55, 0), rbox(1.6, 0.05, 0.05, 0.02, dark, -0.5, 1.98, 0.5), rbox(1.6, 0.05, 0.05, 0.02, dark, -0.5, 1.98, -0.5));
  g.spin = (a) => g.traverse((o) => { if (o.name === "wheel") o.rotation.z = -a; });
  return g;
}
