// AI-DRAFT: review and understand before use (rule A3.3).
//
// CSV export of received packets. RFC 4180 style: comma separator, CRLF line ends, fields quoted
// when they contain comma, quote, CR or LF; quotes doubled.
// Additionally, text cells starting with = + - @ TAB or CR get a leading apostrophe
// (spreadsheet formula-injection guard, OWASP "CSV injection"). Numbers are never altered, and neither
// are strings that are plain decimal numbers such as "-12.3456789" (used for coordinates).
//
// TODO(PDF): PDF export is NOT implemented. Without third-party dependencies the options are
//   (a) window.print() on a print-styled report page (user picks "Save as PDF") - simplest;
//   (b) a hand-written minimal PDF writer (text + lines only) - doable but needs review;
//   (c) a library (e.g. pdf-lib / jsPDF) - needs npm, which is not allowed in this skeleton.
//   The team must pick one and decide what the doctor-facing report should contain.
import type { Packet } from "./proto.ts";
import { PacketType } from "./proto.ts";

export type Cell = string | number | null;

export function csvEscape(cell: Cell): string {
  if (cell === null) return "";
  if (typeof cell === "number") return Number.isFinite(cell) ? String(cell) : "";
  let s = cell;
  if (/^[=+\-@\t\r]/.test(s) && !/^-?\d+(\.\d+)?$/.test(s)) s = "'" + s;
  if (/[",\r\n]/.test(s)) s = '"' + s.replace(/"/g, '""') + '"';
  return s;
}

export function csvLine(cells: readonly Cell[]): string {
  return cells.map(csvEscape).join(",");
}

export const CSV_HEADER = [
  "timestamp_utc",
  "timestamp_s",
  "type",
  "duration_ms",
  "cancelled",
  "sway_rms_um",
  "mean_reaction_ms",
  "score",
  "battery_mv",
  "status_flags",
  "lat_deg",
  "lon_deg",
] as const;

const TYPE_NAMES: Record<number, string> = {
  [PacketType.FALL_EVENT]: "FALL_EVENT",
  [PacketType.FOG_EVENT]: "FOG_EVENT",
  [PacketType.BALANCE_RESULT]: "BALANCE_RESULT",
  [PacketType.STEPS_RESULT]: "STEPS_RESULT",
  [PacketType.STATUS]: "STATUS",
};

export function typeName(type: number): string {
  return TYPE_NAMES[type] ?? `UNKNOWN_${type}`;
}

function deg(e7: number | null): string | null {
  return e7 === null ? null : (e7 / 1e7).toFixed(7);
}

export function packetToRow(p: Packet): Cell[] {
  const isEvent = p.type === PacketType.FALL_EVENT || p.type === PacketType.FOG_EVENT;
  const isResult = p.type === PacketType.BALANCE_RESULT || p.type === PacketType.STEPS_RESULT;
  return [
    new Date(p.timestampS * 1000).toISOString(),
    p.timestampS,
    typeName(p.type),
    isEvent ? p.valueA : null,
    isEvent ? p.valueB : null,
    p.type === PacketType.BALANCE_RESULT ? p.valueA : null,
    p.type === PacketType.STEPS_RESULT ? p.valueA : null,
    isResult ? p.valueB : null,
    p.type === PacketType.STATUS ? p.valueA : null,
    p.type === PacketType.STATUS ? p.valueB : null,
    deg(p.latE7),
    deg(p.lonE7),
  ];
}

/** Packets in the given order -> CSV text (header + one line per packet, CRLF, trailing CRLF). */
export function toCsv(packets: readonly Packet[]): string {
  const lines = [csvLine(CSV_HEADER), ...packets.map((p) => csvLine(packetToRow(p)))];
  return lines.join("\r\n") + "\r\n";
}
