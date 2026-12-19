// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `latency-summary`: totals of the fall-to-SMS test (docs/test-protocols/05-call-latency.md)
//! from `tests/latency/call_latency.csv`, for all runs and per network condition: SMS and call
//! delivery with the exact 95 % interval, SMS latency median / 95th percentile / max, and the
//! share of runs with the SMS within 60 s, where a failed SMS counts as late (step 5 of the
//! protocol: a failure is recorded, never dropped). Which statistic is compared with the 60 s
//! target is the team's choice (protocol note); all of them are printed.

use crate::csv::{Table, flag, non_negative};
use crate::stats::{Count, median, quantile};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Target from the protocol: fall to SMS, the 30 s countdown included.
const LIMIT_S: f64 = 60.0;

/// Below this many values the 95th percentile is not printed: it would only repeat the max.
const P95_MIN: usize = 20;

#[derive(Default)]
struct Group {
    sms: Count,
    in_time: Count,
    call: Count,
    coords: Count,
    sms_s: Vec<f64>,
    call_s: Vec<f64>,
}

impl Group {
    fn write(&self, out: &mut String, title: &str) {
        let _ = writeln!(out, "{title}: {} runs", self.sms.total);
        let _ = writeln!(out, "  SMS delivered: {}", self.sms.line());
        let _ = writeln!(
            out,
            "  SMS within {LIMIT_S:.0} s (a failed SMS counts as late): {}",
            self.in_time.line()
        );
        let _ = writeln!(
            out,
            "  SMS latency, delivered only: {}",
            spread(&self.sms_s, true)
        );
        let _ = writeln!(out, "  call received: {}", self.call.line());
        let _ = writeln!(
            out,
            "  call latency, received only: {}",
            spread(&self.call_s, false)
        );
        if self.coords.total > 0 {
            let _ = writeln!(
                out,
                "  coordinates in delivered SMS: {}",
                self.coords.line()
            );
        }
    }
}

fn spread(v: &[f64], p95: bool) -> String {
    match (median(v), v.iter().copied().reduce(f64::max)) {
        (Some(m), Some(max)) => {
            let mid = match quantile(v, 0.95) {
                Some(q) if p95 && v.len() >= P95_MIN => format!(", 95th percentile {q:.1} s"),
                _ if p95 => format!(", no 95th percentile below {P95_MIN} values"),
                _ => String::new(),
            };
            format!("median {m:.1} s{mid}, max {max:.1} s (n = {})", v.len())
        }
        _ => "no values".to_string(),
    }
}

/// Run numbers missing from 1..=max, when every run_no of the series is a whole number.
fn gaps(nums: &[u64]) -> Vec<u64> {
    let max = nums.iter().copied().max().unwrap_or(0);
    (1..=max).filter(|n| !nums.contains(n)).collect()
}

