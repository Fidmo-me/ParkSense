// AI-DRAFT: review and understand before use (rule A3.3).
// All numbers below are synthetic and hand-computed (see comments).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MSG_DISCUSS,
  MSG_INSUFFICIENT,
  MSG_NO_CHANGE,
  dailyAggregates,
  dayIndex,
  dayKey,
  weekOverWeek,
} from "../src/trends.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

// 2027-01-15 00:00:00 UTC (1800000000 is 2027-01-15 08:00:00 UTC).
const D0 = 1799971200;
const H = 3600;
const DAY = 86400;

function bal(ts: number, swayUm: number, score: number): Packet {
  return { version: 1, type: PacketType.BALANCE_RESULT, timestampS: ts, valueA: swayUm, latE7: null, lonE7: null, valueB: score };
}
function stp(ts: number, reactionMs: number, score: number): Packet {
  return { version: 1, type: PacketType.STEPS_RESULT, timestampS: ts, valueA: reactionMs, latE7: null, lonE7: null, valueB: score };
}

test("dayIndex / dayKey", () => {
  assert.equal(dayKey(dayIndex(D0)), "2027-01-15");
  assert.equal(dayKey(dayIndex(D0 + DAY - 1)), "2027-01-15");
  assert.equal(dayKey(dayIndex(D0 + DAY)), "2027-01-16");
  // UTC+3: 22:00 UTC is already the next local day.
  assert.equal(dayKey(dayIndex(D0 + 22 * H, 180)), "2027-01-16");
  assert.equal(dayKey(dayIndex(D0 + 22 * H, 0)), "2027-01-15");
});

test("dailyAggregates: hand-computed means", () => {
  const packets: Packet[] = [
    // day 15: balance sway (2000+3000)/2 = 2500, score (80+90)/2 = 85; steps reaction (900+1100+1000)/3 = 1000, score (70+60+80)/3 = 70
    bal(D0 + 8 * H, 2000, 80),
    bal(D0 + 18 * H, 3000, 90),
    stp(D0 + 9 * H, 900, 70),
    stp(D0 + 10 * H, 1100, 60),
    stp(D0 + 11 * H, 1000, 80),
    // day 16: balance only: 1500 / 95
    bal(D0 + DAY + 8 * H, 1500, 95),
    // ignored types
    { version: 1, type: PacketType.FALL_EVENT, timestampS: D0 + 12 * H, valueA: 4500, latE7: null, lonE7: null, valueB: 0 },
    { version: 1, type: PacketType.STATUS, timestampS: D0 + 12 * H, valueA: 3700, latE7: null, lonE7: null, valueB: 0 },
  ];
  const agg = dailyAggregates(packets);
  assert.equal(agg.length, 2);
  assert.deepEqual(agg[0], {
    day: "2027-01-15",
    dayIndex: dayIndex(D0),
    balanceCount: 2,
    swayRmsUm: 2500,
    balanceScore: 85,
    stepsCount: 3,
    reactionMs: 1000,
    stepsScore: 70,
  });
  assert.deepEqual(agg[1], {
    day: "2027-01-16",
    dayIndex: dayIndex(D0) + 1,
    balanceCount: 1,
    swayRmsUm: 1500,
    balanceScore: 95,
    stepsCount: 0,
    reactionMs: null,
    stepsScore: null,
  });
});

test("dailyAggregates: sorted ascending regardless of input order; empty input", () => {
  const agg = dailyAggregates([bal(D0 + 2 * DAY, 1, 1), bal(D0, 1, 1)]);
  assert.deepEqual(agg.map((a) => a.day), ["2027-01-15", "2027-01-17"]);
  assert.deepEqual(dailyAggregates([]), []);
});

test("dailyAggregates respects the time zone offset", () => {
  const p = [bal(D0 + 22 * H, 1000, 50)];
  assert.equal(dailyAggregates(p, 0)[0]?.day, "2027-01-15");
  assert.equal(dailyAggregates(p, 180)[0]?.day, "2027-01-16");
});

// Reference "today" = D0 + 20 days + 12 h. Current week = days 14..20, previous = days 7..13 (offsets from D0's day).
const TODAY0 = D0 + 20 * DAY;
const NOW = TODAY0 + 12 * H;

