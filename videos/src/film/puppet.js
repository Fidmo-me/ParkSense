// AI-DRAFT: flat cut-out characters drawn on a canvas and stood up in the 3D world.
// Units are metres, y is up in poses; the canvas itself is y-down, hence the minus signs.
import * as THREE from "three";
import { clamp, lerp } from "./util.js";

const INK = "#15131a";
const HAIR = "#6b3a1f";
const LINE = 0.024;
const HEAD = 0.3;
const BODY = 0.6;

// ---------- poses ----------
export const base = {
  hip: [0, 0.62], tilt: 0, neck: 0, hand0: [-0.34, 0.6], hand1: [0.34, 0.6], foot0: [-0.11, 0], foot1: [0.11, 0],
  fa0: 0, fa1: 0, dir: 1, bend: 1, elbow: 1,
  eye: 1, browA: 0, browY: 0, red: 0, sweat: 0, lookX: 0.3, lookY: 0, mouth: "flat", led: "#3df08a",
};
export const pose = (over) => ({ ...base, ...over });
export function mix(a, b, u) {
  const r = { ...(u < 0.5 ? a : b) };
  for (const k in a) {
    if (typeof a[k] === "number" && typeof b[k] === "number") r[k] = lerp(a[k], b[k], u);
    else if (Array.isArray(a[k])) r[k] = a[k].map((v, i) => lerp(v, b[k][i], u));
  }
  return r;
}
/** Walk cycle: ph is the phase in radians, step is half a stride in metres. */
export function walk(ph, step = 0.2, over = {}) {
  const f = (p) => [step * Math.cos(p), Math.max(0, 0.11 * Math.sin(p))];
  return pose({
    hip: [0, 0.61 + 0.022 * Math.abs(Math.sin(ph))], tilt: 0.1, neck: 0.03 * Math.sin(2 * ph),
    foot0: f(-ph), foot1: f(-ph + Math.PI),
    fa0: -0.35 * Math.max(0, Math.sin(-ph)), fa1: -0.35 * Math.max(0, Math.sin(-ph + Math.PI)),
    hand0: [-0.1 - 0.24 * Math.cos(-ph), 0.62], hand1: [0.12 + 0.24 * Math.cos(-ph), 0.62], ...over,
  });
}
export const onBack = (over) => pose({
  hip: [0, 0.2], tilt: -Math.PI / 2, neck: 0.5, hand0: [-0.3, 0.06], hand1: [-0.2, 0.07], foot0: [0.6, 0.06], foot1: [0.64, 0.1],
  fa0: -1.2, fa1: -1.3, bend: -1, ...over,
});
export const prone = (over) => pose({
  hip: [0, 0.22], tilt: 1.5, neck: -1.15, hand0: [0.95, 0.06], hand1: [0.75, 0.04], foot0: [-0.6, 0.05], foot1: [-0.55, 0.05],
  fa0: 1.1, fa1: 1.2, ...over,
});
export const sitting = (over) => pose({
  hip: [0, 0.2], tilt: -0.12, neck: 0.05, hand0: [-0.4, 0.06], hand1: [0.36, 0.45], foot0: [0.55, 0.05], foot1: [0.6, 0.05],
  fa0: -0.9, fa1: -0.9, ...over,
});

// ---------- drawing ----------
const rot = ([x, y], a) => [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a)];
function ik(a, b, l, side) {
  const dx = b[0] - a[0], dy = b[1] - a[1], d = Math.hypot(dx, dy) || 1e-3;
  const h = Math.sqrt(Math.max(0, l * l - (d * d) / 4));
  return [(a[0] + b[0]) / 2 + (-dy / d) * h * side, (a[1] + b[1]) / 2 + (dx / d) * h * side];
}
function limb(g, a, b, l, side, w = 0.05) {
  const m = ik(a, b, l, side);
  g.strokeStyle = INK;
  g.lineWidth = w;
  g.beginPath();
  g.moveTo(...a);
  g.quadraticCurveTo(m[0] * 1.35 - (a[0] + b[0]) * 0.175, m[1] * 1.35 - (a[1] + b[1]) * 0.175, ...b);
  g.stroke();
}
export function shape(g, fill, path, w = LINE) {
  g.beginPath();
  path(g);
  if (fill) {
    g.fillStyle = fill;
    g.fill();
  }
  if (w) {
    g.strokeStyle = INK;
    g.lineWidth = w;
    g.stroke();
  }
}
const blob = (x, y, rx, ry = rx, a = 0) => (g) => g.ellipse(x, y, rx, ry, a, 0, 7);
const pill = (x, y, w, h, r) => (g) => g.roundRect(x - w / 2, y, w, h, r);
const seg = (g, pts, w, col = INK) => {
  g.strokeStyle = col;
  g.lineWidth = w;
  g.beginPath();
  g.moveTo(...pts[0]);
  if (pts.length === 3) g.quadraticCurveTo(...pts[1], ...pts[2]);
  else g.lineTo(...pts[1]);
  g.stroke();
};

