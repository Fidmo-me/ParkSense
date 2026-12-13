// AI-DRAFT: review and understand before use (rule A3.3).
//
// Daily aggregation of balance sway, mean reaction time and scores, plus a neutral
// "week-over-week change" rule.
//
// IMPORTANT (wording rule): this module is NOT diagnostic. The generated text may only state that
// indicators changed and suggest discussing the trend with a doctor. No diagnosis, no treatment advice.
// The default threshold (20 %) and minimum sample count (3) were approved by the team on 2026-12-14
// as demo parameters. They are NOT clinically validated [НЕ ПРОВЕРЕНО]; in the report describe them
// as an arbitrary, team-chosen display rule, not as a medical threshold.
import type { Packet } from "./proto.ts";
import { PacketType } from "./proto.ts";

const DAY_S = 86400;

/** Local day number (days since 1970-01-01 in the given UTC offset). tzOffsetMin: minutes east of UTC. */
export function dayIndex(timestampS: number, tzOffsetMin = 0): number {
  return Math.floor((timestampS + tzOffsetMin * 60) / DAY_S);
}

/** "YYYY-MM-DD" for a day index. */
export function dayKey(index: number): string {
  return new Date(index * DAY_S * 1000).toISOString().slice(0, 10);
}

export interface DailyAggregate {
  day: string;
  dayIndex: number;
  balanceCount: number;
  /** Mean of balance sway_rms_um (value_a), null if no balance tests that day. */
  swayRmsUm: number | null;
  /** Mean of balance score (value_b). */
  balanceScore: number | null;
  stepsCount: number;
  /** Mean of mean_reaction_ms (value_a) over the day's steps tests. */
  reactionMs: number | null;
  stepsScore: number | null;
}

function mean(xs: readonly number[]): number | null {
  if (xs.length === 0) return null;
  let s = 0;
  for (const x of xs) s += x;
  return s / xs.length;
}

/** Group BALANCE_RESULT and STEPS_RESULT packets by local day. Only days with data are returned, ascending. */
export function dailyAggregates(packets: readonly Packet[], tzOffsetMin = 0): DailyAggregate[] {
  const days = new Map<number, { bA: number[]; bB: number[]; sA: number[]; sB: number[] }>();
  for (const p of packets) {
    if (p.type !== PacketType.BALANCE_RESULT && p.type !== PacketType.STEPS_RESULT) continue;
    const idx = dayIndex(p.timestampS, tzOffsetMin);
    let d = days.get(idx);
    if (!d) {
      d = { bA: [], bB: [], sA: [], sB: [] };
      days.set(idx, d);
    }
    if (p.type === PacketType.BALANCE_RESULT) {
      d.bA.push(p.valueA);
      d.bB.push(p.valueB);
    } else {
      d.sA.push(p.valueA);
      d.sB.push(p.valueB);
    }
  }
  return [...days.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([idx, d]) => ({
      day: dayKey(idx),
      dayIndex: idx,
      balanceCount: d.bA.length,
      swayRmsUm: mean(d.bA),
      balanceScore: mean(d.bB),
      stepsCount: d.sA.length,
      reactionMs: mean(d.sA),
      stepsScore: mean(d.sB),
    }));
}

// ---------------------------------------------------------------------------------------------
// Week-over-week change rule
// ---------------------------------------------------------------------------------------------

export type IndicatorKey = "sway" | "balanceScore" | "reaction" | "stepsScore";

export interface IndicatorChange {
  key: IndicatorKey;
  label: string;
  unit: string;
  /** Mean over the previous 7 days / the last 7 days. */
  previousMean: number;
  currentMean: number;
  previousCount: number;
  currentCount: number;
  /** (current - previous) / previous, null if previous mean is 0. */
  relativeChange: number | null;
  /** True if the indicator moved in the "less favourable" direction by at least the threshold. */
  flagged: boolean;
}

export interface WeekOverWeekOptions {
  /** Relative change that flags an indicator. Default 0.2 (arbitrary demo value, not clinical). */
  threshold?: number;
  /** Minimum number of measurements in EACH week for an indicator to be evaluated. Default 3. */
  minCount?: number;
  /** Minutes east of UTC for day boundaries. Default 0. */
  tzOffsetMin?: number;
}

