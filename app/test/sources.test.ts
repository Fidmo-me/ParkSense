// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DataSources } from "../src/sources.ts";
import { MemoryStore } from "../src/store.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

function pkt(timestampS: number, valueA = 1): Packet {
  return { version: 1, type: PacketType.FOG_EVENT, timestampS, valueA, latE7: null, lonE7: null, valueB: 0 };
}

const times = async (s: { list(): Promise<{ packet: Packet }[]> }): Promise<number[]> =>
  (await s.list()).map((r) => r.packet.timestampS);

test("outside simulation the shown store is the real one", async () => {
  const real = new MemoryStore();
  const src = new DataSources(real);
  await src.addReal(pkt(100));
  assert.equal(src.simulating, false);
  assert.equal(src.shown, real);
  assert.deepEqual(await times(src.shown), [100]);
});

test("real packets that arrive during simulation are kept in the real store", async () => {
  const real = new MemoryStore();
  const src = new DataSources(real);
  src.startSimulation();
  await src.addReal(pkt(200));
  src.stopSimulation();
  assert.deepEqual(await times(real), [200]);
  assert.equal(src.shown, real);
});

test("real and synthetic packets never mix", async () => {
  const real = new MemoryStore();
  const src = new DataSources(real);
  const synthetic = src.startSimulation();
  await src.addSynthetic(pkt(300));
  await src.addReal(pkt(400));
  assert.equal(src.shown, synthetic);
  assert.deepEqual(await times(synthetic), [300]);
  assert.deepEqual(await times(real), [400]);
});

test("synthetic packets are dropped when no simulation runs", async () => {
  const real = new MemoryStore();
  const src = new DataSources(real);
  assert.equal(await src.addSynthetic(pkt(500)), false);
  src.startSimulation();
  src.stopSimulation();
  assert.equal(await src.addSynthetic(pkt(600)), false);
  assert.deepEqual(await times(real), []);
});

test("each simulation starts from an empty synthetic store", async () => {
  const src = new DataSources(new MemoryStore());
  src.startSimulation();
  await src.addSynthetic(pkt(700));
  src.stopSimulation();
  const second = src.startSimulation();
  assert.deepEqual(await times(second), []);
});

test("replacing the real store keeps simulation and later real packets apart", async () => {
  const first = new MemoryStore();
  const second = new MemoryStore();
  const src = new DataSources(first);
  src.setReal(second);
  await src.addReal(pkt(800));
  assert.deepEqual(await times(first), []);
  assert.deepEqual(await times(second), [800]);
  assert.equal(src.shown, second);
});