function shoe(g, c, [x, y], a, dir) {
  g.save();
  g.translate(x, y);
  g.rotate(a);
  g.scale(dir, 1);
  if (c.boots) {
    shape(g, c.shoe, (q) => {
      q.moveTo(-0.055, -0.14); q.lineTo(0.05, -0.14); q.lineTo(0.055, -0.065);
      q.quadraticCurveTo(0.16, -0.06, 0.16, 0); q.lineTo(-0.065, 0); q.closePath();
    });
    shape(g, "#f4efe6", pill(0, -0.16, 0.135, 0.045, 0.02));
    shape(g, "#2b2733", pill(0.047, -0.018, 0.235, 0.028, 0.01), 0);
  } else {
    shape(g, c.shoe, (q) => {
      q.moveTo(-0.07, 0); q.lineTo(-0.06, -0.05); q.quadraticCurveTo(0.03, -0.12, 0.11, -0.085);
      q.quadraticCurveTo(0.17, -0.05, 0.165, 0); q.closePath();
    });
    shape(g, c.shoe2, blob(0.09, -0.05, 0.032), 0.012);
  }
  g.restore();
}

function face(g, c, p, t) {
  const ox = 0.075 * p.dir, R = HEAD;
  const eyeX = [-0.1 + ox, 0.1 + ox], ey = -0.03;
  for (const i of [0, 1]) {
    const x = eyeX[i];
    if (c.glasses) shape(g, "rgba(190,232,255,0.55)", blob(x, ey, 0.085), 0.02);
    if (p.eye < 0.15) seg(g, [[x - 0.045, ey], [x, ey + 0.045], [x + 0.045, ey]], 0.024);
    else {
      const r = p.eye > 1.2 ? 0.026 : 0.034, e = Math.min(1, p.eye);
      const px = x + p.lookX * 0.032 * (p.dir || 1), py = ey + p.lookY * 0.032;
      if (!c.glasses) shape(g, "#fff", blob(x, ey, 0.062, 0.072 * e), 0.016);
      shape(g, INK, blob(px, py, r, r * 1.15 * e), 0);
      shape(g, "#fff", blob(px + 0.011, py - 0.013, 0.009), 0);
      if (c.lashes) seg(g, [[x + (i ? 0.05 : -0.05), ey - 0.05 * e], [x + (i ? 0.085 : -0.085), ey - 0.085 * e]], 0.016);
    }
    const s = i ? 1 : -1, by = ey - 0.125 - 0.05 * p.browY, dy = 0.05 * p.browA;
    seg(g, [[x - 0.062, by + (i ? dy : -dy)], [x, by - 0.018 + s * 0], [x + 0.062, by + (i ? -dy : dy)]], c.browW, c.brow);
  }
  if (c.glasses) seg(g, [[eyeX[0] + 0.085, ey - 0.01], [eyeX[1] - 0.085, ey - 0.01]], 0.018);
  for (const x of [-0.17, 0.17]) shape(g, "rgba(255,120,110,0.35)", blob(x + ox, 0.07, 0.045, 0.03), 0);
  const my = c.moustache ? 0.185 : 0.135, mx = ox * 1.15;
  if (p.mouth === "smile") seg(g, [[mx - 0.07, my - 0.01], [mx, my + 0.055], [mx + 0.07, my - 0.01]], 0.02);
  if (p.mouth === "flat") seg(g, [[mx - 0.045, my], [mx + 0.045, my]], 0.02);
  if (p.mouth === "sad") seg(g, [[mx - 0.06, my + 0.03], [mx, my - 0.025], [mx + 0.06, my + 0.03]], 0.02);
  if (p.mouth === "o") {
    shape(g, "#7a1f2b", blob(mx, my + 0.015, 0.045, 0.06), 0.018);
    shape(g, "#f2707a", blob(mx, my + 0.045, 0.026, 0.02), 0);
  }
  if (p.mouth === "talk") shape(g, "#7a1f2b", blob(mx, my + 0.005, 0.05, 0.012 + 0.035 * Math.abs(Math.sin(t * 13))), 0.018);
  if (p.mouth === "grit") {
    shape(g, "#fff", pill(mx, my - 0.028, 0.15, 0.056, 0.02), 0.018);
    for (const k of [-0.04, 0, 0.04]) seg(g, [[mx + k, my - 0.026], [mx + k, my + 0.026]], 0.01);
  }
  if (c.moustache) {
    shape(g, c.moustache, (q) => {
      const y = 0.09;
      q.moveTo(mx, y - 0.022); q.quadraticCurveTo(mx + 0.08, y - 0.06, mx + 0.165, y + 0.05);
      q.quadraticCurveTo(mx + 0.08, y + 0.075, mx, y + 0.035); q.quadraticCurveTo(mx - 0.08, y + 0.075, mx - 0.165, y + 0.05);
      q.quadraticCurveTo(mx - 0.08, y - 0.06, mx, y - 0.022);
    }, 0.018);
  }
  if (p.sweat > 0) for (let i = 0; i < 3; i++) {
    const u = (t * 0.9 + i * 0.37) % 1, side = i % 2 ? 1 : -1;
    g.globalAlpha = p.sweat * clamp(3 - 3 * u);
    const sx = side * (R * 0.9 + 0.05 * u), sy = -0.16 + 0.3 * u + i * 0.02;
    shape(g, "#7fd0ff", (q) => {
      q.moveTo(sx, sy - 0.06); q.quadraticCurveTo(sx + 0.05, sy + 0.03, sx, sy + 0.035); q.quadraticCurveTo(sx - 0.05, sy + 0.03, sx, sy - 0.06);
    }, 0.014);
    g.globalAlpha = 1;
  }
}

