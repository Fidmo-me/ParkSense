// AI-DRAFT: review and understand before use (rule A3.3).
// Pure text formatting for the UI (Russian). Time formatting is left to the UI because it depends on the locale/time zone.
import type { Packet } from "./proto.ts";
import { PacketType } from "./proto.ts";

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

export function packetDetails(p: Packet): string {
  switch (p.type) {
    case PacketType.FALL_EVENT:
    case PacketType.FOG_EVENT:
      return `длительность ${(p.valueA / 1000).toFixed(1)} с, ${p.valueB === 1 ? "отменено пользователем" : "не отменено"}, ${formatCoords(p.latE7, p.lonE7)}`;
    case PacketType.STATUS:
      return `заряд: ${(p.valueA / 1000).toFixed(2)} В, флаги: 0x${p.valueB.toString(16)}`;
    default:
      return "";
  }
}
