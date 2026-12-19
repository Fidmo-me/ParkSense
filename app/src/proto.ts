// AI-DRAFT: review and understand before use (rule A3.3). Generated scaffolding, not the students' own work.
//
// 22-byte BLE packet (shared spec, also implemented in Rust firmware/core/src/proto.rs).
// Little-endian, fixed length:
//   off 0  u8   version = 1
//   off 1  u8   type: 1=FALL_EVENT, 2=FOG_EVENT, 5=STATUS (3 and 4 are reserved: former station results)
//   off 2  u32  timestamp_s (unix seconds; before 2026-01-01 = time unknown, then it is the belt's uptime)
//   off 6  u32  value_a: FALL/FOG = duration_ms; STATUS = battery_mv
//   off 10 i32  lat_e7 (0x7FFFFFFF = unknown)
//   off 14 i32  lon_e7 (same)
//   off 18 u16  value_b: FALL = FallCancel below; FOG = 0; STATUS = flags
//   off 20 u16  crc16 of bytes 0..19, CRC-16/CCITT-FALSE, stored little-endian
//
// Erasable TypeScript syntax only (no enums / namespaces / parameter properties),
// so Node can run this file directly via type stripping.

export const PACKET_LEN = 22;
export const PROTO_VERSION = 1;
export const COORD_UNKNOWN = 0x7fffffff;
/** 2026-01-01T00:00:00Z, same as MIN_PLAUSIBLE_UNIX_S in firmware/core/src/modem.rs (decision 30). */
export const MIN_PLAUSIBLE_UNIX_S = 1767225600;

/** valueB of FALL_EVENT: what the "I'm OK" button did (decision 31). */
export const FallCancel = {
  /** Not pressed: the belt tried to call for help. Not proof that the SMS or the call went through. */
  NOT_CANCELLED: 0,
  /** Cancelled before anything could reach the relative. */
  IN_TIME: 1,
  /** Cancelled when the alarm SMS or the call may already have reached the relative. */
  AFTER_ALARM: 2,
  /** The belt restarted during the alarm, so the outcome is not known (decision 41). The SMS may have gone. */
  UNKNOWN: 3,
} as const;

export const PacketType = {
  FALL_EVENT: 1,
  FOG_EVENT: 2,
  // 3 and 4 were the rehab station results (station removed 2026-12-14): reserved, decoded as "type" error.
  STATUS: 5,
} as const;

export type PacketTypeId = (typeof PacketType)[keyof typeof PacketType];

export interface Packet {
  version: number;
  type: PacketTypeId;
  /** Unix seconds, or the belt's uptime if it did not know the time: check hasTime() first. */
  timestampS: number;
  /** See header: meaning depends on type. */
  valueA: number;
  /** Degrees * 1e7, or null if unknown (0x7FFFFFFF). */
  latE7: number | null;
  lonE7: number | null;
  /** See header: meaning depends on type. */
  valueB: number;
}

/** timestampS is a real time, not an uptime or a clock that nobody set. */
export function hasTime(p: Packet): boolean {
  return p.timestampS >= MIN_PLAUSIBLE_UNIX_S;
}

export type DecodeError = "length" | "version" | "type" | "crc";

export type DecodeResult =
  | { ok: true; packet: Packet }
  | { ok: false; error: DecodeError };

/** CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, no xorout. check("123456789") = 0x29B1. */
export function crc16(bytes: Uint8Array): number {
  let crc = 0xffff;
  for (let i = 0; i < bytes.length; i++) {
    crc ^= (bytes[i] as number) << 8;
    for (let b = 0; b < 8; b++) {
      crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
    }
  }
  return crc;
}

function isKnownType(t: number): t is PacketTypeId {
  return t === PacketType.FALL_EVENT || t === PacketType.FOG_EVENT || t === PacketType.STATUS;
}

/** Decode and strictly validate. Never throws for malformed input. */
export function decode(bytes: Uint8Array): DecodeResult {
  if (bytes.length !== PACKET_LEN) return { ok: false, error: "length" };
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = v.getUint8(0);
  if (version !== PROTO_VERSION) return { ok: false, error: "version" };
  // Same check order as firmware/core/src/proto.rs: length, version, CRC, type.
  // A corrupted type byte is therefore reported as "crc"; "type" means an intact packet
  // with a type this build does not know.
  const crcStored = v.getUint16(20, true);
  if (crc16(bytes.subarray(0, 20)) !== crcStored) return { ok: false, error: "crc" };
  const type = v.getUint8(1);
  if (!isKnownType(type)) return { ok: false, error: "type" };
  const lat = v.getInt32(10, true);
  const lon = v.getInt32(14, true);
  return {
    ok: true,
    packet: {
      version,
      type,
      timestampS: v.getUint32(2, true),
      valueA: v.getUint32(6, true),
      latE7: lat === COORD_UNKNOWN ? null : lat,
      lonE7: lon === COORD_UNKNOWN ? null : lon,
      valueB: v.getUint16(18, true),
    },
  };
}

