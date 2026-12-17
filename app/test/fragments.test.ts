// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { FragmentJoiner, decode, fromHex, toHex } from "../src/proto.ts";

// Golden vectors shared with firmware/core/src/proto.rs and PROTOCOL.md (fallback mode, decision 2).
const FALL_HEX = "010100d2496b94110000072cdb20ea97711600001eda";
const FALL_FIRST = "00010100d2496b94110000072cdb20ea97711600";
const FALL_SECOND = "01001eda";
const STATUS_HEX = "010564d2496b1e0f0000ffffff7fffffff7f00000c77";
const STATUS_FIRST = "00010564d2496b1e0f0000ffffff7fffffff7f00";
const STATUS_SECOND = "01000c77";

function joined(r: ReturnType<FragmentJoiner["feed"]>): string {
  assert.equal(r.kind, "bytes");
  return r.kind === "bytes" ? toHex(r.bytes) : "";
}

test("two fragments join into the golden packet", () => {
  const j = new FragmentJoiner();
  assert.deepEqual(j.feed(fromHex(FALL_FIRST)), { kind: "wait" });
  assert.equal(joined(j.feed(fromHex(FALL_SECOND))), FALL_HEX);
  assert.ok(decode(fromHex(FALL_HEX)).ok);
  assert.deepEqual(j.feed(fromHex(STATUS_FIRST)), { kind: "wait" });
  assert.equal(joined(j.feed(fromHex(STATUS_SECOND))), STATUS_HEX);
});

test("a whole packet passes through unchanged", () => {
  const j = new FragmentJoiner();
  assert.equal(joined(j.feed(fromHex(FALL_HEX))), FALL_HEX);
});

test("a second fragment without a first is an orphan", () => {
  const j = new FragmentJoiner();
  assert.deepEqual(j.feed(fromHex(FALL_SECOND)), { kind: "orphan" });
  // The same second fragment twice: the first one was used up.
  j.feed(fromHex(FALL_FIRST));
  joined(j.feed(fromHex(FALL_SECOND)));
  assert.deepEqual(j.feed(fromHex(FALL_SECOND)), { kind: "orphan" });
});

test("a repeated first fragment replaces the old one (the belt restarts the record)", () => {
  const j = new FragmentJoiner();
  j.feed(fromHex(STATUS_FIRST));
  j.feed(fromHex(FALL_FIRST));
  assert.equal(joined(j.feed(fromHex(FALL_SECOND))), FALL_HEX);
});

test("a whole packet drops a half-received one", () => {
  const j = new FragmentJoiner();
  j.feed(fromHex(STATUS_FIRST));
  assert.equal(joined(j.feed(fromHex(FALL_HEX))), FALL_HEX);
  assert.deepEqual(j.feed(fromHex(STATUS_SECOND)), { kind: "orphan" });
});

test("halves of two different packets are joined but fail the CRC here", () => {
  // If the app missed FALL's first fragment, STATUS_FIRST + FALL_SECOND are joined. For these
  // vectors the CRC rejects it; in general CRC-16 misses about 1 in 65536 such joins (found by
  // the AI review), so this relies on the belt always restarting a record from the first fragment.
  const j = new FragmentJoiner();
  j.feed(fromHex(STATUS_FIRST));
  const r = j.feed(fromHex(FALL_SECOND));
  assert.equal(r.kind, "bytes");
  if (r.kind === "bytes") assert.deepEqual(decode(r.bytes), { ok: false, error: "crc" });
});

test("other lengths and headers go to decode as they are and reset the joiner", () => {
  const j = new FragmentJoiner();
  j.feed(fromHex(FALL_FIRST));
  const odd = fromHex("02" + FALL_FIRST.slice(2)); // 20 bytes, not a fragment header
  assert.equal(joined(j.feed(odd)), toHex(odd));
  assert.deepEqual(decode(odd), { ok: false, error: "length" });
  assert.deepEqual(j.feed(fromHex(FALL_SECOND)), { kind: "orphan" });
  assert.equal(joined(j.feed(fromHex("0101"))), "0101");
});

test("reset forgets a half-received packet (new connection)", () => {
  const j = new FragmentJoiner();
  j.feed(fromHex(FALL_FIRST));
  j.reset();
  assert.deepEqual(j.feed(fromHex(FALL_SECOND)), { kind: "orphan" });
});

test("joined bytes do not share memory with the notification buffer", () => {
  const j = new FragmentJoiner();
  const first = fromHex(FALL_FIRST);
  j.feed(first);
  first.fill(0xaa); // Web Bluetooth may reuse the DataView buffer
  assert.equal(joined(j.feed(fromHex(FALL_SECOND))), FALL_HEX);
});