export interface WeekOverWeekResult {
  status: "insufficient_data" | "no_change" | "changed";
  /** Evaluated indicators (those with enough data in both weeks). */
  indicators: IndicatorChange[];
  /** Russian, neutral text (see wording rule in the file header). */
  message: string;
}

interface IndicatorDef {
  key: IndicatorKey;
  label: string;
  unit: string;
  type: number;
  field: "valueA" | "valueB";
  /** +1: a larger value is the less favourable direction; -1: a smaller value is. */
  worseDir: 1 | -1;
}

const INDICATORS: readonly IndicatorDef[] = [
  { key: "sway", label: "колебания центра давления (RMS)", unit: "мкм", type: PacketType.BALANCE_RESULT, field: "valueA", worseDir: 1 },
  { key: "balanceScore", label: "оценка теста равновесия", unit: "баллов", type: PacketType.BALANCE_RESULT, field: "valueB", worseDir: -1 },
  { key: "reaction", label: "среднее время реакции на шаги", unit: "мс", type: PacketType.STEPS_RESULT, field: "valueA", worseDir: 1 },
  { key: "stepsScore", label: "оценка теста шагов", unit: "баллов", type: PacketType.STEPS_RESULT, field: "valueB", worseDir: -1 },
];

export const MSG_INSUFFICIENT =
  "Недостаточно измерений, чтобы сравнить последнюю неделю с предыдущей.";
export const MSG_NO_CHANGE =
  "По заданному порогу заметных изменений показателей за последнюю неделю по сравнению с предыдущей не найдено.";
export const MSG_DISCUSS =
  "Это не диагноз и не оценка состояния. Имеет смысл обсудить динамику с врачом.";

/**
 * Compare the last 7 local days (ending at the day of nowS, inclusive) with the 7 days before them.
 * Per indicator, the mean of all measurements in each week is compared.
 */
export function weekOverWeek(
  packets: readonly Packet[],
  nowS: number,
  opts: WeekOverWeekOptions = {},
): WeekOverWeekResult {
  const threshold = opts.threshold ?? 0.2;
  const minCount = opts.minCount ?? 3;
  const tz = opts.tzOffsetMin ?? 0;
  const today = dayIndex(nowS, tz);

  const indicators: IndicatorChange[] = [];
  for (const def of INDICATORS) {
    const cur: number[] = [];
    const prev: number[] = [];
    for (const p of packets) {
      if (p.type !== def.type) continue;
      const d = dayIndex(p.timestampS, tz);
      if (d > today - 7 && d <= today) cur.push(p[def.field]);
      else if (d > today - 14 && d <= today - 7) prev.push(p[def.field]);
    }
    if (cur.length < minCount || prev.length < minCount) continue;
    const cm = mean(cur) as number;
    const pm = mean(prev) as number;
    const rel = pm === 0 ? null : (cm - pm) / pm;
    const flagged = rel !== null && rel * def.worseDir >= threshold;
    indicators.push({
      key: def.key,
      label: def.label,
      unit: def.unit,
      previousMean: pm,
      currentMean: cm,
      previousCount: prev.length,
      currentCount: cur.length,
      relativeChange: rel,
      flagged,
    });
  }

  if (indicators.length === 0) {
    return { status: "insufficient_data", indicators, message: MSG_INSUFFICIENT };
  }
  const flagged = indicators.filter((i) => i.flagged);
  if (flagged.length === 0) {
    return { status: "no_change", indicators, message: MSG_NO_CHANGE };
  }
  const parts = flagged.map((i) => {
    const pct = Math.round(Math.abs(i.relativeChange as number) * 100);
    const sign = (i.relativeChange as number) >= 0 ? "+" : "-";
    return `${i.label}: ${Math.round(i.previousMean)} → ${Math.round(i.currentMean)} ${i.unit} (${sign}${pct} %)`;
  });
  const message =
    "За последние 7 дней показатели изменились по сравнению с предыдущими 7 днями: " +
    parts.join("; ") +
    ". " +
    MSG_DISCUSS;
  return { status: "changed", indicators, message };
}
