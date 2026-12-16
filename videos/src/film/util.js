// AI-DRAFT: small maths helpers. Everything is a pure function of time, so frames are repeatable.
export const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
export const lerp = (a, b, u) => a + (b - a) * u;
export const ramp = (x, a, b) => clamp((x - a) / (b - a));
export const smooth = (u) => ((u = clamp(u)), u * u * (3 - 2 * u));
export const out = (u) => 1 - (1 - clamp(u)) ** 3;
export const into = (u) => clamp(u) ** 2.4;
export const back = (u) => ((u = clamp(u)), 1 + 2.7 * (u - 1) ** 3 + 1.7 * (u - 1) ** 2);
export const lerp3 = (a, b, u) => a.map((v, i) => lerp(v, b[i], u));
export const wob = (t, seed = 0) =>
  Math.sin(t * 1.7 + seed) * 0.5 + Math.sin(t * 2.9 + seed * 2.1) * 0.3 + Math.sin(t * 5.3 + seed * 3.7) * 0.2;

export function rng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let x = Math.imul(s ^ (s >>> 15), 1 | s);
    x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}
