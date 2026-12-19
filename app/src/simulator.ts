// AI-DRAFT: review and understand before use (rule A3.3).
//
// BLE data simulator. ALL DATA PRODUCED HERE IS SYNTHETIC (random numbers from a seeded PRNG),
// NOT measurements and NOT from any real person or device. It exists only so the UI can be
// developed without hardware. The event rates and durations are invented for the demo.
// The simulator emits encoded 22-byte packets, so the UI exercises the same decode() path as BLE.
import { FallCancel, PacketType, encode } from "./proto.ts";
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

function around(rng: () => number, centre: number, spread: number): number {
  return Math.round(centre + (rng() * 2 - 1) * spread);
}

function statusPacket(rng: () => number, ts: number, centreMv: number): Packet {
  return { version: 1, type: PacketType.STATUS, timestampS: ts, valueA: around(rng, centreMv, 20), latE7: null, lonE7: null, valueB: 0 };
}

function fogPacket(rng: () => number, ts: number): Packet {
  return { version: 1, type: PacketType.FOG_EVENT, timestampS: ts, valueA: Math.max(500, around(rng, 6000, 3000)), latE7: null, lonE7: null, valueB: 0 };
}

function fallPacket(rng: () => number, ts: number, valueB = Math.floor(rng() * 3)): Packet {
  return { version: 1, type: PacketType.FALL_EVENT, timestampS: ts, valueA: around(rng, 4000, 1500), latE7: FAKE_LAT_E7, lonE7: FAKE_LON_E7, valueB };
}

export interface HistoryOptions {
  /** PRNG seed (default 1). Same options -> identical output. */
  seed?: number;
  /** "Now" in unix seconds; the last day of history ends here. */
  endS: number;
  /** Number of days (default 21). */
  days?: number;
}

/**
 * Synthetic history: per day one STATUS packet, 0..3 FOG episodes, rare FALL events. On top of that
 * one fall per cancel value and two events without a time, so the demo shows every kind of log entry.
 * Sorted by timestampS.
 */
export function simulateHistory(opts: HistoryOptions): Packet[] {
  const rng = makeRng(opts.seed ?? 1);
  const days = opts.days ?? 21;
  const out: Packet[] = [];
  for (let d = days - 1; d >= 0; d--) {
    const dayStart = opts.endS - (d + 1) * DAY_S;
    const at = (hour: number) => dayStart + Math.floor(hour * 3600 + rng() * 3600);
    out.push(statusPacket(rng, at(20), 3800 - (days - d) * 10));
    const fogCount = Math.floor(rng() * 4); // 0..3, invented
    for (let i = 0; i < fogCount; i++) out.push(fogPacket(rng, at(9 + i * 3)));
    if (rng() < 0.05) out.push(fallPacket(rng, at(15)));
  }
  const cancels = Object.values(FallCancel);
  for (const cancel of cancels) {
    const fall = fallPacket(rng, opts.endS - Math.floor((days * DAY_S * (cancel + 1)) / (cancels.length + 1)), cancel);
    // The draft of decision 41 is written before the modem looks for a position.
    out.push(cancel === FallCancel.UNKNOWN ? { ...fall, latE7: null, lonE7: null } : fall);
  }
  // The belt did not know the time: uptime instead, and no GPS fix (it would have given the time).
  out.push({ ...fallPacket(rng, 125, FallCancel.NOT_CANCELLED), latE7: null, lonE7: null });
  out.push(fogPacket(rng, 480));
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
    const p: Packet = r < 0.5 ? statusPacket(rng, ts, 3800) : r < 0.9 ? fogPacket(rng, ts) : fallPacket(rng, ts);
    onBytes(encode(p));
  }, opts.intervalMs ?? 3000);
  return () => clearInterval(timer);
}
