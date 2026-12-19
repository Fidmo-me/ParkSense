// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { chartFigure, escapeXml, lineChartSvg } from "../src/chart.ts";
import { formatCoords, packetDetails, packetTitle, recordTime, untimedNote } from "../src/format.ts";
import { PacketType } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

test("escapeXml escapes markup characters", () => {
  assert.equal(escapeXml(`<a href="x">&'</a>`), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
});

test("lineChartSvg: empty data shows 'нет данных'", () => {
  const svg = lineChartSvg({ title: "T", unit: "u", points: [] });
  assert.ok(svg.includes("нет данных"));
  assert.ok(!svg.includes("<polyline"));
});

test("chartFigure: title is escaped (no markup injection)", () => {
  const html = chartFigure({ title: "<script>", unit: "u", points: [{ label: "a", value: 1 }] });
  assert.ok(!html.includes("<script>"));
  assert.ok(html.includes("&lt;script&gt;"));
});

test("chartFigure: the title is a caption that can wrap, not SVG text that gets cut off", () => {
  const spec = { title: "A long title", unit: "u", points: [{ label: "a", value: 1 }] };
  assert.ok(chartFigure(spec).startsWith("<figure><figcaption>A long title, u</figcaption><svg "));
  assert.ok(!lineChartSvg(spec).includes(">A long title"));
});

/** The two numbers on the value axis, top first. */
function axisRange(values: number[]): string[] {
  const svg = lineChartSvg({ title: "T", unit: "u", points: values.map((value) => ({ label: "a", value })) });
  return [...svg.matchAll(/text-anchor="end" fill="currentColor">(-?[\d.]+)</g)].map((m) => m[1]!);
}

test("lineChartSvg: equal values get an axis that does not go below zero", () => {
  assert.deepEqual(axisRange([0, 0, 0]), ["1", "0"]);
  assert.deepEqual(axisRange([0.5]), ["1.5", "0"]); // half a second of freezing
  assert.deepEqual(axisRange([3, 3]), ["4", "2"]);
  assert.deepEqual(axisRange([-5, -5]), ["-4", "-6"]); // negative data keeps its range
});

test("lineChartSvg: all zeros are drawn on the bottom line", () => {
  const svg = lineChartSvg({ title: "T", unit: "u", width: 100, height: 100, points: [{ label: "a", value: 0 }, { label: "b", value: 0 }] });
  assert.ok(svg.includes('points="44,78 92,78"'), svg);
});

test("lineChartSvg: maps min/max to bottom/top; 2 points give one polyline", () => {
  // width 100, height 100, pad l=44 r=8 t=8 b=22 -> x from 44 to 92, y from 8 (max) to 78 (min)
  const svg = lineChartSvg({ title: "T", unit: "u", width: 100, height: 100, points: [{ label: "a", value: 10 }, { label: "b", value: 20 }] });
  assert.ok(svg.includes('points="44,78 92,8"'), svg);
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
  assert.equal(d, "заряд: 3.87 В, сеть: есть");
  const status = (valueB: number) =>
    packetDetails({ version: 1, type: PacketType.STATUS, timestampS: 0, valueA: 3870, latE7: null, lonE7: null, valueB });
  assert.equal(status(1), "заряд: 3.87 В, сеть: нет регистрации");
  assert.equal(status(2), "заряд: 3.87 В, сеть: неизвестно");
  assert.equal(status(0x10), "заряд: 3.87 В, сеть: есть, другие флаги: 0x10");
});

const T0 = 1800000000;

function event(type: Packet["type"], valueB: number, timestampS = T0): Packet {
  return { version: 1, type, timestampS, valueA: 4500, latE7: null, lonE7: null, valueB };
}

test("packetDetails: a fall says what happened with the alarm", () => {
  const tail = "Длительность 4.5 с, координаты неизвестны";
  assert.equal(packetDetails(event(PacketType.FALL_EVENT, 0)), `Помощь вызвана. ${tail}`);
  assert.equal(packetDetails(event(PacketType.FALL_EVENT, 1)), `Отменено вовремя: никому не отправлено. ${tail}`);
  assert.equal(
    packetDetails(event(PacketType.FALL_EVENT, 3)),
    `Исход неизвестен: пояс перезапустился во время тревоги, SMS родным могла уйти. ${tail}`,
  );
  assert.equal(packetDetails(event(PacketType.FALL_EVENT, 2)), `Отменено после тревоги: родным ушло «тревога отменена». ${tail}`);
});

test("packetDetails: an undefined cancel value is not shown as a known outcome", () => {
  assert.equal(packetDetails(event(PacketType.FALL_EVENT, 4)), "Неизвестная отметка об отмене (4). Длительность 4.5 с, координаты неизвестны");
});

test("packetDetails: freezing has no alarm, so nothing is said about help or cancelling", () => {
  assert.equal(packetDetails(event(PacketType.FOG_EVENT, 0)), "Длительность 4.5 с, координаты неизвестны");
});

test("recordTime: a known time is shown, an unknown one says so and gives the receive time", () => {
  const fmt = (s: number): string => `<${s}>`;
  const rec = (timestampS: number, receivedAtS: number) => ({ id: "x", packet: event(PacketType.FALL_EVENT, 0, timestampS), receivedAtS });
  assert.equal(recordTime(rec(T0, T0 + 9), fmt), `<${T0}>`);
  assert.equal(recordTime(rec(125, T0 + 9), fmt), `Время неизвестно (получено <${T0 + 9}>)`);
  assert.equal(recordTime(rec(125, 0), fmt), "Время неизвестно"); // receive time not recorded
});

test("untimedNote: counts falls and freezing without a time, ignores STATUS and timed events", () => {
  const fall = event(PacketType.FALL_EVENT, 0, 125);
  const fog = event(PacketType.FOG_EVENT, 0, 300);
  assert.equal(untimedNote([]), "");
  assert.equal(untimedNote([event(PacketType.FALL_EVENT, 0), event(PacketType.STATUS, 0, 5)]), "");
  assert.equal(untimedNote([fall]), "Ещё 1 событие без времени, на графиках его нет (падений: 1, застываний: 0)");
  assert.equal(untimedNote([fall, fog, fog]), "Ещё 3 события без времени, на графиках их нет (падений: 1, застываний: 2)");
});

test("untimedNote: Russian plural forms", () => {
  const note = (n: number): string => untimedNote(Array.from({ length: n }, () => event(PacketType.FALL_EVENT, 0, 125)));
  for (const [n, word] of [[4, "события"], [5, "событий"], [11, "событий"], [12, "событий"], [21, "событие"], [22, "события"], [111, "событий"]] as const) {
    assert.ok(note(n).startsWith(`Ещё ${n} ${word} без времени`), note(n));
  }
});

test("formatCoords: values that round to zero have no minus sign", () => {
  assert.equal(formatCoords(-1, 0), "0.00000, 0.00000");
  assert.equal(formatCoords(-49, -49), "0.00000, 0.00000");
  // real negative coordinates keep their sign
  assert.equal(formatCoords(-551234567, -376543210), "-55.12346, -37.65432");
});
