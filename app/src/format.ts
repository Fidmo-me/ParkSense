// AI-DRAFT: review and understand before use (rule A3.3).
// Pure text formatting for the UI (Russian). Time formatting is left to the UI because it depends on the locale/time zone.
import type { Packet } from "./proto.ts";
import { FallCancel, PacketType, hasTime } from "./proto.ts";
import type { StoredRecord } from "./store.ts";

// Degrees with 5 decimals. A tiny negative value rounds to "-0.00000"; show it without the sign.
function degrees(e7: number): string {
  const text = (e7 / 1e7).toFixed(5);
  return Number(text) === 0 ? "0.00000" : text;
}

export function formatCoords(latE7: number | null, lonE7: number | null): string {
  if (latE7 === null || lonE7 === null) return "координаты неизвестны";
  return `${degrees(latE7)}, ${degrees(lonE7)}`;
}

export function packetTitle(type: number): string {
  switch (type) {
    case PacketType.FALL_EVENT: return "Событие: падение";
    case PacketType.FOG_EVENT: return "Событие: застывание";
    case PacketType.STATUS: return "Состояние устройства";
    default: return "Неизвестный тип";
  }
}

// What the belt did, not what was delivered: the page explains that next to the log.
function fallOutcome(valueB: number): string {
  switch (valueB) {
    case FallCancel.NOT_CANCELLED: return "Помощь вызвана";
    case FallCancel.IN_TIME: return "Отменено вовремя: никому не отправлено";
    case FallCancel.AFTER_ALARM: return "Отменено после тревоги: родным ушло «тревога отменена»";
    case FallCancel.UNKNOWN: return "Исход неизвестен: пояс перезапустился во время тревоги, SMS родным могла уйти";
    default: return `Неизвестная отметка об отмене (${valueB})`;
  }
}

function durationAndPlace(p: Packet): string {
  return `Длительность ${(p.valueA / 1000).toFixed(1)} с, ${formatCoords(p.latE7, p.lonE7)}`;
}

/** Network bits of STATUS value_b (decision 44): bit 0 "not registered", bit 1 "unknown". */
function networkText(flags: number): string {
  const net = flags & 1 ? "сеть: нет регистрации" : flags & 2 ? "сеть: неизвестно" : "сеть: есть";
  const rest = flags & ~3;
  return rest ? `${net}, другие флаги: 0x${rest.toString(16)}` : net;
}

export function packetDetails(p: Packet): string {
  switch (p.type) {
    case PacketType.FALL_EVENT:
      return `${fallOutcome(p.valueB)}. ${durationAndPlace(p)}`;
    case PacketType.FOG_EVENT:
      return durationAndPlace(p);
    case PacketType.STATUS:
      return `заряд: ${(p.valueA / 1000).toFixed(2)} В, ${networkText(p.valueB)}`;
    default:
      return "";
  }
}

/**
 * Time line of a log entry. `formatTime` turns unix seconds into local text. Without a time the
 * receive time is given and named as such: the packet may have waited in the belt for long.
 */
export function recordTime(rec: StoredRecord, formatTime: (unixS: number) => string): string {
  if (hasTime(rec.packet)) return formatTime(rec.packet.timestampS);
  return rec.receivedAtS > 0 ? `Время неизвестно (получено ${formatTime(rec.receivedAtS)})` : "Время неизвестно";
}

function eventWord(n: number): string {
  const tens = n % 100;
  const ones = n % 10;
  if (tens >= 11 && tens <= 14) return "событий";
  if (ones === 1) return "событие";
  return ones >= 2 && ones <= 4 ? "события" : "событий";
}

/** Note for the daily charts about falls and freezing they cannot show; "" if there are none. */
export function untimedNote(packets: readonly Packet[]): string {
  const untimed = packets.filter((p) => !hasTime(p));
  const falls = untimed.filter((p) => p.type === PacketType.FALL_EVENT).length;
  const fog = untimed.filter((p) => p.type === PacketType.FOG_EVENT).length;
  const n = falls + fog;
  if (n === 0) return "";
  return `Ещё ${n} ${eventWord(n)} без времени, на графиках ${n === 1 ? "его" : "их"} нет (падений: ${falls}, застываний: ${fog})`;
}
