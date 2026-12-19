// AI-DRAFT: review and understand before use (rule A3.3). Tests use synthetic data only.
import { test, mock } from "node:test";
import assert from "node:assert/strict";
import { SYNTHETIC_LABEL, makeRng, simulateHistory, simulateHistoryBytes, startLiveSimulation } from "../src/simulator.ts";
import { PACKET_LEN, PacketType, decode, hasTime } from "../src/proto.ts";
import { dailyEvents } from "../src/trends.ts";

const END = 1800000000;

test("label says the data is synthetic", () => {
  assert.ok(SYNTHETIC_LABEL.includes("СИНТЕТИЧЕСКИЕ"));
});

test("PRNG is deterministic and within [0, 1)", () => {
  const a = makeRng(5), b = makeRng(5);
  for (let i = 0; i < 100; i++) {
    const x = a();
    assert.equal(x, b());
    assert.ok(x >= 0 && x < 1);
  }
  assert.notEqual(makeRng(1)(), makeRng(2)());
});

test("history is deterministic, chronological and all bytes decode with a valid CRC", () => {
  const h1 = simulateHistoryBytes({ endS: END, seed: 3 });
  const h2 = simulateHistoryBytes({ endS: END, seed: 3 });
  assert.deepEqual(h1, h2);
  let prev = 0;
  for (const bytes of h1) {
    assert.equal(bytes.length, PACKET_LEN);
    const r = decode(bytes);
    assert.ok(r.ok);
    if (r.ok) {
      assert.ok(r.packet.timestampS >= prev);
      if (hasTime(r.packet)) assert.ok(r.packet.timestampS <= END && r.packet.timestampS > END - 21 * 86400);
      prev = r.packet.timestampS;
    }
  }
});

test("history has one STATUS per day, only belt packet types, positive FOG durations", () => {
  const h = simulateHistory({ endS: END, days: 14 });
  assert.equal(h.filter((p) => p.type === PacketType.STATUS).length, 14);
  for (const p of h) {
    assert.ok([PacketType.FALL_EVENT, PacketType.FOG_EVENT, PacketType.STATUS].includes(p.type));
    if (p.type === PacketType.FOG_EVENT) assert.ok(p.valueA > 0);
  }
  // 14 simulator days do not align with UTC midnights, so they touch 14 or 15 calendar days.
  const days = dailyEvents(h).length;
  assert.ok(days === 14 || days === 15, `got ${days} days`);
});

test("live simulation emits decodable packets on a timer and can be stopped", () => {
  mock.timers.enable({ apis: ["setInterval"] });
  try {
    const got: Uint8Array[] = [];
    const stop = startLiveSimulation((b) => got.push(b), { intervalMs: 1000, nowS: () => END });
    mock.timers.tick(5000);
    assert.equal(got.length, 5);
    for (const b of got) assert.ok(decode(b).ok);
    stop();
    mock.timers.tick(5000);
    assert.equal(got.length, 5);
  } finally {
    mock.timers.reset();
  }
});

test("history shows the unusual cases: events without a time and every cancel value", () => {
  const h = simulateHistory({ endS: END });
  const untimed = h.filter((p) => !hasTime(p));
  assert.deepEqual(untimed.map((p) => p.type), [PacketType.FALL_EVENT, PacketType.FOG_EVENT]);
  for (const p of untimed) assert.equal(p.latE7, null); // a GPS fix would also have given the time
  const cancels = new Set(h.filter((p) => p.type === PacketType.FALL_EVENT).map((p) => p.valueB));
  assert.deepEqual([...cancels].sort(), [0, 1, 2, 3]);
  for (const p of h.filter((p) => p.type === PacketType.FALL_EVENT && p.valueB === 3)) assert.equal(p.latE7, null);
});
