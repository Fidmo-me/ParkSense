// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `battery-summary`: totals of the battery test (docs/test-protocols/07-battery.md) from
//! `tests/battery/summary.csv`, one row per discharge run. Per load mode: every run, the
//! shortest / median / longest runtime against the 24 h target and the 12 h fallback, the
//! spread between repeats (step 6) and measured against predicted runtime (step 7). The
//! shortest run is the one compared with the target here (decision AI; the protocol only says
//! "the measured value goes into the report").

use crate::csv::{Table, non_negative};
use crate::stats::median;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Targets from the protocol, hours.
const TARGET_H: f64 = 24.0;
const FALLBACK_H: f64 = 12.0;

/// Repeats per mode the protocol asks for (step 6).
const MIN_RUNS: usize = 2;

struct Run {
    line: usize,
    label: String,
    runtime: f64,
    end_mv: Option<f64>,
    predicted: Option<f64>,
    current: Option<f64>,
    cutoff: String,
}

fn optional(v: &str, col: &str, line: usize) -> Result<Option<f64>, String> {
    if v.trim().is_empty() {
        Ok(None)
    } else {
        non_negative(v, col, line).map(Some)
    }
}

/// Longest runtime that is still believable in hours; above it the column is probably in
/// minutes (decision AI).
const MAX_BELIEVABLE_H: f64 = 240.0;

/// Hours with as many decimals as it takes to print them on the same side of 24 h and 12 h
/// as the exact value (23.96 h is not printed as "24.0 h" next to "below 24 h").
fn hours(x: f64) -> String {
    for d in 1..=4 {
        let text = format!("{x:.d$}");
        let back: f64 = text.parse().unwrap_or(x);
        if [TARGET_H, FALLBACK_H]
            .iter()
            .all(|t| (back >= *t) == (x >= *t))
        {
            return format!("{text} h");
        }
    }
    format!("{x} h")
}

/// Measured runtime against the predicted one, in words.
fn against(measured: f64, predicted: f64) -> String {
    let d = (measured / predicted - 1.0) * 100.0;
    if d.abs() < 0.5 {
        "measured matches it within 0.5 %".to_string()
    } else if d < 0.0 {
        format!("measured {:.0} % shorter", -d)
    } else {
        format!("measured {d:.0} % longer")
    }
}

fn verdict(h: f64) -> &'static str {
    if h >= TARGET_H {
        "meets the 24 h target"
    } else if h >= FALLBACK_H {
        "below 24 h, meets the 12 h fallback"
    } else {
        "below the 12 h fallback"
    }
}