// ----- Fallback mode at ATT MTU 23-24 (decision 2): one packet as two notifications -----
// First fragment: 0x00 + packet bytes 0..19 (20 bytes). Second: 0x01 + bytes 19..22 (4 bytes).
// A whole packet is always 22 bytes, so the length tells the modes apart.
export const FIRST_FRAGMENT_LEN = 20;
export const SECOND_FRAGMENT_LEN = 4;
const FIRST_PART = FIRST_FRAGMENT_LEN - 1;

export type JoinResult =
  /** A whole packet, joined or as received; it still has to pass `decode`. */
  | { kind: "bytes"; bytes: Uint8Array }
  /** First fragment stored, waiting for the second. */
  | { kind: "wait" }
  /** A second fragment with no first one before it: dropped. */
  | { kind: "orphan" };

/**
 * Joins the two fragments of the fallback mode. Anything that is not a fragment is passed on as it
 * is (and drops a half-received packet). Halves of two different packets usually fail the CRC in
 * `decode`, but CRC-16 misses about 1 in 65536 of them; the belt always restarts a record from the
 * first fragment, so this needs a first fragment lost on the app side.
 * Create one per connection or call `reset()` on disconnect.
 */
export class FragmentJoiner {
  private first: Uint8Array | null = null;

  feed(bytes: Uint8Array): JoinResult {
    if (bytes.length === FIRST_FRAGMENT_LEN && bytes[0] === 0x00) {
      this.first = bytes.slice(1); // copy: the browser may reuse the notification buffer
      return { kind: "wait" };
    }
    if (bytes.length === SECOND_FRAGMENT_LEN && bytes[0] === 0x01) {
      const first = this.first;
      this.first = null;
      if (first === null) return { kind: "orphan" };
      const out = new Uint8Array(PACKET_LEN);
      out.set(first, 0);
      out.set(bytes.subarray(1), FIRST_PART);
      return { kind: "bytes", bytes: out };
    }
    this.first = null;
    return { kind: "bytes", bytes };
  }

  reset(): void {
    this.first = null;
  }
}

/** Encode (used by the simulator and tests). Throws RangeError if a field does not fit its width. */
export function encode(p: Packet): Uint8Array {
  const out = new Uint8Array(PACKET_LEN);
  const v = new DataView(out.buffer);
  checkRange("version", p.version, 0, 0xff);
  checkRange("type", p.type, 0, 0xff);
  checkRange("timestampS", p.timestampS, 0, 0xffffffff);
  checkRange("valueA", p.valueA, 0, 0xffffffff);
  checkRange("valueB", p.valueB, 0, 0xffff);
  v.setUint8(0, p.version);
  v.setUint8(1, p.type);
  v.setUint32(2, p.timestampS, true);
  v.setUint32(6, p.valueA, true);
  v.setInt32(10, encodeCoord("latE7", p.latE7), true);
  v.setInt32(14, encodeCoord("lonE7", p.lonE7), true);
  v.setUint16(18, p.valueB, true);
  v.setUint16(20, crc16(out.subarray(0, 20)), true);
  return out;
}

function checkRange(name: string, x: number, lo: number, hi: number): void {
  if (!Number.isInteger(x) || x < lo || x > hi) {
    throw new RangeError(`${name} out of range [${lo}, ${hi}]: ${x}`);
  }
}

function encodeCoord(name: string, c: number | null): number {
  if (c === null) return COORD_UNKNOWN;
  // 0x7FFFFFFF is reserved as the "unknown" marker, so it is not a valid coordinate.
  checkRange(name, c, -0x80000000, 0x7ffffffe);
  return c;
}

export function toHex(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += b.toString(16).padStart(2, "0");
  return s;
}

/** Throws on odd length or non-hex characters. */
export function fromHex(hex: string): Uint8Array {
  if (hex.length % 2 !== 0 || !/^[0-9a-fA-F]*$/.test(hex)) throw new Error("invalid hex string");
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}
