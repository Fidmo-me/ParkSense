// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { escapeXml, lineChartSvg } from "../src/chart.ts";
import { formatCoords, packetDetails, packetTitle } from "../src/format.ts";
import { PacketType } from "../src/proto.ts";

test("escapeXml escapes markup characters", () => {
  assert.equal(escapeXml(`<a href="x">&'</a>`), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
});

test("lineChartSvg: empty data shows 'нет данных'", () => {
  const svg = lineChartSvg({ title: "T", unit: "u", points: [] });
  assert.ok(svg.includes("нет данных"));
  assert.ok(!svg.includes("<polyline"));
});

test("lineChartSvg: title is escaped (no markup injection)", () => {
  const svg = lineChartSvg({ title: "<script>", unit: "u", points: [{ label: "a", value: 1 }] });
  assert.ok(!svg.includes("<script>"));
  assert.ok(svg.includes("&lt;script&gt;"));
});

test("lineChartSvg: maps min/max to bottom/top; 2 points give one polyline", () => {
  // width 100, height 100, pad l=44 r=8 t=22 b=22 -> x from 44 to 92, y from 22 (max) to 78 (min)
  const svg = lineChartSvg({ title: "T", unit: "u", width: 100, height: 100, points: [{ label: "a", value: 10 }, { label: "b", value: 20 }] });
  assert.ok(svg.includes('points="44,78 92,22"'), svg);
});

test("lineChartSvg: null breaks the line, a single point is a circle", () => {
  const svg = lineChartSvg({
    title: "T", unit: "u",
    points: [{ label: "a", value: 1 }, { label: "b", value: 2 }, { label: "c", value: null }, { label: "d", value: 3 }],
  });
  assert.equal((svg.match(/<polyline/g) ?? []).length, 1);
  assert.equal((svg.match(/<circle/g) ?? []).length, 1);
});

test("format: coordinates and texts", () => {
  assert.equal(formatCoords(null, null), "координаты неизвестны");
  assert.equal(formatCoords(551234567, 376543210), "55.12346, 37.65432");
  assert.equal(packetTitle(PacketType.FALL_EVENT), "Событие: падение");
  assert.equal(packetTitle(99), "Неизвестный тип");
  const d = packetDetails({ version: 1, type: PacketType.STATUS, timestampS: 0, valueA: 3870, latE7: null, lonE7: null, valueB: 0 });
  assert.equal(d, "заряд: 3.87 В, флаги: 0x0");
  const f = packetDetails({ version: 1, type: PacketType.FALL_EVENT, timestampS: 0, valueA: 4500, latE7: null, lonE7: null, valueB: 1 });
  assert.equal(f, "длительность 4.5 с, отменено пользователем, координаты неизвестны");
});

test("formatCoords: values that round to zero have no minus sign", () => {
  assert.equal(formatCoords(-1, 0), "0.00000, 0.00000");
  assert.equal(formatCoords(-49, -49), "0.00000, 0.00000");
  // real negative coordinates keep their sign
  assert.equal(formatCoords(-551234567, -376543210), "-55.12346, -37.65432");
});