/// Summary text of the CSV, or what is wrong with it.
pub fn summary(text: &str) -> Result<String, String> {
    let t = Table::parse(text)?;
    let (date, run_no, mode, runtime, end_mv, current, predicted, cutoff) = (
        t.column("date")?,
        t.column("run_no")?,
        t.column("mode")?,
        t.column("runtime_h")?,
        t.column("end_mv")?,
        t.column("avg_current_ma")?,
        t.column("predicted_runtime_h")?,
        t.column("cutoff_reason")?,
    );
    let mut modes: BTreeMap<String, (String, Vec<Run>)> = BTreeMap::new();
    let mut seen: BTreeMap<(String, u32, String), usize> = BTreeMap::new();
    let mut no_run_no = 0u32;
    for (line, row) in t.rows() {
        let line = *line;
        let name = row[mode].trim();
        if name.is_empty() {
            return Err(format!("line {line}: mode is empty"));
        }
        let day = row[date].trim();
        if day.is_empty() {
            return Err(format!("line {line}: date is empty"));
        }
        let no = row[run_no].trim();
        if no.is_empty() {
            no_run_no += 1;
        } else {
            let n: u32 = no
                .parse()
                .map_err(|_| format!("line {line}: run_no `{no}` is not a whole number"))?;
            if let Some(first) = seen.insert((day.to_string(), n, name.to_lowercase()), line) {
                return Err(format!(
                    "line {line}: same date, run_no and mode as line {first}"
                ));
            }
        }
        let h = non_negative(&row[runtime], "runtime_h", line)?;
        if h == 0.0 {
            return Err(format!("line {line}: runtime_h is 0"));
        }
        let run = Run {
            line,
            label: if no.is_empty() {
                format!("{day} (no run_no)")
            } else {
                format!("{day} run {no}")
            },
            runtime: h,
            end_mv: optional(&row[end_mv], "end_mv", line)?,
            predicted: optional(&row[predicted], "predicted_runtime_h", line)?,
            current: optional(&row[current], "avg_current_ma", line)?,
            cutoff: row[cutoff].trim().to_string(),
        };
        modes
            .entry(name.to_lowercase())
            .or_insert_with(|| (name.to_string(), Vec::new()))
            .1
            .push(run);
    }
    if modes.is_empty() {
        return Err("no runs in the file".to_string());
    }
    let mut out = String::new();
    let mut warnings = Vec::new();
    for (name, runs) in modes.values() {
        let times: Vec<f64> = runs.iter().map(|r| r.runtime).collect();
        let lo = times.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = times.iter().copied().fold(0.0, f64::max);
        let mid = median(&times).unwrap_or(lo);
        let n = runs.len();
        let _ = writeln!(
            out,
            "mode `{name}`: {n} run{}",
            if n == 1 { "" } else { "s" }
        );
        for r in runs {
            let mut extra = String::new();
            if let Some(mv) = r.end_mv {
                let _ = write!(extra, ", end {mv:.0} mV");
            }
            if let Some(ma) = r.current {
                let _ = write!(extra, ", average {ma:.1} mA");
            }
            if let Some(p) = r.predicted.filter(|p| *p > 0.0) {
                let _ = write!(extra, ", predicted {p:.1} h ({})", against(r.runtime, p));
            }
            let cut = if r.cutoff.is_empty() {
                "cutoff reason not written"
            } else {
                &r.cutoff
            };
            let _ = writeln!(out, "  {}: {}{extra}; {cut}", r.label, hours(r.runtime));
            if r.cutoff.is_empty() {
                warnings.push(format!(
                    "warning: line {}: cutoff_reason is empty (protocol step 5)",
                    r.line
                ));
            }
            for (v, col) in [
                (Some(r.runtime), "runtime_h"),
                (r.predicted, "predicted_runtime_h"),
            ] {
                match v {
                    Some(h) if h > MAX_BELIEVABLE_H => warnings.push(format!(
                        "warning: line {}: {col} {h} is over {MAX_BELIEVABLE_H:.0} h; is it in \
                         minutes?",
                        r.line
                    )),
                    Some(h) if h < 1.0 && col == "predicted_runtime_h" => warnings.push(format!(
                        "warning: line {}: {col} {h} is under 1 h; check the units",
                        r.line
                    )),
                    _ => {}
                }
            }
        }
        if n < MIN_RUNS {
            let _ = writeln!(
                out,
                "  one run only: no spread between repeats; the protocol asks for at least \
                 {MIN_RUNS}"
            );
            let _ = writeln!(out, "  this run: {}", verdict(lo));
        } else {
            let _ = writeln!(
                out,
                "  runtime: shortest {}, median {}, longest {}; spread between repeats {:.1} h",
                hours(lo),
                hours(mid),
                hours(hi),
                hi - lo
            );
            let _ = writeln!(out, "  shortest run: {}", verdict(lo));
        }
    }
    let _ = writeln!(
        out,
        "target: >= {TARGET_H:.0} h, fallback >= {FALLBACK_H:.0} h; the shortest run is compared \
         (decision AI). Report the conditions with the numbers: mode, cell capacity and age, \
         temperature; if the target is missed, record the bottleneck, do not change the \
         conditions"
    );
    if no_run_no > 0 {
        warnings.push(format!(
            "warning: {no_run_no} rows have no run_no, so duplicates among them are not caught"
        ));
    }
    for w in warnings {
        let _ = writeln!(out, "{w}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "date,run_no,mode,runtime_h,end_mv,avg_current_ma,\
predicted_runtime_h,cutoff_reason,notes\n";

    fn row(no: u32, mode: &str, h: &str, pred: &str, cut: &str) -> String {
        format!("2027-03-0{no},{no},{mode},{h},3300,40,{pred},{cut},\n")
    }

    #[test]
    fn runs_per_mode_against_the_targets() {
        let csv = HEAD.to_string()
            + &row(1, "work", "26", "30", "fw cutoff")
            + &row(2, "work", "24", "24.1", "fw cutoff")
            + &row(1, "Events", "13.5", "10", "protection")
            + &row(2, "events", "11.9", "", "protection");
        let s = summary(&csv).unwrap();
        assert!(s.contains("mode `work`: 2 runs"), "{s}");
        assert!(
            s.contains("  2027-03-01 run 1: 26.0 h, end 3300 mV, average 40.0 mA, predicted 30.0 h (measured 13 % shorter); fw cutoff"),
            "{s}"
        );
        assert!(
            s.contains("predicted 24.1 h (measured matches it within 0.5 %)"),
            "{s}"
        );
        assert!(s.contains("predicted 10.0 h (measured 35 % longer)"), "{s}");
        assert!(
            s.contains(
                "shortest 24.0 h, median 25.0 h, longest 26.0 h; spread between repeats 2.0 h"
            ),
            "{s}"
        );
        assert!(s.contains("  shortest run: meets the 24 h target"), "{s}");
        // first spelling of the mode is kept, "events" joins "Events"
        assert!(s.contains("mode `Events`: 2 runs"), "{s}");
        assert!(s.contains("  shortest run: below the 12 h fallback"), "{s}");
        assert!(!s.contains("warning"), "{s}");
    }

    #[test]
    fn hours_near_the_targets_keep_their_side() {
        assert_eq!(hours(23.96), "23.96 h");
        assert_eq!(hours(23.999), "23.999 h");
        assert_eq!(hours(11.96), "11.96 h");
        assert_eq!(hours(24.0), "24.0 h");
        assert_eq!(hours(25.04), "25.0 h");
        let csv = HEAD.to_string() + &row(1, "w", "23.96", "", "x") + &row(2, "w", "30", "", "x");
        let s = summary(&csv).unwrap();
        assert!(s.contains("shortest 23.96 h"), "{s}");
        assert!(
            s.contains("  shortest run: below 24 h, meets the 12 h fallback"),
            "{s}"
        );
    }

    #[test]
    fn warnings_and_a_single_run() {
        let csv = HEAD.to_string()
            + &row(1, "work", "12", "0", "")
            + &row(2, "work", "300", "", "x")
            + "2027-03-05,,work,20,,,,x,\n";
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("  shortest run: below 24 h, meets the 12 h fallback"),
            "{s}"
        );
        assert!(s.contains("cutoff reason not written"), "{s}");
        assert!(s.contains("  2027-03-05 (no run_no): 20.0 h; x"), "{s}");
        assert!(s.contains("warning: line 2: cutoff_reason is empty"), "{s}");
        assert!(
            s.contains("warning: line 2: predicted_runtime_h 0 is under 1 h"),
            "{s}"
        );
        assert!(
            s.contains("warning: line 3: runtime_h 300 is over 240 h"),
            "{s}"
        );
        assert!(s.contains("warning: 1 rows have no run_no"), "{s}");
        let one = HEAD.to_string() + &row(1, "work", "30", "", "x");
        let s = summary(&one).unwrap();
        assert!(s.contains("mode `work`: 1 run\n"), "{s}");
        assert!(
            s.contains("  one run only: no spread between repeats"),
            "{s}"
        );
        assert!(s.contains("  this run: meets the 24 h target"), "{s}");
        assert!(!s.contains("spread between repeats 0"), "{s}");
    }

    #[test]
    fn bad_tables_are_reported() {
        let cases = [
            (String::new(), "no runs"),
            (row(1, "", "20", "", "x"), "line 2: mode is empty"),
            (row(1, "work", "0", "", "x"), "line 2: runtime_h is 0"),
            (row(1, "work", "-1", "", "x"), "line 2: runtime_h `-1`"),
            (
                row(1, "work", "20", "abc", "x"),
                "line 2: predicted_runtime_h `abc`",
            ),
            (",1,work,20,,,,x,\n".to_string(), "line 2: date is empty"),
            (
                "2027-03-01,a,work,20,,,,x,\n".to_string(),
                "line 2: run_no `a`",
            ),
            (
                row(1, "work", "20", "", "x") + "2027-03-01,01,Work,21,,,,x,\n",
                "line 3: same date, run_no and mode as line 2",
            ),
        ];
        for (body, want) in cases {
            let err = summary(&(HEAD.to_string() + &body)).unwrap_err();
            assert!(err.contains(want), "{want}: {err}");
        }
    }
}