function weekPackets(): Packet[] {
  return [
    // previous week (days 7, 9, 12): sway 2000, 2200, 1800 -> mean 2000; score 90, 80, 85 -> mean 85
    bal(D0 + 7 * DAY + H, 2000, 90),
    bal(D0 + 9 * DAY + H, 2200, 80),
    bal(D0 + 12 * DAY + H, 1800, 85),
    // current week (days 14, 17, 20): sway 2500, 2600, 2400 -> mean 2500 (+25 %); score 85, 80, 75 -> mean 80 (-5.88 %)
    bal(D0 + 14 * DAY + H, 2500, 85),
    bal(D0 + 17 * DAY + H, 2600, 80),
    bal(D0 + 20 * DAY + H, 2400, 75),
    // reaction previous: 800, 900, 1000 -> 900; current: 880, 920, 900 -> 900 (0 %)
    stp(D0 + 8 * DAY + H, 800, 70),
    stp(D0 + 10 * DAY + H, 900, 70),
    stp(D0 + 13 * DAY + H, 1000, 70),
    stp(D0 + 15 * DAY + H, 880, 70),
    stp(D0 + 18 * DAY + H, 920, 70),
    stp(D0 + 19 * DAY + H, 900, 70),
  ];
}

test("weekOverWeek: sway +25 % is flagged, others are not (hand-computed)", () => {
  const r = weekOverWeek(weekPackets(), NOW);
  assert.equal(r.status, "changed");
  assert.equal(r.indicators.length, 4);
  const by = Object.fromEntries(r.indicators.map((i) => [i.key, i]));
  assert.equal(by.sway?.previousMean, 2000);
  assert.equal(by.sway?.currentMean, 2500);
  assert.equal(by.sway?.relativeChange, 0.25);
  assert.equal(by.sway?.flagged, true);
  assert.equal(by.balanceScore?.previousMean, 85);
  assert.equal(by.balanceScore?.currentMean, 80);
  assert.ok(Math.abs((by.balanceScore?.relativeChange as number) - -5 / 85) < 1e-12);
  assert.equal(by.balanceScore?.flagged, false);
  assert.equal(by.reaction?.previousMean, 900);
  assert.equal(by.reaction?.currentMean, 900);
  assert.equal(by.reaction?.relativeChange, 0);
  assert.equal(by.reaction?.flagged, false);
  assert.equal(by.stepsScore?.flagged, false);
});

test("weekOverWeek: message is neutral, contains numbers and the doctor suggestion", () => {
  const r = weekOverWeek(weekPackets(), NOW);
  assert.ok(r.message.includes("2000 → 2500 мкм (+25 %)"), r.message);
  assert.ok(r.message.includes("показатели изменились"), r.message);
  assert.ok(r.message.endsWith(MSG_DISCUSS));
  assert.ok(r.message.includes("обсудить динамику с врачом"));
  // Wording rule: no diagnostic or treatment vocabulary (lower-case check).
  const text = r.message.toLowerCase();
  for (const banned of ["ухудш", "диагноз:", "болезн", "лечени", "принять", "лекарств", "паркинсон", "прогресс"]) {
    assert.ok(!text.includes(banned), `banned word "${banned}" in: ${r.message}`);
  }
});

test("weekOverWeek: score drop beyond threshold is flagged (lower is the less favourable direction)", () => {
  // previous scores 80,80,80 -> 80; current 60,60,60 -> 60: -25 %
  const ps: Packet[] = [
    bal(D0 + 8 * DAY, 1000, 80), bal(D0 + 9 * DAY, 1000, 80), bal(D0 + 10 * DAY, 1000, 80),
    bal(D0 + 15 * DAY, 1000, 60), bal(D0 + 16 * DAY, 1000, 60), bal(D0 + 17 * DAY, 1000, 60),
  ];
  const r = weekOverWeek(ps, NOW);
  const score = r.indicators.find((i) => i.key === "balanceScore");
  const sway = r.indicators.find((i) => i.key === "sway");
  assert.equal(score?.relativeChange, -0.25);
  assert.equal(score?.flagged, true);
  assert.equal(sway?.flagged, false);
  assert.equal(r.status, "changed");
  assert.ok(r.message.includes("80 → 60 баллов (-25 %)"), r.message);
});

