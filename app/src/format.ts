// AI-DRAFT: review and understand before use (rule A3.3).
// Pure text formatting for the UI (Russian). Time formatting is left to the UI because it depends on the locale/time zone.
import type { Packet } from "./proto.ts";
import { PacketType } from "./proto.ts";

export function formatCoords(latE7: number | null, lonE7: number | null): string {
  if (latE7 === null || lonE7 === null) return "координаты неизвестны";
  return `${(latE7 / 1e7).toFixed(5)}, ${(lonE7 / 1e7).toFixed(5)}`;
}

export function packetTitle(type: number): string {
  switch (type) {
    case PacketType.FALL_EVENT: return "Событие: падение";
    case PacketType.FOG_EVENT: return "Событие: застывание";
    case PacketType.BALANCE_RESULT: return "Тест равновесия";
    case PacketType.STEPS_RESULT: return "Тест шагов";
    case PacketType.STATUS: return "Состояние устройства";
    default: return "Неизвестный тип";
  }
}

export function packetDetails(p: Packet): string {
  switch (p.type) {
    case PacketType.FALL_EVENT:
    case PacketType.FOG_EVENT:
      return `длительность ${(p.valueA / 1000).toFixed(1)} с, ${p.valueB === 1 ? "отменено пользователем" : "не отменено"}, ${formatCoords(p.latE7, p.lonE7)}`;
    case PacketType.BALANCE_RESULT:
      return `колебания центра давления ${p.valueA} мкм (RMS), оценка ${p.valueB}/100`;
    case PacketType.STEPS_RESULT:
      return `среднее время реакции ${p.valueA} мс, оценка ${p.valueB}/100`;
    case PacketType.STATUS:
      return `заряд: ${(p.valueA / 1000).toFixed(2)} В, флаги: 0x${p.valueB.toString(16)}`;
    default:
      return "";
  }
}
