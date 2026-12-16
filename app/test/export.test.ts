// AI-DRAFT: review and understand before use (rule A3.3).
import { test } from "node:test";
import assert from "node:assert/strict";
import { CSV_HEADER, csvEscape, csvLine, toCsv } from "../src/export.ts";
import { PacketType, decode, fromHex } from "../src/proto.ts";
import type { Packet } from "../src/proto.ts";

test("csvEscape: plain strings and numbers are unchanged", () => {
  assert.equal(csvEscape("abc"), "abc");
  assert.equal(csvEscape(42), "42");
  assert.equal(csvEscape(-3.5), "-3.5");
  assert.equal(csvEscape(null), "");
  assert.equal(csvEscape(Number.NaN), "");
});

test("csvEscape: comma, quote and newlines are quoted, quotes doubled", () => {
  assert.equal(csvEscape("a,b"), '"a,b"');
  assert.equal(csvEscape('say "hi"'), '"say ""hi"""');
  assert.equal(csvEscape("line1\nline2"), '"line1\nline2"');
  assert.equal(csvEscape("a\r\nb"), '"a\r\nb"');
  assert.equal(csvEscape('""'), '""""""');
});

test("csvEscape: spreadsheet formula injection guard for text, not for numbers", () => {
  assert.equal(csvEscape("=SUM(A1)"), "'=SUM(A1)");
  assert.equal(csvEscape("+1"), "'+1");
  assert.equal(csvEscape("-1+2"), "'-1+2");
  assert.equal(csvEscape("-1,5"), "\"'-1,5\"");
  assert.equal(csvEscape("-12.3456789"), "-12.3456789"); // plain decimal string is not a formula
  assert.equal(csvEscape("@cmd"), "'@cmd");
  assert.equal(csvEscape('=HYPERLINK("x","y")'), '"\'=HYPERLINK(""x"",""y"")"');
  assert.equal(csvEscape(-1), "-1");
});

test("csvLine joins with commas", () => {
  assert.equal(csvLine(["a", 1, null, "b,c"]), 'a,1,,"b,c"');
});

test("toCsv: header, CRLF, trailing CRLF; empty input gives header only", () => {
  const header = CSV_HEADER.join(",");
  assert.equal(toCsv([]), header + "\r\n");
});

test("toCsv: golden FALL and STATUS vectors produce exact rows", () => {
  const fall = decode(fromHex("010100d2496b94110000072cdb20ea97711600001eda"));
  const status = decode(fromHex("010564d2496b1e0f0000ffffff7fffffff7f00000c77"));
  assert.ok(fall.ok && status.ok);
  const csv = toCsv([(fall as { packet: Packet }).packet, (status as { packet: Packet }).packet]);
  const lines = csv.split("\r\n");
  assert.equal(lines.length, 4); // header, 2 rows, empty after trailing CRLF
  // 1800000000 = 2027-01-15T08:00:00Z (hand-checked: 20833 days * 86400 + 28800)
  assert.equal(
    lines[1],
    "2027-01-15T08:00:00.000Z,1800000000,FALL_EVENT,4500,0,,,55.1234567,37.6543210",
  );
  assert.equal(lines[2], "2027-01-15T08:01:40.000Z,1800000100,STATUS,,,3870,0,,");
  assert.equal(lines[3], "");
});

test("toCsv: FOG and STATUS columns, negative coordinates", () => {
  const fog: Packet = { version: 1, type: PacketType.FOG_EVENT, timestampS: 1800000000, valueA: 950, latE7: null, lonE7: null, valueB: 1 };
  const status: Packet = { version: 1, type: PacketType.STATUS, timestampS: 1800000001, valueA: 3900, latE7: -123456789, lonE7: -5, valueB: 3 };
  const lines = toCsv([fog, status]).split("\r\n");
  assert.equal(lines[1], "2027-01-15T08:00:00.000Z,1800000000,FOG_EVENT,950,1,,,,");
  assert.equal(lines[2], "2027-01-15T08:00:01.000Z,1800000001,STATUS,,,3900,3,-12.3456789,-0.0000005");
});

test("toCsv: an unknown time gives an empty date, the raw value and the cancel code stay", () => {
  const fall: Packet = { version: 1, type: PacketType.FALL_EVENT, timestampS: 125, valueA: 4500, latE7: null, lonE7: null, valueB: 2 };
  assert.equal(toCsv([fall]).split("\r\n")[1], ",125,FALL_EVENT,4500,2,,,,");
});
