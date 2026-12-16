// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { dailyEvents, dayIndex, dayKey } from "../src/trends.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

const DAY = 86400;
// 2027-01-15T00:00:00Z = day 20833 (1800000000 = 20833 * 86400 + 28800, hand-checked).
const D0 = 20833 * DAY;

function pkt(type: Packet["type"], timestampS: number, valueA = 0, valueB = 0): Packet {
  return { version: 1, type, timestampS, valueA, latE7: null, lonE7: null, valueB };
}

test("dayIndex and dayKey: UTC and a positive offset", () => {
  assert.equal(dayIndex(D0), 20833);
  assert.equal(dayKey(20833), "2027-01-15");
  // 23:30 UTC is already the next local day at UTC+5 (Astana).
  assert.equal(dayIndex(D0 + 23.5 * 3600, 300), 20834);
  assert.equal(dayIndex(D0 + 23.5 * 3600, 0), 20833);
});

test("dailyEvents: empty input gives no days", () => {
  assert.deepEqual(dailyEvents([]), []);
});

test("dailyEvents: counts falls (with cancelled) and FOG episodes and duration per day", () => {
  const days = dailyEvents([
    pkt(PacketType.FALL_EVENT, D0 + 100, 4000, 1),
    pkt(PacketType.FALL_EVENT, D0 + 200, 4000, 0),
    pkt(PacketType.FOG_EVENT, D0 + 300, 2500),
    pkt(PacketType.FOG_EVENT, D0 + 400, 1500),
  ]);
  assert.deepEqual(days, [
    { day: "2027-01-15", dayIndex: 20833, falls: 2, fallsCancelled: 1, fogEpisodes: 2, fogTotalS: 4 },
  ]);
});

test("dailyEvents: days between first and last packet are zero-filled; STATUS extends the range", () => {
  const days = dailyEvents([
    pkt(PacketType.FOG_EVENT, D0 + 10, 1000),
    pkt(PacketType.STATUS, D0 + 3 * DAY + 10, 3800),
  ]);
  assert.deepEqual(
    days.map((d) => [d.day, d.fogEpisodes, d.falls]),
    [
      ["2027-01-15", 1, 0],
      ["2027-01-16", 0, 0],
      ["2027-01-17", 0, 0],
      ["2027-01-18", 0, 0],
    ],
  );
});

test("dailyEvents: order of input does not matter", () => {
  const a = pkt(PacketType.FOG_EVENT, D0 + DAY, 1000);
  const b = pkt(PacketType.FALL_EVENT, D0, 3000);
  assert.deepEqual(dailyEvents([a, b]), dailyEvents([b, a]));
});

test("dailyEvents: time zone offset moves an event to the next local day", () => {
  const late = pkt(PacketType.FOG_EVENT, D0 + 23.5 * 3600, 1000);
  assert.equal(dailyEvents([late], 0)[0]?.day, "2027-01-15");
  assert.equal(dailyEvents([late], 300)[0]?.day, "2027-01-16");
});

test("dailyEvents: a packet with a wrong clock cannot create thousands of days", () => {
  // 2026-01-01 passes as a real time but is 379 days before D0
  const days = dailyEvents([pkt(PacketType.STATUS, 1767225600, 3800), pkt(PacketType.FOG_EVENT, D0, 1000)], 0, 90);
  assert.equal(days.length, 90);
  assert.equal(days.at(-1)?.day, "2027-01-15");
  assert.equal(days.at(-1)?.fogEpisodes, 1);
});

test("dailyEvents: events without a time belong to no day", () => {
  const timed = pkt(PacketType.FOG_EVENT, D0, 1000);
  assert.deepEqual(dailyEvents([pkt(PacketType.FALL_EVENT, 125, 4000), pkt(PacketType.STATUS, 0, 3800), timed]), dailyEvents([timed]));
  assert.deepEqual(dailyEvents([pkt(PacketType.FALL_EVENT, 125, 4000)]), []);
});

test("dailyEvents: a fall cancelled after the alarm also counts as cancelled", () => {
  const days = dailyEvents([0, 1, 2].map((valueB) => pkt(PacketType.FALL_EVENT, D0 + valueB, 4000, valueB)));
  assert.equal(days[0]?.falls, 3);
  assert.equal(days[0]?.fallsCancelled, 2);
});
