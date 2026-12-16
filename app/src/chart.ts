// AI-DRAFT: review and understand before use (rule A3.3).
// Minimal line chart as an SVG string (no dependencies). Pure function, so it is testable in Node.

export interface ChartPoint {
  label: string;
  /** null = no data for this point: the line is broken there. */
  value: number | null;
}

export interface ChartSpec {
  title: string;
  unit: string;
  points: readonly ChartPoint[];
  width?: number;
  height?: number;
}

export function escapeXml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}

const heading = (spec: ChartSpec): string => escapeXml(`${spec.title}, ${spec.unit}`);

const fmt = (n: number): string => (Math.round(n * 10) / 10).toString();

export function lineChartSvg(spec: ChartSpec): string {
  const w = spec.width ?? 320;
  const h = spec.height ?? 140;
  const pad = { l: 44, r: 8, t: 8, b: 22 };
  const head = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" role="img" aria-label="${heading(spec)}">`;
  const values = spec.points.map((p) => p.value).filter((v): v is number => v !== null);
  if (values.length === 0) {
    return `${head}<text x="${w / 2}" y="${h / 2}" font-size="12" text-anchor="middle" fill="currentColor">нет данных</text></svg>`;
  }
  let lo = Math.min(...values);
  let hi = Math.max(...values);
  if (lo === hi) {
    // Give equal values a range, but never a negative one for counts and durations.
    lo = lo >= 0 ? Math.max(0, lo - 1) : lo - 1;
    hi += 1;
  }
  const n = spec.points.length;
  const x = (i: number): number => (n === 1 ? pad.l + (w - pad.l - pad.r) / 2 : pad.l + (i * (w - pad.l - pad.r)) / (n - 1));
  const y = (v: number): number => pad.t + ((hi - v) * (h - pad.t - pad.b)) / (hi - lo);

  // Split into runs of consecutive non-null points.
  const runs: string[][] = [];
  let cur: string[] = [];
  spec.points.forEach((p, i) => {
    if (p.value === null) {
      if (cur.length) runs.push(cur);
      cur = [];
    } else {
      cur.push(`${fmt(x(i))},${fmt(y(p.value))}`);
    }
  });
  if (cur.length) runs.push(cur);

  const lines = runs
    .map((r) => (r.length === 1
      ? `<circle cx="${r[0]!.split(",")[0]}" cy="${r[0]!.split(",")[1]}" r="3" fill="currentColor"/>`
      : `<polyline class="line" points="${r.join(" ")}" fill="none" stroke="currentColor" stroke-width="2"/>`))
    .join("");
  const axis =
    `<line x1="${pad.l}" y1="${pad.t}" x2="${pad.l}" y2="${h - pad.b}" stroke="currentColor" opacity="0.4"/>` +
    `<line x1="${pad.l}" y1="${h - pad.b}" x2="${w - pad.r}" y2="${h - pad.b}" stroke="currentColor" opacity="0.4"/>` +
    `<text x="${pad.l - 4}" y="${pad.t + 4}" font-size="10" text-anchor="end" fill="currentColor">${fmt(hi)}</text>` +
    `<text x="${pad.l - 4}" y="${h - pad.b}" font-size="10" text-anchor="end" fill="currentColor">${fmt(lo)}</text>` +
    `<text x="${pad.l}" y="${h - 6}" font-size="10" fill="currentColor">${escapeXml(spec.points[0]!.label)}</text>` +
    `<text x="${w - pad.r}" y="${h - 6}" font-size="10" text-anchor="end" fill="currentColor">${escapeXml(spec.points[n - 1]!.label)}</text>`;
  return `${head}${axis}${lines}</svg>`;
}

/** Chart with its title as an HTML caption: SVG text does not wrap and was cut off on phones. */
export function chartFigure(spec: ChartSpec): string {
  return `<figure><figcaption>${heading(spec)}</figcaption>${lineChartSvg(spec)}</figure>`;
}