function ornament(g, x, y, s, col) {
  g.strokeStyle = col;
  g.lineWidth = s * 0.22;
  for (const k of [-1, 1]) {
    g.beginPath();
    g.moveTo(x, y + s * 0.5);
    g.quadraticCurveTo(x + k * 0.1 * s, y - 0.5 * s, x + k * 0.5 * s, y - 0.4 * s);
    g.quadraticCurveTo(x + k * 0.85 * s, y - 0.2 * s, x + k * 0.5 * s, y + 0.02 * s);
    g.stroke();
  }
}

function hat(g, c, t) {
  const R = HEAD;
  if (c.hat === "takiya") {
    shape(g, "#1c7f6a", (q) => {
      q.moveTo(-0.255, -0.17); q.lineTo(-0.2, -0.36); q.quadraticCurveTo(0, -0.43, 0.2, -0.36); q.lineTo(0.255, -0.17);
      q.quadraticCurveTo(0, -0.245, -0.255, -0.17);
    });
    for (const x of [-0.14, 0, 0.14]) ornament(g, x, -0.285 + x * x * 1.2, 0.085, "#ffd56b");
  }
  if (c.hat === "ushanka") {
    for (const k of [-1, 1]) shape(g, "#6b4a35", pill(k * 0.285, -0.16, 0.13, 0.34, 0.06));
    shape(g, "#3d5a3d", (q) => {
      q.moveTo(-0.26, -0.18); q.quadraticCurveTo(-0.25, -0.46, 0, -0.46); q.quadraticCurveTo(0.25, -0.46, 0.26, -0.18); q.closePath();
    });
    shape(g, "#7d583f", pill(0, -0.31, 0.6, 0.17, 0.08));
    g.strokeStyle = "rgba(255,225,190,0.35)";
    g.lineWidth = 0.012;
    for (let i = -6; i < 7; i++) { g.beginPath(); g.moveTo(i * 0.043, -0.28); g.lineTo(i * 0.043 + 0.018, -0.19); g.stroke(); }
  }
  if (c.hat === "beanie") {
    shape(g, "#ffffff", blob(0.02 * Math.sin(t * 6), -0.47, 0.075));
    shape(g, "#e8374a", (q) => { q.moveTo(-R, -0.14); q.quadraticCurveTo(-0.29, -0.45, 0, -0.45); q.quadraticCurveTo(0.29, -0.45, R, -0.14); q.closePath(); });
    shape(g, "#ff6f7d", pill(0, -0.23, 0.64, 0.11, 0.05));
  }
}

