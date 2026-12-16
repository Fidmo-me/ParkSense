// AI-DRAFT: the shot list. A shot starts at a word of the narration and lasts until the next one.
// draw(k, s, u): k is the toolkit from main.js, s seconds since the cut, u 0..1 over the shot.
import { cup, DAUGHTER, DAUGHTER_OUT, drawCat, mix, onBack, phoneProp, pose, prone, SERIK, SERIK_OUT, sitting, walk } from "./puppet.js";
import { back, clamp, into, lerp, lerp3, out, ramp, smooth, wob } from "./util.js";

const RED = "#ff3b30", GREEN = "#3df08a";
const beat = (s, on = RED, off = "#5a1010") => (s * 4 % 1 < 0.55 ? on : off);
const PI = Math.PI;

const cat = (k, x, z, mood, o) => k.C.set(k.scene, [x, 0, z], k.eye, (g) => drawCat(g, k.t, mood), { view: [0.05, 0.3, 0.95], ...o });
const tripPose = (u) => {
  const a = walk(0.4, 0.24), m = pose({ hip: [0.25, 0.66], tilt: 0.75, neck: -0.5, hand0: [0.9, 1.05], hand1: [0.85, 0.7], foot0: [-0.42, 0.16], foot1: [-0.28, 0.03], fa0: 0.8, fa1: 0.3 });
  const p = prone({ hip: [0.75, 0.22], hand0: [1.7, 0.06], hand1: [1.5, 0.05], foot0: [0.1, 0.05], foot1: [0.16, 0.05] });
  const q = u < 0.45 ? mix(a, m, smooth(u / 0.45)) : mix(m, p, into((u - 0.45) / 0.55));
  return { ...q, eye: 1.3, mouth: "o", browY: 1 };
};
const slipPose = (u) => {
  const a = walk(0.4, 0.26), m = pose({ hip: [0.1, 0.95], tilt: -1.0, neck: 0.3, hand0: [-0.75, 1.2], hand1: [0.15, 1.65], foot0: [0.75, 1.35], foot1: [0.55, 1.6], fa0: -1.5, fa1: -1.8, bend: -1 });
  const q = u < 0.5 ? mix(a, m, out(u / 0.5)) : mix(m, onBack({ bend: -1 }), into((u - 0.5) / 0.5));
  return { ...q, eye: 1.3, mouth: "o", browY: 1 };
};