/// Summary text of the CSV, or what is wrong with it.
pub fn summary(text: &str) -> Result<String, String> {
    let t = Table::parse(text)?;
    let (date, cond, run, sms_s, call_s, sms_ok, call_ok, coords) = (
        t.column("date")?,
        t.column("network_condition")?,
        t.column("run_no")?,
        t.column("latency_sms_s")?,
        t.column("latency_call_s")?,
        t.column("sms_ok")?,
        t.column("call_ok")?,
        t.column("coords_in_sms")?,
    );
    let mut all = Group::default();
    let mut by_cond: BTreeMap<String, Group> = BTreeMap::new();
    let mut seen: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    // (date, condition) -> run numbers, or None once a run_no is not a whole number.
    let mut series: BTreeMap<(String, String), Option<Vec<u64>>> = BTreeMap::new();
    let mut no_run_no = 0u32;
    let mut ignored = 0u32;
    for (line, row) in t.rows() {
        let line = *line;
        let condition = row[cond].trim().to_lowercase();
        let day = row[date].trim().to_string();
        let no = row[run].trim();
        if no.is_empty() {
            no_run_no += 1;
        } else {
            let key = (day.clone(), condition.clone(), no.to_string());
            if let Some(first) = seen.insert(key, line) {
                return Err(format!(
                    "line {line}: same date, network_condition and run_no as line {first}"
                ));
            }
            let s = series
                .entry((day, condition.clone()))
                .or_insert(Some(Vec::new()));
            match (no.parse::<u64>(), s.as_mut()) {
                (Ok(n), Some(v)) => v.push(n),
                _ => *s = None,
            }
        }
        let sent = flag(&row[sms_ok], "sms_ok", line)?;
        let rang = flag(&row[call_ok], "call_ok", line)?;
        let s = if sent {
            Some(non_negative(&row[sms_s], "latency_sms_s", line)?)
        } else {
            ignored += u32::from(!row[sms_s].trim().is_empty());
            None
        };
        let c = if rang {
            Some(non_negative(&row[call_s], "latency_call_s", line)?)
        } else {
            None
        };
        let has_coords = match row[coords].trim() {
            "" => None,
            v if sent => Some(flag(v, "coords_in_sms", line)?),
            _ => None,
        };
        for g in [&mut all, by_cond.entry(condition).or_default()] {
            g.sms.add(sent);
            g.in_time.add(s.is_some_and(|s| s <= LIMIT_S));
            g.call.add(rang);
            g.sms_s.extend(s);
            g.call_s.extend(c);
            if let Some(h) = has_coords {
                g.coords.add(h);
            }
        }
    }
    if all.sms.total == 0 {
        return Err("no runs in the file".into());
    }

    let name = |n: &str| {
        if n.is_empty() {
            "(no network_condition)".to_string()
        } else {
            n.to_string()
        }
    };
    let mut out = String::new();
    if by_cond.len() == 1 {
        let only = by_cond.keys().next().map_or(String::new(), |n| name(n));
        all.write(&mut out, &format!("all runs, network `{only}`"));
    } else {
        all.write(&mut out, "all runs, networks mixed");
        for (n, g) in &by_cond {
            g.write(&mut out, &format!("network `{}`", name(n)));
        }
    }
    for ((day, c), nums) in &series {
        if let Some(missing) = nums.as_deref().map(gaps).filter(|m| !m.is_empty()) {
            let _ = writeln!(
                out,
                "warning: {day}, network `{}`: run_no {missing:?} missing; a failed run must \
                 stay in the table (protocol step 5)",
                name(c)
            );
        }
    }
    if no_run_no > 0 {
        let _ = writeln!(
            out,
            "warning: {no_run_no} rows have no run_no, so duplicates among them are not caught"
        );
    }
    if ignored > 0 {
        let _ = writeln!(
            out,
            "warning: {ignored} rows have sms_ok=0 but a latency_sms_s, which is ignored; \
             a late SMS is sms_ok=1 with its latency"
        );
    }
    let _ = write!(
        out,
        "criteria (protocol 05): fall -> SMS <= {LIMIT_S:.0} s, the 30 s countdown included; \
         failed deliveries are reported separately. Whether the target applies to every run, \
         the median or the 95th percentile is for the team to decide.\n\
         The intervals treat runs as independent; runs in a row with one belt, place and \
         operator are not, so the real uncertainty is wider. The SMS counted here may lack \
         coordinates (see the coordinates line)."
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "date,commit_fw,run_no,network_condition,rssi_csq,t0,t_sms,t_call,latency_sms_s,latency_call_s,sms_ok,call_ok,gps_fix_at_send,coords_in_sms,clock_offset_s,notes\n";

    fn row(no: u32, cond: &str, sms: &str, call: &str, ok: (u8, u8), coords: &str) -> String {
        format!(
            "2027-03-02,abc,{no},{cond},18,,,,{sms},{call},{},{},1,{coords},0.4,\"a, b\"\n",
            ok.0, ok.1
        )
    }

    #[test]
    fn counts_delivery_latency_and_the_60_s_share() {
        let mut csv = HEAD.to_string();
        // good network: 4 delivered, one of them late (61 s)
        csv += &row(1, "Good", "40", "75", (1, 1), "1");
        csv += &row(2, "good", "42", "80", (1, 1), "0");
        csv += &row(3, "good", "44.5", "", (1, 0), "1");
        csv += &row(4, "good", "61", "90", (1, 1), "");
        // weak network: one failure; its latency columns are ignored
        csv += &row(1, "weak", "", "", (0, 0), "1");
        csv += &row(2, "weak", "50", "95", (1, 1), "1");
        let s = summary(&csv).unwrap();
        assert!(s.contains("all runs, networks mixed: 6 runs"), "{s}");
        assert!(s.contains("  SMS delivered: 5 of 6 = 83.3 %"), "{s}");
        // 61 s is late and the failed SMS is late too: 4 of 6
        assert!(
            s.contains("(a failed SMS counts as late): 4 of 6 = 66.7 %"),
            "{s}"
        );
        assert!(
            s.contains(
                "  SMS latency, delivered only: median 44.5 s, no 95th percentile below 20 \
                 values, max 61.0 s (n = 5)"
            ),
            "{s}"
        );
        assert!(s.contains("  call received: 4 of 6"), "{s}");
        assert!(
            s.contains("  call latency, received only: median 85.0 s, max 95.0 s (n = 4)"),
            "{s}"
        );
        assert!(!s.contains("warning"), "{s}");
        // coordinates only over delivered SMS with the column filled in: 3 of 4
        assert!(
            s.contains("  coordinates in delivered SMS: 3 of 4 = 75.0 %"),
            "{s}"
        );
        assert!(s.contains("network `good`: 4 runs"), "{s}");
        assert!(s.contains("network `weak`: 2 runs"), "{s}");
    }

    #[test]
    fn one_condition_is_named_and_the_interval_is_exact() {
        let mut csv = HEAD.to_string();
        for i in 1..=20 {
            let ok = u8::from(i <= 18);
            csv += &row(
                i,
                "good",
                if ok == 1 { "45" } else { "" },
                "70",
                (ok, ok),
                "",
            );
        }
        let s = summary(&csv).unwrap();
        assert!(s.starts_with("all runs, network `good`: 20 runs"), "{s}");
        assert!(!s.contains("\nnetwork `"), "{s}");
        assert!(
            s.contains("no 95th percentile below 20 values, max 45.0 s (n = 18)"),
            "{s}"
        );
        assert!(!s.contains("warning"), "{s}");
        assert!(!s.contains("coordinates in delivered SMS"), "{s}");
        // 18 of 20: Clopper-Pearson 68.3 ... 98.8 % (scipy.stats.beta)
        assert!(
            s.contains("18 of 20 = 90.0 %, 95 % CI 68.3 ... 98.8 %"),
            "{s}"
        );
    }

    #[test]
    fn exactly_60_s_meets_the_target() {
        let csv = HEAD.to_string()
            + &row(1, "good", "60", "", (1, 0), "")
            + &row(2, "good", "60.1", "", (1, 0), "");
        let s = summary(&csv).unwrap();
        assert!(s.contains("counts as late): 1 of 2 = 50.0 %"), "{s}");
    }

    #[test]
    fn the_95th_percentile_needs_20_values() {
        let mut csv = HEAD.to_string();
        for i in 1..=20 {
            csv += &row(i, "good", &format!("{}", 30 + i), "", (1, 0), "");
        }
        let s = summary(&csv).unwrap();
        // type 7 quantile of 31..=50 at 0.95: 49.05, printed as 49.0 (binary rounding)
        assert!(
            s.contains("median 40.5 s, 95th percentile 49.0 s, max 50.0 s (n = 20)"),
            "{s}"
        );
    }

    #[test]
    fn gaps_missing_run_numbers_and_ignored_latencies_are_warned() {
        let mut csv = HEAD.to_string();
        csv += &row(1, "good", "40", "", (1, 0), "");
        csv += &row(3, "good", "41", "", (1, 0), "");
        csv += &row(4, "good", "300", "", (0, 0), "");
        csv += "2027-03-02,abc,,good,18,,,,42,,1,0,1,,0.4,\n";
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("warning: 2027-03-02, network `good`: run_no [2] missing"),
            "{s}"
        );
        assert!(s.contains("warning: 1 rows have no run_no"), "{s}");
        assert!(
            s.contains("warning: 1 rows have sms_ok=0 but a latency_sms_s"),
            "{s}"
        );
        // A run_no that is not a whole number turns the gap check off for its series.
        let csv = HEAD.to_string()
            + &row(1, "good", "40", "", (1, 0), "")
            + &row(3, "good", "41", "", (1, 0), "")
            + "2027-03-02,abc,2b,good,18,,,,42,,1,0,1,,0.4,\n";
        assert!(!summary(&csv).unwrap().contains("missing"));
    }

    #[test]
    fn bad_rows_are_reported() {
        let bad = |r: String| summary(&(HEAD.to_string() + &r)).unwrap_err();
        assert_eq!(
            bad(row(1, "good", "", "", (1, 0), "")),
            "line 2: latency_sms_s `` is not a number >= 0"
        );
        assert_eq!(
            bad(row(1, "good", "40", "-3", (1, 1), "")),
            "line 2: latency_call_s `-3` is not a number >= 0"
        );
        assert_eq!(
            bad(row(1, "good", "40", "", (2, 0), "")),
            "line 2: sms_ok must be 1 or 0, not `2`"
        );
        assert_eq!(
            bad(row(1, "good", "40", "", (1, 0), "y")),
            "line 2: coords_in_sms must be 1 or 0, not `y`"
        );
        assert_eq!(
            bad(row(3, "good", "40", "", (1, 0), "") + &row(3, "GOOD", "41", "", (1, 0), "")),
            "line 3: same date, network_condition and run_no as line 2"
        );
        assert_eq!(summary(HEAD).unwrap_err(), "no runs in the file");
    }
}
