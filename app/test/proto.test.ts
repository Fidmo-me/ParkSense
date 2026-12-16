// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  COORD_UNKNOWN,
  PACKET_LEN,
  PacketType,
  crc16,
  decode,
  encode,
  fromHex,
  hasTime,
  toHex,
} from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

// Golden vectors from the shared BLE packet spec (same hex is tested in Rust).
const FALL_HEX = "010100d2496b94110000072cdb20ea97711600001eda";
const STATUS_HEX = "010564d2496b1e0f0000ffffff7fffffff7f00000c77";
const FALL_NO_TIME_HEX = "01017d00000094110000ffffff7fffffff7f0000dde5";
const FALL_AFTER_ALARM_HEX = "010100d2496b94110000072cdb20ea97711602007cbc";

const FALL: Packet = {
  version: 1,
  type: PacketType.FALL_EVENT,
  timestampS: 1800000000,
  valueA: 4500,
  latE7: 551234567,
  lonE7: 376543210,
  valueB: 0,
};
const STATUS: Packet = {
  version: 1,
  type: PacketType.STATUS,
  timestampS: 1800000100,
  valueA: 3870,
  latE7: null,
  lonE7: null,
  valueB: 0,
};

test("crc16 check value for '123456789' is 0x29B1", () => {
  assert.equal(crc16(new TextEncoder().encode("123456789")), 0x29b1);
});

test("crc16 of empty input is the init value 0xFFFF", () => {
  assert.equal(crc16(new Uint8Array(0)), 0xffff);
});

test("golden vector FALL_EVENT: encode matches hex", () => {
  assert.equal(toHex(encode(FALL)), FALL_HEX);
});

test("golden vector FALL_EVENT: decode matches struct", () => {
  const r = decode(fromHex(FALL_HEX));
  assert.deepEqual(r, { ok: true, packet: FALL });
});

test("golden vector STATUS: encode matches hex", () => {
  assert.equal(toHex(encode(STATUS)), STATUS_HEX);
});

test("golden vector STATUS: decode matches struct (unknown coords -> null)", () => {
  const r = decode(fromHex(STATUS_HEX));
  assert.deepEqual(r, { ok: true, packet: STATUS });
});

test("golden vector FALL_EVENT without time: encode and decode match", () => {
  const p: Packet = { ...FALL, timestampS: 125, latE7: null, lonE7: null };
  assert.equal(toHex(encode(p)), FALL_NO_TIME_HEX);
  assert.deepEqual(decode(fromHex(FALL_NO_TIME_HEX)), { ok: true, packet: p });
});

test("golden vector FALL_EVENT cancelled after the alarm: encode and decode match", () => {
  const p: Packet = { ...FALL, valueB: 2 };
  assert.equal(toHex(encode(p)), FALL_AFTER_ALARM_HEX);
  assert.deepEqual(decode(fromHex(FALL_AFTER_ALARM_HEX)), { ok: true, packet: p });
});

test("golden vectors have the fixed length", () => {
  assert.equal(fromHex(FALL_HEX).length, PACKET_LEN);
  assert.equal(fromHex(STATUS_HEX).length, PACKET_LEN);
});

test("roundtrip for every packet type and extreme values", () => {
  for (const type of [1, 2, 5] as const) {
    const p: Packet = {
      version: 1,
      type,
      timestampS: 0xffffffff,
      valueA: 0xffffffff,
      latE7: -900000000,
      lonE7: 1800000000,
      valueB: 0xffff,
    };
    assert.deepEqual(decode(encode(p)), { ok: true, packet: p });
  }
});

test("decode accepts a view with non-zero byteOffset", () => {
  const raw = fromHex(FALL_HEX);
  const padded = new Uint8Array(PACKET_LEN + 5);
  padded.set(raw, 3);
  assert.deepEqual(decode(padded.subarray(3, 3 + PACKET_LEN)), { ok: true, packet: FALL });
});

test("reject wrong length", () => {
  const raw = fromHex(FALL_HEX);
  assert.deepEqual(decode(raw.subarray(0, 21)), { ok: false, error: "length" });
  assert.deepEqual(decode(new Uint8Array(23)), { ok: false, error: "length" });
  assert.deepEqual(decode(new Uint8Array(0)), { ok: false, error: "length" });
});

test("reject wrong version (even with a valid CRC)", () => {
  const raw = fromHex(FALL_HEX);
  raw[0] = 2;
  const crc = crc16(raw.subarray(0, 20));
  raw[20] = crc & 0xff;
  raw[21] = crc >> 8;
  assert.deepEqual(decode(raw), { ok: false, error: "version" });
});

test("reject unknown and reserved types 0, 3, 4, 6 (even with a valid CRC)", () => {
  for (const t of [0, 3, 4, 6, 255]) {
    const raw = fromHex(FALL_HEX);
    raw[1] = t;
    const crc = crc16(raw.subarray(0, 20));
    raw[20] = crc & 0xff;
    raw[21] = crc >> 8;
    assert.deepEqual(decode(raw), { ok: false, error: "type" }, `type ${t}`);
  }
});

test("corrupted type byte with stale CRC is reported as crc (same order as Rust)", () => {
  const raw = fromHex(FALL_HEX);
  raw[1] = 6;
  assert.deepEqual(decode(raw), { ok: false, error: "crc" });
});

test("reject any single-bit flip in payload or CRC", () => {
  const good = fromHex(STATUS_HEX);
  for (let byte = 2; byte < PACKET_LEN; byte++) {
    for (let bit = 0; bit < 8; bit++) {
      const bad = good.slice();
      bad[byte] = (bad[byte] as number) ^ (1 << bit);
      assert.deepEqual(decode(bad), { ok: false, error: "crc" }, `byte ${byte} bit ${bit}`);
    }
  }
});

test("encode rejects out-of-range fields", () => {
  assert.throws(() => encode({ ...FALL, valueB: 0x10000 }), RangeError);
  assert.throws(() => encode({ ...FALL, valueA: -1 }), RangeError);
  assert.throws(() => encode({ ...FALL, timestampS: 1.5 }), RangeError);
  assert.throws(() => encode({ ...FALL, latE7: COORD_UNKNOWN }), RangeError);
});

test("fromHex rejects malformed input", () => {
  assert.throws(() => fromHex("abc"));
  assert.throws(() => fromHex("zz"));
});

test("hasTime: everything before 2026-01-01 UTC is an unknown time", () => {
  assert.equal(hasTime({ ...FALL, timestampS: 0 }), false);
  assert.equal(hasTime({ ...FALL, timestampS: 125 }), false); // uptime
  assert.equal(hasTime({ ...FALL, timestampS: 1072915200 }), false); // 2004: a clock nobody set
  assert.equal(hasTime({ ...FALL, timestampS: 1767225599 }), false);
  assert.equal(hasTime({ ...FALL, timestampS: 1767225600 }), true);
  assert.equal(hasTime(FALL), true);
});
