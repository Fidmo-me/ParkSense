// AI-DRAFT: review and understand before use (rule A3.3). Tests use synthetic data only.
import { test, mock } from "node:test";
import assert from "node:assert/strict";
import { SYNTHETIC_LABEL, makeRng, simulateHistory, simulateHistoryBytes, startLiveSimulation } from "../src/simulator.ts";
import { PACKET_LEN, PacketType, decode } from "../src/proto.ts";
import { dailyAggregates, weekOverWeek } from "../src/trends.ts";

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
      assert.ok(r.packet.timestampS <= END && r.packet.timestampS > END - 21 * 86400);
      prev = r.packet.timestampS;
    }
  }
});

test("history has one balance and one steps result per day; scores in 0..100", () => {
  const h = simulateHistory({ endS: END, days: 14 });
  assert.equal(h.filter((p) => p.type === PacketType.BALANCE_RESULT).length, 14);
  assert.equal(h.filter((p) => p.type === PacketType.STEPS_RESULT).length, 14);
  for (const p of h) {
    if (p.type === PacketType.BALANCE_RESULT || p.type === PacketType.STEPS_RESULT) {
      assert.ok(p.valueB >= 0 && p.valueB <= 100);
      assert.ok(p.valueA > 0);
    }
  }
  assert.equal(dailyAggregates(h).length, 14);
});

test("drift option makes the last week differ enough for the week-over-week rule", () => {
  // Checked for the default seed only (about 1.3 % of 300 tried seeds give a different status because of noise,
  // and UTC-midnight windows not being aligned to the simulator days). Values +30 % sway / +25 % reaction vs a 0.2 threshold.
  const drift = weekOverWeek(simulateHistory({ endS: END, drift: true }), END - 1);
  assert.equal(drift.status, "changed");
  const calm = weekOverWeek(simulateHistory({ endS: END, drift: false }), END - 1);
  assert.equal(calm.status, "no_change");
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
