// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { MemoryStore } from "../src/store.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

function pkt(type: Packet["type"], timestampS: number, valueA = 1, valueB = 0): Packet {
  return { version: 1, type, timestampS, valueA, latE7: null, lonE7: null, valueB };
}

test("add returns true for new and false for identical duplicate", async () => {
  const s = new MemoryStore();
  assert.equal(await s.add(pkt(PacketType.BALANCE_RESULT, 100)), true);
  assert.equal(await s.add(pkt(PacketType.BALANCE_RESULT, 100)), false);
  assert.equal((await s.list()).length, 1);
});

test("same timestamp but different value is not a duplicate", async () => {
  const s = new MemoryStore();
  await s.add(pkt(PacketType.BALANCE_RESULT, 100, 1));
  assert.equal(await s.add(pkt(PacketType.BALANCE_RESULT, 100, 2)), true);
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
  await s.add(pkt(PacketType.BALANCE_RESULT, 200));
  await s.add(pkt(PacketType.STEPS_RESULT, 300));
  assert.equal((await s.list({ types: [PacketType.FALL_EVENT, PacketType.STEPS_RESULT] })).length, 2);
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
