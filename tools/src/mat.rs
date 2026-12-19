// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `mat-summary`: totals of the mat falls test (docs/test-protocols/03-mat-falls.md) from
//! `tests/mat/mat_falls.csv`: share of falls detected and false alarms on non-falls, each with
//! the exact 95 % Clopper-Pearson interval, falls by direction, detection delay. The pass
//! criteria are printed next to the numbers; whether they are met is for the team to write,
//! with the caveats of the protocol (the README explains why "observed" is not "proven").

use crate::csv::Table;
use crate::stats::{clopper_pearson, median};
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Count {
    hit: u32,
    total: u32,
}

impl Count {
    fn add(&mut self, hit: bool) {
        self.total += 1;
        self.hit += u32::from(hit);
    }

    fn line(&self) -> String {
        match clopper_pearson(self.hit, self.total, 0.05) {
            None => "no rows".to_string(),
            Some((lo, hi)) => format!(
                "{} of {} = {:.1} %, 95 % CI {:.1} ... {:.1} %",
                self.hit,
                self.total,
                100.0 * f64::from(self.hit) / f64::from(self.total),
                100.0 * lo,
                100.0 * hi
            ),
        }
    }
}

/// Summary text of the CSV, or what is wrong with it.
pub fn summary(text: &str) -> Result<String, String> {
    let t = Table::parse(text)?;
    let (ty, dir, det, delay, part, trial) = (
        t.column("type")?,
        t.column("direction")?,
        t.column("detected")?,
        t.column("detect_delay_ms")?,
        t.column("participant_id")?,
        t.column("trial_no")?,
    );
    let mut falls = Count::default();
    let mut adl = Count::default();
    let mut by_dir: BTreeMap<String, Count> = BTreeMap::new();
    let mut by_adl: BTreeMap<String, Count> = BTreeMap::new();
    let mut delays = Vec::new();
    let mut no_delay = 0u32;
    let mut people = std::collections::BTreeSet::new();
    // (participant, type, trial_no) -> first line, to catch a block pasted twice.
    let mut seen: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for (line, row) in t.rows() {
        let line = *line;
        let who = row[part].trim();
        if who.is_empty() {
            return Err(format!("line {line}: participant_id is empty"));
        }
        let no = row[trial].trim();
        if !no.is_empty() {
            let key = (who.to_string(), row[ty].trim().to_string(), no.to_string());
            if let Some(first) = seen.insert(key, line) {
                return Err(format!(
                    "line {line}: same participant_id, type and trial_no as line {first}"
                ));
            }
        }
        let detected = match row[det].trim() {
            "1" => true,
            "0" => false,
            other => {
                return Err(format!(
                    "line {line}: detected must be 1 or 0, not `{other}`"
                ));
            }
        };
        people.insert(who.to_string());
        match row[ty].trim() {
            "fall" => {
                falls.add(detected);
                by_dir
                    .entry(row[dir].trim().to_lowercase())
                    .or_default()
                    .add(detected);
                let d = row[delay].trim();
                if detected && d.is_empty() {
                    no_delay += 1;
                } else if detected {
                    let ms = d
                        .parse::<f64>()
                        .ok()
                        .filter(|ms| ms.is_finite() && *ms >= 0.0)
                        .ok_or_else(|| {
                            format!("line {line}: detect_delay_ms `{d}` is not a number of ms >= 0")
                        })?;
                    delays.push(ms);
                }
            }
            kind @ ("adl_sit" | "adl_squat") => {
                adl.add(detected);
                by_adl.entry(kind.to_string()).or_default().add(detected);
            }
            other => return Err(format!("line {line}: unknown type `{other}`")),
        }
    }

    let mut out = String::new();
    let _ = writeln!(out, "participants: {}", people.len());
    let _ = writeln!(out, "falls detected: {}", falls.line());
    for (d, c) in &by_dir {
        let name = if d.is_empty() { "(no direction)" } else { d };
        let _ = writeln!(out, "  {name}: {}", c.line());
    }
    let _ = writeln!(out, "false alarms on non-falls: {}", adl.line());
    for (k, c) in &by_adl {
        let _ = writeln!(out, "  {k}: {}", c.line());
    }
    match (median(&delays), delays.iter().copied().reduce(f64::max)) {
        (Some(m), Some(max)) => {
            let _ = writeln!(
                out,
                "detection delay (detect_delay_ms as written): median {m:.0} ms, max {max:.0} ms \
                 ({} values)",
                delays.len()
            );
        }
        _ => {
            let _ = writeln!(out, "detection delay: no values");
        }
    }
    if no_delay > 0 {
        let _ = writeln!(out, "  {no_delay} detected falls have no detect_delay_ms");
    }
    let _ = write!(
        out,
        "criteria (protocol 03, planned 50 falls and 50 non-falls): falls detected >= 85-90 %, \
         false alarms <= 2 of 50.\n\
         The interval treats every trial as independent; trials of one person are not, so the \
         real uncertainty is wider. Report the interval, not only the point."
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "date,commit_fw,model_version,participant_id,age_group,height_cm,weight_kg,belt_position,trial_no,type,direction,detected,detect_delay_ms,alarm_started,notes\n";

    fn row(p: &str, ty: &str, dir: &str, det: u8, delay: &str) -> String {
        format!("2027-03-01,abc,m1,{p},15-17,,,left,,{ty},{dir},{det},{delay},1,\"ok, fine\"\n")
    }

    #[test]
    fn counts_falls_directions_false_alarms_and_delays() {
        let mut csv = HEAD.to_string();
        for i in 0..43 {
            csv += &row(
                "P1",
                "fall",
                if i % 2 == 0 { "forward" } else { "back" },
                1,
                "800",
            );
        }
        for _ in 0..7 {
            csv += &row("P2", "fall", "side", 0, "");
        }
        csv += &row("P2", "fall", "side", 1, "1200");
        // A delay written for a missed fall is not counted.
        csv += &row("P2", "fall", "side", 0, "99999");
        csv += &row("P3", "adl_sit", "", 1, "");
        csv += &row("P3", "adl_squat", "", 0, "");
        let s = summary(&csv).unwrap();
        assert!(s.contains("participants: 3"), "{s}");
        assert!(s.contains("falls detected: 44 of 52 = 84.6 %"), "{s}");
        assert!(s.contains("  side: 1 of 9 = 11.1 %"), "{s}");
        assert!(s.contains("  forward: 22 of 22 = 100.0 %"), "{s}");
        assert!(
            s.contains("false alarms on non-falls: 1 of 2 = 50.0 %"),
            "{s}"
        );
        assert!(s.contains("  adl_squat: 0 of 1 = 0.0 %"), "{s}");
        assert!(s.contains("median 800 ms, max 1200 ms (44 values)"), "{s}");
        assert!(!s.contains("have no detect_delay_ms"), "{s}");
    }

    #[test]
    fn the_interval_is_the_protocol_one() {
        let mut csv = HEAD.to_string();
        for i in 0..50 {
            csv += &row("P1", "fall", "forward", u8::from(i < 43), "");
        }
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("43 of 50 = 86.0 %, 95 % CI 73.3 ... 94.2 %"),
            "{s}"
        );
        assert!(s.contains("false alarms on non-falls: no rows"), "{s}");
        assert!(s.contains("detection delay: no values"), "{s}");
        assert!(
            s.contains("43 detected falls have no detect_delay_ms"),
            "{s}"
        );
    }

    #[test]
    fn directions_ignore_case_and_trial_numbers_must_differ() {
        let row_no = |no: u8, dir: &str| {
            format!("2027-03-01,abc,m1,P1,15-17,,,left,{no},fall,{dir},1,500,1,\n")
        };
        let s =
            summary(&(HEAD.to_string() + &row_no(1, "Forward") + &row_no(2, "forward"))).unwrap();
        assert!(s.contains("  forward: 2 of 2"), "{s}");
        let e = summary(&(HEAD.to_string() + &row_no(1, "back") + &row_no(1, "back"))).unwrap_err();
        assert_eq!(
            e,
            "line 3: same participant_id, type and trial_no as line 2"
        );
    }

    #[test]
    fn bad_rows_are_reported() {
        let bad = |r: String| summary(&(HEAD.to_string() + &r)).unwrap_err();
        assert_eq!(
            bad(row("P1", "fall", "back", 2, "")),
            "line 2: detected must be 1 or 0, not `2`"
        );
        assert_eq!(
            bad(row("P1", "jump", "", 1, "")),
            "line 2: unknown type `jump`"
        );
        for d in ["fast", "inf", "NaN", "-50"] {
            assert_eq!(
                bad(row("P1", "fall", "back", 1, d)),
                format!("line 2: detect_delay_ms `{d}` is not a number of ms >= 0")
            );
        }
        assert_eq!(
            bad(row("", "fall", "back", 1, "")),
            "line 2: participant_id is empty"
        );
        // The line number counts blank lines too.
        assert_eq!(
            summary(&(HEAD.to_string() + "\n" + &row("P1", "jump", "", 1, ""))).unwrap_err(),
            "line 3: unknown type `jump`"
        );
        assert_eq!(
            summary("date,type\n").unwrap_err(),
            "column `direction` is missing"
        );
    }
}