/** The small blue belt box as it looks on a character. */
function beltOn(g, p) {
  shape(g, "#2a2733", pill(0, -0.145, 0.46, 0.085, 0.02));
  shape(g, "#1f6feb", pill(0.045 * p.dir, -0.195, 0.2, 0.175, 0.035));
  shape(g, "#ffffff", blob(0.045 * p.dir, -0.108, 0.055), 0.014);
  shape(g, p.led, blob(0.045 * p.dir + 0.073, -0.17, 0.014), 0.006);
}

export const SERIK = {
  color: ["#ff9a3c", "#e8641b"], skin: [253, 250, 242], hat: "takiya", glasses: true, moustache: "#b9bcc6", brow: "#9a9da8", browW: 0.04,
  shoe: "#7c3f8c", shoe2: "#ffd56b", belt: true, hair: "#b9bcc6",
};
export const SERIK_OUT = { ...SERIK, color: ["#ff9a3c", "#e8641b"], hat: "ushanka", boots: true, shoe: "#5a3a2a", scarf: "#e8374a" };
export const DAUGHTER = {
  color: ["#9b6bff", "#6a3fd0"], skin: [253, 250, 242], lashes: true, brow: INK, browW: 0.03, shoe: "#ffffff", shoe2: "#e8374a", bob: true,
};
export const DAUGHTER_OUT = { ...DAUGHTER, hat: "beanie", boots: true, shoe: "#e8374a", scarf: "#ffd23f" };