test("weekOverWeek: improvement (sway down, score up) is not flagged", () => {
  const ps: Packet[] = [
    bal(D0 + 8 * DAY, 2000, 50), bal(D0 + 9 * DAY, 2000, 50), bal(D0 + 10 * DAY, 2000, 50),
    bal(D0 + 15 * DAY, 1000, 90), bal(D0 + 16 * DAY, 1000, 90), bal(D0 + 17 * DAY, 1000, 90),
  ];
  const r = weekOverWeek(ps, NOW);
  assert.equal(r.status, "no_change");
  assert.equal(r.message, MSG_NO_CHANGE);
});

test("weekOverWeek: threshold boundary is inclusive (exactly +20 %)", () => {
  const ps: Packet[] = [
    bal(D0 + 8 * DAY, 1000, 50), bal(D0 + 9 * DAY, 1000, 50), bal(D0 + 10 * DAY, 1000, 50),
    bal(D0 + 15 * DAY, 1200, 50), bal(D0 + 16 * DAY, 1200, 50), bal(D0 + 17 * DAY, 1200, 50),
  ];
  assert.equal(weekOverWeek(ps, NOW).indicators.find((i) => i.key === "sway")?.flagged, true);
  assert.equal(weekOverWeek(ps, NOW, { threshold: 0.21 }).indicators.find((i) => i.key === "sway")?.flagged, false);
});

test("weekOverWeek: fewer than minCount measurements in a week -> insufficient data", () => {
  const ps: Packet[] = [
    bal(D0 + 8 * DAY, 1000, 50), bal(D0 + 9 * DAY, 1000, 50), // only 2 in previous week
    bal(D0 + 15 * DAY, 2000, 50), bal(D0 + 16 * DAY, 2000, 50), bal(D0 + 17 * DAY, 2000, 50),
  ];
  const r = weekOverWeek(ps, NOW);
  assert.equal(r.status, "insufficient_data");
  assert.equal(r.message, MSG_INSUFFICIENT);
  assert.deepEqual(r.indicators, []);
  assert.equal(weekOverWeek(ps, NOW, { minCount: 2 }).status, "changed");
});

test("weekOverWeek: week window edges (today-6 included, today-7 belongs to the previous week)", () => {
  // today index = T. Packets on day T-6 (current) and T-7 (previous) and T-13 (previous), T-14 (outside).
  const T0 = TODAY0; // midnight of "today"
  const ps: Packet[] = [
    bal(T0 - 14 * DAY + H, 9999, 50), // outside both windows
    bal(T0 - 13 * DAY + H, 1000, 50), bal(T0 - 10 * DAY + H, 1000, 50), bal(T0 - 7 * DAY + 23 * H, 1000, 50), // previous
    bal(T0 - 6 * DAY, 1500, 50), bal(T0 - 3 * DAY, 1500, 50), bal(T0 + 23 * H, 1500, 50), // current (+50 %)
    bal(T0 + DAY + H, 7777, 50), // future relative to now: ignored
  ];
  const r = weekOverWeek(ps, NOW);
  const sway = r.indicators.find((i) => i.key === "sway");
  assert.equal(sway?.previousMean, 1000);
  assert.equal(sway?.currentMean, 1500);
  assert.equal(sway?.previousCount, 3);
  assert.equal(sway?.currentCount, 3);
});

test("weekOverWeek: previous mean 0 gives null relative change and no flag", () => {
  const ps: Packet[] = [
    bal(D0 + 8 * DAY, 0, 0), bal(D0 + 9 * DAY, 0, 0), bal(D0 + 10 * DAY, 0, 0),
    bal(D0 + 15 * DAY, 100, 10), bal(D0 + 16 * DAY, 100, 10), bal(D0 + 17 * DAY, 100, 10),
  ];
  const r = weekOverWeek(ps, NOW);
  assert.equal(r.indicators.find((i) => i.key === "sway")?.relativeChange, null);
  assert.equal(r.status, "no_change");
});
