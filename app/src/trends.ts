// AI-DRAFT: review and understand before use (rule A3.3).
//
// Daily counts of belt events for the charts. Descriptive only: no thresholds, no week-over-week
// "change" message. That message existed for the rehab station measurements (balance, step
// reaction); the station was removed from the project on 2026-12-14, and event counts from the belt
// are not a stable daily measurement (they depend on how long the belt was worn), so a trend rule
// on them would look like a medical conclusion. The app only shows what the belt reported.
import type { Packet } from "./proto.ts";
import { FallCancel, PacketType, hasTime } from "./proto.ts";

const DAY_S = 86400;

/** Local day number (days since 1970-01-01 in the given UTC offset). tzOffsetMin: minutes east of UTC. */
export function dayIndex(timestampS: number, tzOffsetMin = 0): number {
  return Math.floor((timestampS + tzOffsetMin * 60) / DAY_S);
}

/** "YYYY-MM-DD" for a day index. */
export function dayKey(index: number): string {
  return new Date(index * DAY_S * 1000).toISOString().slice(0, 10);
}

export interface DailyEvents {
  day: string;
  dayIndex: number;
  /** FALL_EVENT packets that day, including the ones the user cancelled with "I'm OK". */
  falls: number;
  /** Of `falls`, how many were cancelled by the user, in time or after the alarm. */
  fallsCancelled: number;
  /** FOG_EVENT packets that day. */
  fogEpisodes: number;
  /** Sum of FOG_EVENT durations (value_a, ms) in seconds. */
  fogTotalS: number;
}

/**
 * One entry per local day from the first to the last day that has ANY packet (STATUS included),
 * ascending, with zero counts on days without events. A zero can also mean that the belt was not
 * worn that day: the app cannot tell the difference, the UI must say so.
 * Packets without a time belong to no day and are skipped: show untimedNote() (format.ts) next to
 * the charts, or the reader sees fewer falls than there were.
 * At most `maxDays` days (the most recent ones) are returned, so a packet with a wrong clock
 * cannot produce thousands of empty days.
 */
export function dailyEvents(packets: readonly Packet[], tzOffsetMin = 0, maxDays = 90): DailyEvents[] {
  let first = Infinity;
  let last = -Infinity;
  const byDay = new Map<number, DailyEvents>();
  for (const p of packets) {
    if (!hasTime(p)) continue;
    const idx = dayIndex(p.timestampS, tzOffsetMin);
    first = Math.min(first, idx);
    last = Math.max(last, idx);
    if (p.type !== PacketType.FALL_EVENT && p.type !== PacketType.FOG_EVENT) continue;
    let d = byDay.get(idx);
    if (!d) {
      d = { day: dayKey(idx), dayIndex: idx, falls: 0, fallsCancelled: 0, fogEpisodes: 0, fogTotalS: 0 };
      byDay.set(idx, d);
    }
    if (p.type === PacketType.FALL_EVENT) {
      d.falls += 1;
      if (p.valueB === FallCancel.IN_TIME || p.valueB === FallCancel.AFTER_ALARM) d.fallsCancelled += 1;
    } else {
      d.fogEpisodes += 1;
      d.fogTotalS += p.valueA / 1000;
    }
  }
  const out: DailyEvents[] = [];
  for (let idx = Math.max(first, last - maxDays + 1); idx <= last; idx++) {
    out.push(byDay.get(idx) ?? { day: dayKey(idx), dayIndex: idx, falls: 0, fallsCancelled: 0, fogEpisodes: 0, fogTotalS: 0 });
  }
  return out;
}