function draw(g, c, p, t) {
  const hip = [p.hip[0], -p.hip[1]];
  const at = (x, y) => { const r = rot([x, y], p.tilt); return [hip[0] + r[0], hip[1] + r[1]]; };
  const fl = ([x, y]) => [x, -y];
  g.lineCap = g.lineJoin = "round";
  const d = p.dir < 0 ? -1 : 1;
  limb(g, at(-0.16, -0.46), fl(p.hand0), 0.27, -p.elbow * d);
  shape(g, INK, blob(...fl(p.hand0), 0.042), 0);
  for (const [f, a, jx] of [[p.foot0, p.fa0, -0.09], [p.foot1, p.fa1, 0.09]]) {
    const e = rot([0, -0.09], a);
    limb(g, at(jx, -0.02), [f[0] + e[0], -f[1] + e[1]], 0.3, -p.bend * d, 0.055);
    shoe(g, c, fl(f), a, d);
  }
  g.save();
  g.translate(...hip);
  g.rotate(p.tilt);
  const gr = g.createLinearGradient(-0.22, 0, 0.22, 0);
  gr.addColorStop(0, c.color[0]);
  gr.addColorStop(1, c.color[1]);
  shape(g, gr, (q) => { q.moveTo(-0.215, -0.04); q.lineTo(-0.2, -0.42); q.quadraticCurveTo(-0.18, -BODY, 0, -BODY); q.quadraticCurveTo(0.18, -BODY, 0.2, -0.42); q.lineTo(0.215, -0.04); q.quadraticCurveTo(0.2, 0.07, 0, 0.07); q.quadraticCurveTo(-0.2, 0.07, -0.215, -0.04); });
  if (c.moustache) {
    seg(g, [[0.05 * p.dir, -0.55], [0.05 * p.dir, 0.05]], 0.013);
    for (const y of [-0.42, -0.31, -0.03]) shape(g, "#fff3d6", blob(0.095 * p.dir, y, 0.02), 0.01);
  } else for (const y of [-0.4, -0.3]) shape(g, "#ffd23f", blob(0.05 * p.dir, y, 0.028), 0.012);
  if (c.belt) beltOn(g, p);
  g.translate(0, -BODY - HEAD * 0.82);
  g.rotate(p.neck);
  if (c.bob) {
    const sw = 0.03 * Math.sin(t * 5);
    const tail = -0.33 * (p.dir < 0 ? -1 : 1);
    shape(g, HAIR, (q) => { q.moveTo(tail * 0.8, -0.16); q.bezierCurveTo(tail * 1.9, -0.3 + sw, tail * 2.1, 0.1 + sw, tail * 1.5, 0.3 + sw * 2); q.bezierCurveTo(tail * 1.55, 0.1, tail * 1.3, 0, tail * 0.8, 0.02); });
    shape(g, "#e8374a", blob(tail * 0.98, -0.1, 0.045, 0.06), 0.016);
    shape(g, HAIR, blob(0, -0.03, 0.335, 0.335));
  }
  const k = p.red, s = c.skin;
  shape(g, `rgb(${lerp(s[0], 240, k)},${lerp(s[1], 70, k)},${lerp(s[2], 60, k)})`, blob(0, 0, HEAD));
  if (c.bob) shape(g, HAIR, (q) => { q.moveTo(-0.3, -0.03); q.quadraticCurveTo(-0.29, -0.3, 0, -0.315); q.quadraticCurveTo(0.29, -0.3, 0.3, -0.03); q.quadraticCurveTo(0.21, -0.2, 0.05, -0.215); q.quadraticCurveTo(-0.17, -0.2, -0.3, -0.03); });
  if (c.hair && c.hat !== "ushanka") for (const q of [-1, 1]) for (const i of [0, 1, 2]) shape(g, c.hair, blob(q * (0.285 + 0.006 * i), -0.11 + i * 0.07, 0.045), 0.014);
  face(g, c, p, t);
  hat(g, c, t);
  if (p.steam > 0) for (const q of [-1, 1]) for (let i = 0; i < 3; i++) {
    const u = (t * 1.6 + i / 3) % 1;
    g.globalAlpha = p.steam * (1 - u);
    shape(g, "#fff", blob(q * (0.34 + 0.3 * u), -0.05 - 0.16 * u, 0.04 + 0.07 * u), 0.014);
    g.globalAlpha = 1;
  }
  g.restore();
  if (c.scarf) {
    const n = at(0, -BODY + 0.05);
    g.save();
    g.translate(...n);
    g.rotate(p.tilt);
    shape(g, c.scarf, pill(0.1 * d - 0.2 * d, -0.01, 0.09, 0.25, 0.03));
    shape(g, c.scarf, pill(0, -0.05, 0.37, 0.1, 0.05));
    g.restore();
  }
  if (p.prop0) p.prop0(g, fl(p.hand0));
  limb(g, at(0.16, -0.46), fl(p.hand1), 0.27, -p.elbow * d);
  if (p.prop1) p.prop1(g, fl(p.hand1));
  shape(g, INK, blob(...fl(p.hand1), 0.042), 0);
  if (p.extra) p.extra(g);
}

// ---------- props drawn in a hand ----------
export const cup = (t, tip = 0) => (g, [x, y]) => {
  g.save();
  g.translate(x + 0.05, y - 0.03);
  g.rotate(tip);
  shape(g, "#ffffff", (q) => { q.moveTo(-0.085, -0.07); q.lineTo(0.085, -0.07); q.quadraticCurveTo(0.075, 0.05, 0.03, 0.055); q.lineTo(-0.03, 0.055); q.quadraticCurveTo(-0.075, 0.05, -0.085, -0.07); }, 0.018);
  seg(g, [[-0.07, -0.03], [0.07, -0.03]], 0.018, "#1f6feb");
  for (const k of [-0.03, 0.03]) seg(g, [[k, -0.1], [k + 0.04 * Math.sin(t * 5 + k * 40), -0.16], [k, -0.22]], 0.016, "rgba(255,255,255,0.9)");
  g.restore();
};
export const phoneProp = (label = "", col = "#3df08a", a = 0.15) => (g, [x, y]) => {
  g.save();
  g.translate(x, y - 0.06);
  g.rotate(a);
  shape(g, "#23212b", pill(0, -0.11, 0.15, 0.25, 0.025), 0.018);
  shape(g, col, pill(0, -0.085, 0.115, 0.19, 0.01), 0);
  g.fillStyle = "#15131a";
  g.font = "900 0.055px 'Segoe UI Black'";
  g.textAlign = "center";
  if (label) { g.scale(0.01, 0.01); g.font = "900 5.2px 'Segoe UI Black'"; g.fillText(label, 0, 3); }
  g.restore();
};