export const SHOTS = [
  // ---- hook ----
  { at: ["h1", 0], set: "home", sfx: [["step", 0.15], ["step", 0.55], ["step", 0.95]], draw(k, s, u) {
    k.cam(lerp3([-0.6, 0.75, 4.1], [-0.1, 0.85, 2.75], smooth(u)), [-0.3 + 0.2 * u, 1.0, 0], 46);
    const ph = s * 7.5;
    k.A.person(k.scene, [-0.75 + s * 0.42, 0, 0.6], k.eye, SERIK, walk(ph, 0.17, { mouth: "smile", browY: 0.4 }), k.t);
    cat(k, 1.35, -0.6, 0);
  } },
  { at: ["h1", 5], set: "home", sfx: [["tick", 0.02], ["tick", 0.14], ["tick", 0.26], ["tick", 0.38], ["tick", 0.5], ["tick", 0.62]], draw(k, s, u) {
    k.cam([lerp(0.4, -0.15, u), 1.0, lerp(1.75, 1.45, out(u))], [0, 0.86, 0.4], 44);
    k.torso([0, 0.86, 0.3], [0, -0.1, 0.02 * Math.sin(s * 9)], { led: "#58b7ff" });
    k.rings(s, "#58b7ff", 7, 5);
    k.badge("100 раз в секунду", 330, u, "#1f6feb");
  } },
  { at: ["h2", 0], set: "home", sfx: [["boing", 0.75]], draw(k, s, u) {
    const a = ramp(s, 0.65, 0.85), b = 1 - ramp(u, 0.86, 0.95);
    k.cam([0.1, 0.95, 1.6 - 0.15 * u], [0, 0.84, 0.4], 44, 0.05 * a * b);
    k.torso([0, 0.82, 0.3], [0, 0.06 * Math.sin(s * 30) * a * b, 0], { led: a * b > 0.5 ? RED : GREEN });
    k.beltEyes(a * b, ramp(s, 0.05, 0.25));
  } },
  { at: ["h2", 4], set: "home", sfx: [["rattle", 0.1], ["rattle", 0.8]], draw(k, s, u) {
    k.cam(lerp3([0.5, 1.3, 2.9], [0.35, 1.25, 2.3], smooth(u)), [0.12, 1.02, 0.4], 46);
    const sh = 0.018 * Math.sin(s * 38);
    k.A.person(k.scene, [0, 0, 0.4], k.eye, SERIK, pose({ tilt: 0.06, hand1: [0.38 + sh, 0.98 + sh * 0.6], hand0: [-0.3, 0.55], lookX: 0.7, lookY: 0.9, browA: -0.7, mouth: "sad", prop1: cup(k.t, sh * 4) }), k.t);
    cat(k, -0.95, -0.7, 0);
  } },
  { at: ["h2", 8], set: "home", sfx: [["slide", 0.1]], draw(k, s, u) {
    k.cam([-0.2, 0.35, 2.9 - 0.4 * u], [0.1, 1.05, 0.4], 56, 0.14 * Math.sin(s * 3.4));
    const w = Math.sin(s * 7.5);
    k.A.person(k.scene, [0, 0, 0.4], k.eye, SERIK, pose({ hip: [0.1 * w, 0.62], tilt: 0.34 * w, neck: -0.2 * w, hand0: [-0.6, 1.1 + 0.3 * w], hand1: [0.6, 1.1 - 0.3 * w], foot0: [-0.1, 0.1 * Math.max(0, w)], foot1: [0.1, 0.1 * Math.max(0, -w)], eye: 1.3, browY: 1, mouth: "o", sweat: 1 }), k.t);
    cat(k, 1.0, -0.9, 1);
  } },
  { at: ["h3", 0], set: "home", sfx: [["riser", 0.0], ["boing", 0.55]], draw(k, s, u) {
    k.cam([lerp(-2.6, -1.75, smooth(u)), lerp(0.75, 0.42, smooth(u)), lerp(3.2, 1.75, smooth(u))], [-0.65, 0.22, 0.3], 46, lerp(0.12, -0.04, u));
    k.rugEyes(1, ramp(s, 0.5, 0.75));
  } },
  // ---- Monday: trip over the rug ----
  { at: ["a1", 0], set: "calendar", sfx: [["pop", 0.05], ["paper", 0.62]], draw(k, s, u) {
    k.cam([0, 0, lerp(4.9, 4.3, out(s * 3))], [0, -0.1, 0], 42);
    k.S.tear(0);
  } },
  { at: ["a1", 1], set: "home", sfx: [["step", 0.1], ["step", 0.42], ["step", 0.74]], draw(k, s, u) {
    const x = -2.35 + s * 0.85;
    k.cam([x + 0.75, 0.95, 3.7 - 0.3 * u], [x + 0.3, 0.8, -0.2], 50);
    k.A.person(k.scene, [x, 0, 0.35], k.eye, SERIK, walk(s * 9.5, 0.2, { mouth: "smile", lookX: 0.9, hand1: [0.55, 1.0] }), k.t);
    cat(k, 0.4, -1.2, 0);
  } },
  { at: ["a1", 5], set: "home", sfx: [["step", 0.15], ["step", 0.5], ["snag", 0.95]], draw(k, s, u) {
    k.cam([lerp(-0.45, -0.6, u), 0.5, lerp(2.05, 1.75, u)], [-0.85, 0.12, 0.35], 40, -0.06);
    k.rugEyes(1, u > 0.68 ? 0 : 1, 0.75);
    const x = lerp(-1.55, -0.98, out(u * 1.1));
    const p = walk(s * 8, 0.19);
    if (u > 0.68) { p.foot1 = [0.18 + 0.04 * Math.sin(s * 50), 0.02]; p.fa1 = 0.12; p.foot0 = [-0.16, 0]; }
    k.A.person(k.scene, [x, 0, 0.35], k.eye, SERIK, p, k.t, { view: [0.1, 0.45, 1.3] });
    if (u > 0.68) k.spark([-0.72, 0.16, 0.4], ramp(u, 0.68, 0.95));
  } },
  { at: ["a2", -0.3], set: "home", sfx: [["fall", 0.0], ["thud", 0.36]], draw(k, s, u) {
    const hit = ramp(s, 0.36, 0.4), q = Math.exp(-5 * Math.max(0, s - 0.36)) * hit;
    const go = -0.65 * (1 - ramp(s, 0.02, 0.38));
    k.cam([0.35 + go + 0.1 * q * Math.sin(s * 90), 0.6 + 0.12 * q * Math.cos(s * 77), 3.6 - 0.35 * u], [0.2 + go, 0.36, 0], 50, 0.06 * q * Math.sin(s * 60));
    k.A.person(k.scene, [-0.95, 0, 0.35], k.eye, SERIK, { ...tripPose(ramp(s, 0, 0.37)), led: hit ? RED : GREEN, eye: hit ? 0 : 1.3, mouth: hit ? "grit" : "o" }, k.t, { view: [0.4, 0.95, 3.3] });
    cat(k, 1.45, -1.0, 1, {});
    if (hit) k.dust([0.35, 0.05, 0.5], s - 0.36);
    if (hit) k.stars([1.0, 0.75, 0.45], s);
  } },
  { at: ["a3", 0], set: "home", sfx: [["blip", 0.1], ["thud2", 0.85], ["flat", 1.3]], draw(k, s, u) {
    k.cam([lerp(0.7, 0.35, u), 0.62, lerp(1.6, 1.35, u)], [0.2, 0.33, 0.35], 46, 0.04);
    k.torso([0.2, 0.31, 0.3], [0, 0.1, -1.45], { led: beat(s) });
    k.graph(ramp(s, 0, k.len * 0.92), (k.word("a3", 2) - k.start) / (k.len * 0.92));
  } },
  { at: ["a4", 0], set: "home", sfx: [["beep", 0.1], ["beep", 0.4], ["beep", 0.7], ["beep", 1.0]], draw(k, s, u) {
    const z = 0.02 * Math.sin(s * 70);
    k.cam([0.1 + z * 0.4, 0.75, 1.65], [0.2, 0.28, 0.35], 44, z);
    k.torso([0.2 + z * 0.3, 0.31, 0.3], [0, 0, -1.45 + z], { led: beat(s) });
    k.rings(s, RED, 3, 4);
  } },
  { at: ["a4", 3], set: "home", sfx: [["tock", 0.1], ["tock", 0.5], ["tock", 0.9]], draw(k, s, u) {
    k.cam([0.75, 1.3 - 0.1 * u, 3.0 - 0.25 * u], [0.3, 0.52, 0.3], 48, -0.05);
    k.A.person(k.scene, [-0.95, 0, 0.35], k.eye, SERIK, prone({ hip: [0.75, 0.22], hand0: [1.7, 0.06], hand1: [1.5, 0.05], foot0: [0.1, 0.05], foot1: [0.16, 0.05], eye: 1, mouth: "grit", led: beat(s) }), k.t, { view: [0.4, 0.95, 3.3] });
    k.count(30 - Math.floor(s * 2.2), 1 - s * 0.03, 540, 440, 1);
    cat(k, 1.55, -0.5, 1);
  } },
  { at: ["a5", 0], set: "home", sfx: [["pop", 0.05]], draw(k, s, u) {
    k.cam([0.4, 0.7, 2.9 - 0.2 * u], [0.14, 0.55, 0.35], 46);
    const r = out(s * 4);
    k.A.person(k.scene, [0, 0, 0.35], k.eye, SERIK, sitting({ hand1: [0.42, lerp(0.4, 1.0, r)], mouth: "smile", browY: 0.5, led: beat(s), extra: (g) => k.thumb(g, [0.42, -lerp(0.4, 1.0, r)]) }), k.t);
    cat(k, -1.0, -0.6, 0);
  } },
  { at: ["a5", 2], set: "home", sfx: [["steam", 0.1], ["pop", 0.45]], draw(k, s, u) {
    k.cam([0.2, 0.95, lerp(2.5, 2.05, out(u))], [0.12, 0.98, 0], 50, 0.03);
    k.S.score(s > 0.4);
    const r = ramp(s, 0, 0.5);
    k.A.person(k.scene, [0.02, 0, 0.3], k.eye, SERIK, sitting({ hip: [0, 0.2], browA: 1.3 * r, red: 0.85 * r, steam: r, mouth: "grit", lookX: -0.4, lookY: 1, neck: 0.12 + 0.03 * Math.sin(s * 40), led: beat(s) }), k.t);
  } },
  { at: ["a6", 0], set: "home", sfx: [["beep", 0.05], ["beep", 0.4], ["click", (w) => w("a6", 3) + 0.15], ["ok", (w) => w("a6", 3) + 0.21]], draw(k, s, u) {
    const hitAt = k.word("a6", 3) - k.start + 0.15, p = ramp(s, hitAt - 0.28, hitAt), done = s > hitAt + 0.03;
    k.cam([lerp(0.6, 0.2, smooth(u)), 1.0, lerp(1.7, 1.45, smooth(u))], [0.02, 0.74, 0.4], 46);
    const press = done ? 1 - 0.8 * ramp(s, hitAt + 0.25, hitAt + 0.4) : p > 0.92 ? 1 : 0;
    k.torso([0, 0.78, 0.3], [0, 0, 0], { led: done ? GREEN : beat(s), press });
    k.finger(done ? 1 - ramp(s, hitAt + 0.25, hitAt + 0.7) : into(p), ramp(s, 0.2, 0.5));
    if (done) k.flash(GREEN, s - hitAt);
    if (done) k.badge("Я В ПОРЯДКЕ", 400, (s - hitAt) * 1.2, "#16a34a");
    else k.count(Math.max(9, 14 - Math.floor(s * 3)), 0.4, 540, 400, 0.62);
  } },
  { at: ["a7", 0], set: "flat", sfx: [["sip", 0.75]], draw(k, s, u) {
    k.cam([lerp(-0.9, -0.3, u), 1.1, lerp(2.6, 1.9, smooth(u))], [0, 0.95, -1.4], 46);
    const sip = smooth(ramp(s, 0.5, 0.9)) * (1 - smooth(ramp(s, 1.7, 2.1)));
    k.B.person(k.scene, [0, 0, -1.25], k.eye, DAUGHTER, pose({ hip: [0, 0.5], foot0: [-0.14, 0], foot1: [0.14, 0], hand1: [lerp(0.36, 0.15, sip), lerp(0.8, 1.18, sip)], hand0: [-0.4, 0.62], eye: 1 - sip, mouth: "smile", prop1: cup(k.t, -0.4 * sip), lookX: 0.2 }), k.t);
    k.phoneAt([0.1, 0.47, -0.3], [-PI / 2, 0, 0.3], 0.26, null);
  } },
  { at: ["a7", 6], set: "home", sfx: [["ding2", 0.25]], draw(k, s, u) {
    k.cam([lerp(-0.25, 0.1, u), 1.25, lerp(2.5, 2.2, u)], [0, 1.2, 0.9], 42, -0.04);
    k.phoneAt([0, 1.17, 1.0], [-0.05, lerp(0.4, -0.12, out(u)), 0.04], 0.56, ["log", { u: ramp(s, 0.15, 0.6) }]);
  } },
  // ---- Tuesday: ice in the park ----
  { at: ["b1", 0], set: "calendar", sfx: [["paper", 0.0]], draw(k, s) {
    k.cam([0, 0, lerp(5.0, 4.4, out(s * 3))], [0, -0.1, 0], 42);
    k.S.tear(ramp(s, 0, 0.42));
  } },
  { at: ["b1", 1], set: "park", sfx: [["snow", 0.1], ["snow", 0.5], ["snow", 0.9], ["birds", 0.1]], draw(k, s, u) {
    k.cam([lerp(0.9, 0.3, u), 0.6, lerp(5.0, 4.2, u)], [0.35, 1.35, -2], 56);
    k.S.update(k.t);
    k.A.person(k.scene, [-0.75 + s * 0.62, 0, 0.6], k.eye, SERIK_OUT, walk(s * 9, 0.21, { mouth: "smile", browY: 0.5, lookY: -0.6 }), k.t);
  } },
  { at: ["b1", 5], set: "home", sfx: [["vibro", 0.15], ["vibro", 0.8]], draw(k, s, u) {
    k.cam([2.5 - 0.15 * u, 1.25, 0.75 - 0.15 * u], [2.22, 0.85, -0.75], 48);
    const z = 0.03 * Math.sin(s * 80) * (s * 1.4 % 1 < 0.6);
    k.phoneAt([2.28, 0.93, -0.68], [-0.45, 0.25 + z, z], 0.26, ["call", { t: k.t, name: "Дочка" }]);
    cat(k, 1.92, -1.65, 0, { scale: 1.9 });
    k.say("А я тоже дома", [1.95, 1.3, -1.65], ramp(s, 0.45, 0.7));
  } },
  { at: ["b1", 9], set: "park", sfx: [["snow", 0.05], ["shine", 0.45]], draw(k, s, u) {
    const x = lerp(-1.25, -0.5, u);
    k.cam([lerp(0.5, 0.35, u), 0.42, lerp(2.3, 1.95, u)], [x * 0.5 + 0.1, 0.2, 0], 46, 0.05);
    k.S.update(k.t);
    k.A.person(k.scene, [x, 0, 0.1], k.eye, SERIK_OUT, walk(s * 8, 0.21), k.t, { view: [0.1, 0.65, 1.7] });
    k.glint([0.35, 0.03, 0.2], s);
  } },
  { at: ["b2", -0.28], set: "park", sfx: [["slip", 0.0], ["thud", 0.5]], draw(k, s, u) {
    const T = 0.5, hit = s > T, q = hit ? Math.exp(-5 * (s - T)) : 0;
    k.cam([0.3 + 0.1 * q * Math.sin(s * 90), 0.55 + 0.1 * q * Math.cos(s * 80), 4.2 - 0.3 * u], [0.2, 0.62, 0], 50, 0.06 * q * Math.sin(s * 70));
    k.S.update(k.t, 1);
    k.A.person(k.scene, [lerp(0.15, 0.55, ramp(s, 0, T)), 0, 0.1], k.eye, SERIK_OUT, { ...slipPose(ramp(s, 0, T)), led: hit ? RED : GREEN, eye: hit ? 0 : 1.3 }, k.t);
    if (hit) k.dust([0.2, 0.05, 0.4], s - T, "#ffffff");
    if (hit) k.stars([-0.35, 0.75, 0.3], s);
  } },
  { at: ["b3", 0], set: "park", sfx: [["beep", 0.05], ["beep", 0.45], ["beep", 0.85]], draw(k, s, u) {
    k.camUp([0, lerp(2.9, 3.7, u), -0.72], [0, 0, -0.75], 48, lerp(-0.5, -0.1, u));
    k.S.update(k.t, 1);
    k.A.person(k.scene, [0.2, 0.06, 0.25], k.eye, SERIK_OUT, pose({ hand0: [-0.62, 0.95], hand1: [0.6, 0.75], foot0: [-0.22, 0.02], foot1: [0.25, 0], fa0: 0.3, eye: 0, mouth: "flat", led: beat(s) }), k.t, { flat: 0.2, view: [0, 0.9, 3.1] });
    k.count(30, 1, 830, 330, 0.8);
  } },
  { at: ["b3", 2], set: "park", sfx: [["beep", 0.05], ["beep", 0.4], ["beep", 0.7]], draw(k, s, u) {
    k.cam([lerp(0.6, 0.3, u), 0.6, 1.5], [0, 0.34, 0.3], 46);
    k.S.update(k.t, 1);
    k.torso([0, 0.32, 0.15], [-0.35, 0, -1.45], { led: beat(s) });
    k.count(20, 0.66, 540, 420, 1);
    k.rings(s, RED, 3, 3);
  } },
  { at: ["b3", 3], set: "park", sfx: [["beep", 0.05], ["beep", 0.3], ["beep", 0.55]], draw(k, s, u) {
    k.cam([0.75, 0.8, lerp(4.0, 3.7, u)], [0.72, 0.95, -1.5], 46, 0.05);
    k.S.update(k.t, 1);
    k.A.person(k.scene, [1.02, 0, 0.1], k.eye, SERIK_OUT, onBack({ eye: 0, mouth: "flat", led: beat(s) }), k.t);
    k.count(10, 0.33, 540, 330, 1);
  } },
  { at: ["b3", 4], set: "park", sfx: [["beep", 0.05], ["beep", 0.25], ["beep", 0.45], ["beep", 0.65], ["wind", 0]], draw(k, s, u) {
    k.cam([lerp(0.25, 0.02, u), 0.65, lerp(1.35, 1.15, u)], [0, 0.35, 0.3], 46);
    k.S.update(k.t, 1);
    k.torso([0, 0.32, 0.15], [-0.45, 0, -1.45], { led: beat(s * 1.6) });
    k.count(Math.max(0, 3 - Math.floor(s * 3)), clamp(0.1 - s * 0.1), 540, 400, 1);
  } },
  { at: ["b4", 0], set: "park", sfx: [["power", 0.05], ["boom", 0.6]], draw(k, s, u) {
    k.cam([lerp(-0.7, 0.45, smooth(u)), lerp(0.3, 0.62, u), 1.4], [0, 0.46, 0.3], 50, lerp(0.16, -0.05, u));
    k.S.update(k.t, 1);
    k.torso([0, lerp(0.32, 0.55, out(u * 2.2)), 0.15], [-0.1, 0, -1.4 * (1 - out(u * 2.2))], { led: RED, power: 5 });
    k.speed(u);
    k.beltEyes(1, 1);
  } },
  { at: ["b4", 4], set: "bench", sfx: [["open", 0.15], ["shine", 0.75]], draw(k, s, u) {
    k.cam([lerp(2.7, 1.5, smooth(u)), lerp(3.9, 3.0, smooth(u)), lerp(4.2, 3.4, smooth(u))], [0.45, 1.75, 0.15], 46);
    k.S.belt.pose({ explode: 0.95 * back(ramp(s, 0.1, 0.65)) });
    k.S.belt.group.rotation.z = lerp(-0.5, 0.15, u);
    k.S.belt.led(RED);
    k.tagOn(k.S.belt.parts.sim, "СИМКА", ramp(s, 0.7, 0.95));
  } },
  { at: ["b5", 0], set: "flat", sfx: [["send", 0.1], ["ding", 0.7]], draw(k, s, u) {
    k.cam([lerp(0.45, 0.1, out(u)), 1.35, lerp(2.7, 2.15, out(u))], [0, 1.2, 0.8], 42, 0.05);
    const z = s > 0.7 && s < 1.1 ? 0.03 * Math.sin(s * 90) : 0;
    k.phoneAt([0, 1.175, 0.9], [-0.05, lerp(-0.45, 0.1, out(u)), z - 0.03], 0.56, ["sms", { first: ramp(s, 0.65, 0.9) }]);
  } },
  { at: ["b6", 0], set: "space", sfx: [["space", 0], ["blip", 0.5], ["blip", 0.7], ["blip", 0.9], ["blip", 1.1]], draw(k, s, u) {
    k.cam([lerp(-2.6, 0.6, smooth(u)), lerp(3.4, 2.6, u), lerp(9.5, 8.3, u)], [0, 1.1, 0], 46, lerp(0.2, -0.05, u));
    k.S.update(k.t);
    k.beams([0.1, 0.0, 0.9], k.S.sats, ramp(s, 0.35, 0.8), s);
  } },
  { at: ["b6", 3], set: "flat", sfx: [["ring", 0.05]], draw(k, s, u) {
    k.cam([0.5, 1.05, lerp(1.9, 0.75, out(u * 1.5))], [0.05, 1.12, -1.2], 48, 0.05 * Math.sin(s * 30) * (1 - u));
    k.B.person(k.scene, [0, 0, -1.0], k.eye, DAUGHTER, pose({ hand1: [0.3, 1.18], hand0: [-0.3, 1.05], eye: 1.3, browY: 1, browA: -0.8, mouth: "o", lookX: 0.8, lookY: 0.5, sweat: 1, prop1: phoneProp("", s * 6 % 1 < 0.5 ? "#3df08a" : "#8fffc0", 0.1 * Math.sin(s * 60)) }), k.t);
    k.handRings([0.35, 1.25, -0.95], s, "#3df08a");
  } },
  { at: ["b7", 0], set: "flat", sfx: [["drop", 0.45], ["ding", 0.75]], draw(k, s, u) {
    k.cam([lerp(-0.4, 0, out(u)), 1.3, lerp(2.6, 1.85, smooth(u))], [0, 1.22, 0.8], 42, -0.05);
    k.phoneAt([0, 1.175, 0.9], [0, lerp(0.4, -0.06, out(u)), 0.03], 0.56, ["map", { u }]);
  } },
  { at: ["b8", 0], set: "road", sfx: [["car", 0], ["honk", 0.55]], draw(k, s, u) {
    const x = 20 + s * 13;
    k.cam([x + lerp(6.6, 3.6, u), lerp(0.7, 1.7, u), lerp(8.2, 7.6, u)], [x + 0.1, 1.15, 1.8], 46, -0.05);
    k.S.update(k.t, x);
    k.car([x, 0.02 * Math.sin(s * 40), 2], s * 13 / 0.4, 0.02 * Math.sin(s * 22));
    k.B.person(k.scene, [x + 0.1, 0.42, 2.0], k.eye, DAUGHTER_OUT, pose({ hip: [0, 0.42], hand1: [0.42, 0.72], hand0: [0.4, 0.68], browA: 1, mouth: "grit", lookX: 1 }), k.t, { scale: 0.86, view: [0, 1.15, 1.7] });
    k.speed(0.6);
  } },
  { at: ["b8", 3], set: "park", sfx: [["snow", 0.1], ["pop", 1.1]], draw(k, s, u) {
    k.cam([lerp(0.8, 0.35, u), 0.85, lerp(4.4, 3.95, u)], [0.25, 0.68, 0], 50);
    k.S.update(k.t, 0);
    k.A.person(k.scene, [-0.2, 0, 0.1], k.eye, SERIK_OUT, sitting({ mouth: "smile", browY: 0.3, lookX: 0.9, lookY: -0.5, hand1: [0.35, 0.75], led: RED }), k.t);
    k.B.person(k.scene, [0.72, 0, 0.0], k.eye, DAUGHTER_OUT, pose({ dir: -1, hip: [0, 0.45], foot0: [-0.15, 0], foot1: [0.25, 0], tilt: -0.1, hand0: [-0.42, 0.75], hand1: [0.38, 1.25], mouth: "talk", browA: -0.5, lookX: 0.5, prop1: phoneProp("103", "#ffffff", 0.1) }), k.t);
    k.say("Скорая? Мы в парке", [0.7, 1.75, 0], ramp(s, 0.35, 0.6));
  } },
  // ---- Wednesday: freezing ----
  { at: ["c1", 0], set: "calendar", sfx: [["paper", 0]], draw(k, s) {
    k.cam([0, 0, lerp(5.0, 4.4, out(s * 3))], [0, -0.1, 0], 42);
    k.S.tear(1 + ramp(s, 0, 0.42));
  } },
  { at: ["c1", 1], set: "hall", sfx: [["step", 0.1], ["step", 0.45], ["step", 0.8]], draw(k, s, u) {
    const x = -0.6 + s * 0.75;
    k.cam([x - 0.1, 1.1, lerp(3.6, 2.9, u)], [x + 0.55, 1.0, -1.2], 50);
    k.A.person(k.scene, [x, 0, -0.6], k.eye, SERIK, walk(s * 9, 0.2, { mouth: "smile", lookX: 0.9 }), k.t);
  } },
  { at: ["c1", 5], set: "hall", sfx: [["squelch", 0.35], ["stretch", 0.75]], draw(k, s, u) {
    k.cam([lerp(1.6, 1.35, u), 0.4, lerp(1.2, 0.85, u)], [1.08, 0.14, -0.6], 42, 0.06);
    const pull = Math.max(0, Math.sin(s * 7)) * 0.06, a = [-0.12, pull], b = [0.16, 0.06 - pull * 0.9];
    const p = pose({ hip: [0.03, 0.62], foot0: a, foot1: b, fa0: -pull * 3, fa1: -0.2 + pull * 3 });
    p.extra = (g) => k.goo(g, [a, b], s);
    k.A.person(k.scene, [1.05, 0, -0.6], k.eye, SERIK, p, k.t, { view: [0.05, 0.42, 1.3] });
  } },
  { at: ["c2", 0], set: "hall", sfx: [["strain", 0.1]], draw(k, s, u) {
    k.cam([lerp(0.4, 1.3, smooth(u)), 1.0, lerp(2.7, 2.1, smooth(u))], [1.2, 0.85, -0.6], 48, 0.03);
    const j = 0.014 * Math.sin(s * 46);
    const p = pose({ hip: [0.06 + j, 0.62], tilt: 0.2 + j, neck: -0.1, foot0: [-0.1, 0.02 * Math.abs(Math.sin(s * 23))], foot1: [0.1, 0.02 * Math.abs(Math.cos(s * 23))], hand0: [-0.35, 0.95 + j], hand1: [0.55, 1.0 - j], eye: 1.2, browA: -1, browY: 0.6, mouth: u > 0.5 ? "sad" : "grit", lookY: 1, sweat: 1 });
    p.extra = (g) => k.goo(g, [p.foot0, p.foot1], s);
    k.A.person(k.scene, [1.05, 0, -0.6], k.eye, SERIK, p, k.t);
  } },
  { at: ["c2", 2], set: "hall", sfx: [], draw(k, s, u) {
    k.cam([-0.6, lerp(2.6, 2.2, u), lerp(2.6, 2.2, u)], [1.5, 0.55, -1.2], 50, -0.08);
    const j = 0.012 * Math.sin(s * 46);
    const p = pose({ hip: [0.04 + j, 0.62], tilt: 0.14 + j, hand0: [-0.3, 0.75], hand1: [0.5, 0.98 + j], eye: 1, browA: -1, mouth: "sad", lookX: 1, sweat: 1 });
    p.extra = (g) => k.goo(g, [p.foot0, p.foot1], s);
    k.A.person(k.scene, [1.05, 0, -0.6], k.eye, SERIK, p, k.t);
  } },
  { at: ["c3", 0], set: "hall", sfx: [["calm", 0.2]], draw(k, s, u) {
    k.cam([lerp(1.4, 0.95, smooth(u)), 1.0, 0.75 - 0.15 * u], [1.0, 0.84, -0.5], 46);
    k.torso([1.0, 0.82, -0.6], [0, 0, 0.008 * Math.sin(s * 40)], { led: GREEN });
    k.beltEyes(0, ramp(s, 0.05, 0.25), true);
  } },
  { at: ["c3", 7], set: "hall", sfx: [["tock", 0.1], ["tock", 0.4], ["tock", 0.7], ["tock", 1.0], ["pop", 1.45], ["step", 1.7], ["step", 2.0]], draw(k, s, u) {
    const free = 1.4, go = Math.max(0, s - free);
    k.cam([lerp(0.9, 1.5, u), 0.9, 2.5], [1.2 + go * 0.5, 1.0, -0.6], 50);
    const j = go ? 0 : 0.012 * Math.sin(s * 46);
    const p = go ? walk(go * 9, 0.2, { mouth: "smile", browY: 0.6 }) : pose({ hip: [0.04 + j, 0.62], tilt: 0.14 + j, hand1: [0.5, 0.98 + j], eye: 1, browA: -1, mouth: "grit", lookY: 1, sweat: 1 });
    if (!go) p.extra = (g) => k.goo(g, [p.foot0, p.foot1], s);
    k.A.person(k.scene, [1.05 + go * 0.75, 0, -0.6], k.eye, SERIK, p, k.t);
    k.watch(Math.min(6.4, 6.4 * ramp(s, 0, free)), !!go);
  } },
  { at: ["c4", 0], set: "hall", sfx: [["swipe", 0.1], ["blip", 0.5], ["ding2", 0.9]], draw(k, s, u) {
    k.cam([lerp(0.55, 0.1, out(u)), 1.3, lerp(2.5, 2.15, out(u))], [0, 1.2, 0.8], 42, 0.04);
    k.phoneAt([0, 1.175, 0.9], [-0.04, lerp(-0.5, -0.1, out(u)), -0.03], 0.56, ["app", { u }]);
  } },
  { at: ["c4", 5], set: "flat", sfx: [["pop", 0.2]], draw(k, s, u) {
    k.cam([0.1, 1.15, lerp(2.9, 2.6, u)], [0.08, 0.95, -0.6], 50);
    k.A.person(k.scene, [-0.42, 0, -0.6], k.eye, SERIK, pose({ mouth: "smile", lookX: 0.9, hand1: [0.32, 0.95], browY: 0.4 }), k.t);
    k.B.person(k.scene, [0.52, 0, -0.65], k.eye, DAUGHTER, pose({ dir: -1, mouth: "smile", lookX: 0.8, lookY: 0.6, hand0: [-0.34, 1.02], hand1: [0.36, 0.7], prop0: phoneProp("", "#8fc1ff", -0.15) }), k.t);
    k.say(u > 0.5 ? "Факты!" : "Диагноз?", u > 0.5 ? [0.5, 1.82, -0.6] : [-0.4, 1.88, -0.6], ramp(s, u > 0.5 ? k.len * 0.5 : 0.1, u > 0.5 ? k.len * 0.5 + 0.2 : 0.3));
  } },
  // ---- ending ----
  { at: ["e1", 0], set: "home", sfx: [["pop", 0.3]], draw(k, s, u) {
    k.cam([lerp(2.4, 2.0, u), 1.15, lerp(3.5, 3.1, u)], [1.83, 0.9, -0.6], 50);
    k.A.person(k.scene, [1.35, 0, -0.25], k.eye, SERIK, pose({ mouth: "smile", lookX: 0.7, hand1: [0.3, 0.98], prop1: cup(k.t), browY: 0.3 }), k.t);
    k.B.person(k.scene, [2.3, 0, 0.10], k.eye, DAUGHTER, pose({ dir: -1, mouth: "talk", lookX: 0.8, hand0: [-0.32, 0.98], prop0: cup(k.t) }), k.t);
    cat(k, 1.82, 0.15, 0);
  } },
  { at: ["e1", 7], set: "home", sfx: [["boom", 0.1], ["shine", 0.5]], draw(k, s, u) {
    k.cam([lerp(-0.55, 0.3, smooth(u)), lerp(0.75, 0.95, u), lerp(1.7, 1.4, smooth(u))], [0, 0.8, 0.4], 46, lerp(0.1, -0.02, u));
    k.torso([0, 0.82, 0.3], [0, lerp(-0.35, 0.1, u), 0], { led: GREEN });
    k.rings(s, "#58b7ff", 2, 3);
  } },
  { at: ["e1", 11], set: "home", sfx: [["beep", 0.05], ["beep", 0.35], ["beep", 0.65]], draw(k, s, u) {
    k.cam([lerp(-0.45, 0.08, out(u)), lerp(0.62, 0.8, u), lerp(1.5, 1.2, out(u))], [0, 0.88, 0.4], 46, lerp(-0.1, 0.03, u));
    k.torso([0, 0.82, 0.3], [0, 0.03 * Math.sin(s * 40) * (s < 0.8), 0], { led: beat(s) });
    k.rings(s, RED, 3, 4);
    k.beltEyes(1, ramp(s, 0.02, 0.2));
  } },
  { at: ["e2", 0], set: "bench", sfx: [["tools", 0.1], ["tools", 0.8]], draw(k, s, u) {
    k.cam([lerp(-2.2, 0.4, smooth(u)), lerp(3.2, 4.6, u), lerp(4.6, 5.0, u)], [0.1, 0.7, 0.2], 48, lerp(0.12, 0, u));
    k.S.belt.pose({ explode: 0.55 + 0.1 * Math.sin(s * 2) });
    k.S.belt.group.rotation.z = -0.3 + 0.2 * u;
    k.S.belt.led(s * 2 % 1 < 0.5 ? GREEN : "#123020");
    k.smoke([1.95, 0.4, 0.95], s);
  } },
  { at: ["e2", 6], set: "bench", sfx: [["ok", 0.15]], draw(k, s, u) {
    k.cam([0.4, lerp(4.6, 6.2, out(u)), lerp(5.0, 6.0, out(u))], [0.1, 0.7, 0.2], 48);
    k.S.belt.pose({ explode: lerp(0.6, 0, smooth(ramp(s, 0.1, 0.7))) });
    k.S.belt.group.rotation.z = -0.1;
    k.S.belt.led(GREEN);
    k.endCard(ramp(s, 0.75, 1.15));
  } },
];
export const shotHelpers = { wob };
