// AI-DRAFT: review and understand before use (rule A3.3).
//
// BLE data simulator. ALL DATA PRODUCED HERE IS SYNTHETIC (random numbers from a seeded PRNG),
// NOT measurements and NOT from any real person or device. It exists only so the UI can be
// developed without hardware. The score formulas and distributions are invented for the demo.
// The simulator emits encoded 22-byte packets, so the UI exercises the same decode() path as BLE.
import { PacketType, encode } from "./proto.ts";
import type { Packet } from "./proto.ts";

export const SYNTHETIC_LABEL = "СИНТЕТИЧЕСКИЕ ДАННЫЕ: симуляция, а не измерения";

const DAY_S = 86400;
// Arbitrary fixed coordinates for synthetic fall events (same as in the golden test vector).
const FAKE_LAT_E7 = 551234567;
const FAKE_LON_E7 = 376543210;

/** mulberry32: small deterministic PRNG, returns floats in [0, 1). */
export function makeRng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function clamp(x: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, x));
}

function around(rng: () => number, centre: number, spread: number): number {
  return Math.round(centre + (rng() * 2 - 1) * spread);
}

function balancePacket(rng: () => number, ts: number, swayFactor: number): Packet {
  const sway = Math.max(1, around(rng, 2000 * swayFactor, 300));
  const score = clamp(Math.round(100 - (sway - 1000) / 30), 0, 100); // invented mapping
  return { version: 1, type: PacketType.BALANCE_RESULT, timestampS: ts, valueA: sway, latE7: null, lonE7: null, valueB: score };
}

function stepsPacket(rng: () => number, ts: number, reactionFactor: number): Packet {
  const reaction = Math.max(1, around(rng, 900 * reactionFactor, 120));
  const score = clamp(Math.round(100 - (reaction - 500) / 12), 0, 100); // invented mapping
  return { version: 1, type: PacketType.STEPS_RESULT, timestampS: ts, valueA: reaction, latE7: null, lonE7: null, valueB: score };
}

export interface HistoryOptions {
  /** PRNG seed (default 1). Same options -> identical output. */
  seed?: number;
  /** "Now" in unix seconds; the last day of history ends here. */
  endS: number;
  /** Number of days (default 21). */
  days?: number;
  /** If true, the last 7 days get larger sway and slower reactions (so the week-over-week rule has something to show). */
  drift?: boolean;
}

/** Synthetic history: per day one balance test, one steps test, one status packet, rare FALL/FOG events. Chronological. */
export function simulateHistory(opts: HistoryOptions): Packet[] {
  const rng = makeRng(opts.seed ?? 1);
  const days = opts.days ?? 21;
  const out: Packet[] = [];
  for (let d = days - 1; d >= 0; d--) {
    const dayStart = opts.endS - (d + 1) * DAY_S;
    const recent = d < 7;
    const swayF = opts.drift && recent ? 1.3 : 1;
    const reactF = opts.drift && recent ? 1.25 : 1;
    const at = (hour: number) => dayStart + Math.floor(hour * 3600 + rng() * 3600);
    out.push(balancePacket(rng, at(9), swayF));
    out.push(stepsPacket(rng, at(10), reactF));
    out.push({ version: 1, type: PacketType.STATUS, timestampS: at(20), valueA: around(rng, 3800 - (days - d) * 10, 20), latE7: null, lonE7: null, valueB: 0 });
    const r = rng();
    if (r < 0.05) {
      out.push({ version: 1, type: PacketType.FALL_EVENT, timestampS: at(15), valueA: around(rng, 4000, 1500), latE7: FAKE_LAT_E7, lonE7: FAKE_LON_E7, valueB: rng() < 0.5 ? 1 : 0 });
    } else if (r < 0.15) {
      out.push({ version: 1, type: PacketType.FOG_EVENT, timestampS: at(13), valueA: around(rng, 6000, 3000), latE7: null, lonE7: null, valueB: 0 });
    }
  }
  return out.sort((a, b) => a.timestampS - b.timestampS);
}

/** Same as simulateHistory but already encoded into 22-byte wire packets. */
export function simulateHistoryBytes(opts: HistoryOptions): Uint8Array[] {
  return simulateHistory(opts).map(encode);
}

export interface LiveOptions {
  seed?: number;
  intervalMs?: number;
  /** Clock source in unix seconds (injectable for tests). */
  nowS?: () => number;
}

/** Emits one random synthetic packet (as bytes) every intervalMs. Returns a stop function. */
export function startLiveSimulation(onBytes: (bytes: Uint8Array) => void, opts: LiveOptions = {}): () => void {
  const rng = makeRng(opts.seed ?? 7);
  const now = opts.nowS ?? (() => Math.floor(Date.now() / 1000));
  const timer = setInterval(() => {
    const ts = now();
    const r = rng();
    const p: Packet =
      r < 0.4 ? balancePacket(rng, ts, 1)
      : r < 0.8 ? stepsPacket(rng, ts, 1)
      : r < 0.9 ? { version: 1, type: PacketType.STATUS, timestampS: ts, valueA: around(rng, 3800, 50), latE7: null, lonE7: null, valueB: 0 }
      : { version: 1, type: PacketType.FALL_EVENT, timestampS: ts, valueA: around(rng, 4000, 1500), latE7: FAKE_LAT_E7, lonE7: FAKE_LON_E7, valueB: rng() < 0.5 ? 1 : 0 };
    onBytes(encode(p));
  }, opts.intervalMs ?? 3000);
  return () => clearInterval(timer);
}