/** A cat who sees everything. mood: 0 calm, 1 shocked. */
export function drawCat(g, t, mood) {
  g.lineCap = g.lineJoin = "round";
  const fur = "#5f6472", tail = 0.12 * Math.sin(t * 2.2);
  seg(g, [[0.16, -0.05], [0.42, -0.02 + tail], [0.36, -0.28 + tail]], 0.085);
  seg(g, [[0.16, -0.05], [0.42, -0.02 + tail], [0.36, -0.28 + tail]], 0.045, fur);
  shape(g, fur, (q) => { q.moveTo(-0.16, 0); q.quadraticCurveTo(-0.17, -0.4, 0, -0.42); q.quadraticCurveTo(0.2, -0.38, 0.2, 0); q.closePath(); });
  shape(g, "#f4efe6", blob(-0.01, -0.12, 0.075, 0.11), 0);
  g.translate(0, -0.46 - 0.04 * mood);
  for (const k of [-1, 1]) shape(g, fur, (q) => { q.moveTo(k * 0.16, -0.06); q.lineTo(k * 0.15, -0.24); q.lineTo(k * 0.03, -0.14); q.closePath(); });
  shape(g, fur, blob(0, 0, 0.18, 0.155));
  for (const k of [-1, 1]) {
    shape(g, "#ffe14d", blob(k * 0.07, -0.015, 0.045 + 0.018 * mood), 0.014);
    if (mood < 0.5) shape(g, fur, (q) => q.rect(k * 0.07 - 0.05, -0.075, 0.1, 0.05), 0);
    shape(g, INK, blob(k * 0.07, -0.01, lerp(0.012, 0.03, mood), 0.03), 0);
    if (mood < 0.5) seg(g, [[k * 0.07 - 0.045, -0.025], [k * 0.07 + 0.045, -0.025]], 0.014);
    for (const j of [0, 1]) seg(g, [[k * 0.09, 0.055 + j * 0.02], [k * 0.23, 0.04 + j * 0.05]], 0.008);
  }
  shape(g, "#ff9aa8", blob(0, 0.045, 0.02, 0.015), 0.008);
}

/** A plane with a live canvas: view is the part of the puppet's plane it shows (metres). */
export class Puppet {
  constructor(size = 2048) {
    this.canvas = new OffscreenCanvas(size, size);
    this.g = this.canvas.getContext("2d");
    this.tex = new THREE.CanvasTexture(this.canvas);
    this.tex.colorSpace = THREE.SRGBColorSpace;
    this.tex.anisotropy = 8;
    const mat = new THREE.MeshBasicMaterial({ map: this.tex, alphaTest: 0.5, side: THREE.DoubleSide, transparent: false });
    this.mesh = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), mat);
    this.mesh.castShadow = true;
    this.root = new THREE.Group();
    this.root.add(this.mesh);
  }
  /** draw(g) paints in metres, y down, origin at the feet. flat lays the puppet on the ground (for views from above). */
  set(scene, pos, cam, paint, { view = [0, 0.95, 3.1], scale = 1, flat = null, tint = 0xffffff } = {}) {
    const [vx, vy, vs] = view, n = this.canvas.width, k = n / vs, g = this.g;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, n, n);
    g.setTransform(k, 0, 0, k, n / 2 - vx * k, n / 2 + vy * k);
    paint(g);
    this.tex.needsUpdate = true;
    this.mesh.material.color.set(tint).multiplyScalar(1.14);
    this.mesh.scale.set(vs, vs, 1);
    this.mesh.position.set(vx, vy, 0);
    this.root.scale.setScalar(scale);
    this.root.position.set(...pos);
    this.root.rotation.set(0, 0, 0);
    if (flat !== null) this.root.rotation.set(-Math.PI / 2, 0, flat);
    else this.root.rotation.y = Math.atan2(cam[0] - pos[0], cam[2] - pos[2]);
    this.root.visible = true;
    if (this.root.parent !== scene) scene.add(this.root);
  }
  person(scene, pos, cam, who, p, t, opt) {
    this.set(scene, pos, cam, (g) => draw(g, who, p, t), opt);
  }
}
