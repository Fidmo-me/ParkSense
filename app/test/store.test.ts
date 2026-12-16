// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { MemoryStore, newestFirst } from "../src/store.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

function pkt(type: Packet["type"], timestampS: number, valueA = 1, valueB = 0): Packet {
  return { version: 1, type, timestampS, valueA, latE7: null, lonE7: null, valueB };
}

test("add returns true for new and false for identical duplicate", async () => {
  const s = new MemoryStore();
  assert.equal(await s.add(pkt(PacketType.FOG_EVENT, 100)), true);
  assert.equal(await s.add(pkt(PacketType.FOG_EVENT, 100)), false);
  assert.equal((await s.list()).length, 1);
});

test("same timestamp but different value is not a duplicate", async () => {
  const s = new MemoryStore();
  await s.add(pkt(PacketType.FOG_EVENT, 100, 1));
  assert.equal(await s.add(pkt(PacketType.FOG_EVENT, 100, 2)), true);
});

test("list is sorted by timestamp ascending regardless of insertion order", async () => {
  const s = new MemoryStore();
  await s.add(pkt(PacketType.STATUS, 300));
  await s.add(pkt(PacketType.STATUS, 100));
  await s.add(pkt(PacketType.STATUS, 200));
  assert.deepEqual((await s.list()).map((r) => r.packet.timestampS), [100, 200, 300]);
});

test("list filters by type and by [fromS, toS)", async () => {
  const s = new MemoryStore();
  await s.add(pkt(PacketType.FALL_EVENT, 100));
  await s.add(pkt(PacketType.FOG_EVENT, 200));
  await s.add(pkt(PacketType.STATUS, 300));
  assert.equal((await s.list({ types: [PacketType.FALL_EVENT, PacketType.STATUS] })).length, 2);
  assert.deepEqual((await s.list({ fromS: 200, toS: 300 })).map((r) => r.packet.timestampS), [200]);
});

test("stored data is isolated from caller mutation", async () => {
  const s = new MemoryStore();
  const p = pkt(PacketType.STATUS, 100, 3700);
  await s.add(p);
  p.valueA = 0;
  const [r] = await s.list();
  assert.equal(r?.packet.valueA, 3700);
  (r as { packet: Packet }).packet.valueA = 1;
  assert.equal((await s.list())[0]?.packet.valueA, 3700);
});

test("clear empties the store", async () => {
  const s = new MemoryStore();
  await s.add(pkt(PacketType.STATUS, 100));
  await s.clear();
  assert.deepEqual(await s.list(), []);
});

test("newestFirst: an event without a time is placed by its receive time", async () => {
  const T = 1800000000;
  const s = new MemoryStore();
  await s.add(pkt(PacketType.FALL_EVENT, T), T + 1);
  await s.add(pkt(PacketType.FALL_EVENT, 125), T + 50);
  await s.add(pkt(PacketType.FALL_EVENT, T + 100), T + 101);
  const times = (limit: number, rs: Awaited<ReturnType<typeof s.list>>) => newestFirst(rs, limit).map((r) => r.packet.timestampS);
  const all = await s.list();
  assert.deepEqual(times(10, all), [T + 100, 125, T]);
  // so the log limit does not push it out first
  assert.deepEqual(times(2, all), [T + 100, 125]);
});

test("newestFirst: events without a time received together keep the belt's order", async () => {
  const T = 1800000000;
  const s = new MemoryStore();
  for (const uptime of [300, 125, 1000]) await s.add(pkt(PacketType.FOG_EVENT, uptime), T);
  assert.deepEqual(newestFirst(await s.list(), 10).map((r) => r.packet.timestampS), [1000, 300, 125]);
});

test("two equal falls without a time are both kept when their uptime differs", async () => {
  const s = new MemoryStore();
  assert.equal(await s.add(pkt(PacketType.FALL_EVENT, 125, 4500)), true);
  assert.equal(await s.add(pkt(PacketType.FALL_EVENT, 900, 4500)), true);
  assert.equal((await s.list()).length, 2);
});
