// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `false-alarm-summary`: totals of the wear test (docs/test-protocols/04-false-alarms.md) from
//! `tests/false_alarms/daily.csv`. A false alarm is a started 30 s countdown with no fall, a
//! cancelled one included (the protocol definition). Prints the rate per 4 h on average and per
//! participant (the protocol asks for both), the exact Poisson interval over all hours and the
//! one-sided upper bound (for 0 events it is the rule of three). Which number is compared with
//! the target stays the team's choice; all of them are printed.

use crate::csv::{Table, flag, non_negative};
use crate::stats::{poisson_interval, poisson_upper};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Target from the protocol: at most one false alarm per this many hours.
const PER_H: f64 = 4.0;

/// Wear the protocol plans: 3 volunteers, 4 h each.
const PLAN_PEOPLE: usize = 3;

/// Longer than this is a typo, not a wear session.
const MAX_SESSION_H: f64 = 24.0;

/// `duration_h` and `end_time - start_time` may differ by this much before a warning.
const CLOCK_SLACK_H: f64 = 0.25;

#[derive(Default)]
struct Session {
    first_line: usize,
    hours: f64,
    none_line: Option<usize>,
    events: BTreeMap<u64, usize>,
    alarms: u32,
}

#[derive(Default)]
struct Person {
    name: String,
    hours: f64,
    alarms: u32,
    cancelled: u32,
    falls: u32,
}

fn per_4h(k: f64, hours: f64) -> f64 {
    k / hours * PER_H
}

/// A rate per 4 h with as many decimals as it takes for the printed number to sit on the same
/// side of 1 as the real one (1.0002 is not printed as "1.00" next to "above the target").
fn rate(x: f64) -> String {
    for d in [2, 4, 6] {
        let shown = format!("{x:.d$}");
        let back: f64 = shown.parse().unwrap_or(x);
        if (back <= 1.0) == (x <= 1.0) && (back == 1.0) == (x == 1.0) {
            return shown;
        }
    }
    format!("{x:e}")
}

/// Minutes since midnight of `H:MM` or `H:MM:SS`, so that "9:00" and "09:00" are one time.
fn minutes(t: &str) -> Option<u32> {
    let mut it = t.trim().split(':');
    let h: u32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let s: u32 = it.next().map_or(Some(0), |s| s.parse().ok())?;
    (h < 24 && m < 60 && s < 60 && it.next().is_none()).then_some(h * 60 + m)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// Summary text of the CSV, or what is wrong with it.
pub fn summary(text: &str) -> Result<String, String> {
    let t = Table::parse(text)?;
    let (date, who, start, end, dur, no, kind, cancel) = (
        t.column("date")?,
        t.column("participant_id")?,
        t.column("start_time")?,
        t.column("end_time")?,
        t.column("duration_h")?,
        t.column("event_no")?,
        t.column("event_type")?,
        t.column("cancelled_by_user")?,
    );
    let mut sessions: BTreeMap<(String, String, String), Session> = BTreeMap::new();
    let mut people: BTreeMap<String, Person> = BTreeMap::new();
    let mut warnings = Vec::new();
    for (line, row) in t.rows() {
        let line = *line;
        let name = row[who].trim();
        let id = name.to_lowercase();
        if id.is_empty() {
            return Err(format!("line {line}: participant_id is empty"));
        }
        let hours = non_negative(&row[dur], "duration_h", line)?;
        if hours == 0.0 || hours > MAX_SESSION_H {
            return Err(format!(
                "line {line}: duration_h {hours} is not between 0 and {MAX_SESSION_H} h"
            ));
        }
        let from = row[start].trim();
        let from_key = minutes(from).map_or(from.to_string(), |m| format!("{m:04}"));
        let key = (id.clone(), row[date].trim().to_string(), from_key);
        let new = !sessions.contains_key(&key);
        let s = sessions.entry(key).or_insert_with(|| Session {
            first_line: line,
            hours,
            ..Session::default()
        });
        if s.hours != hours {
            return Err(format!(
                "line {line}: duration_h {hours} differs from line {} of the same wear session \
                 (participant, date, start_time)",
                s.first_line
            ));
        }
        if new && let (Some(a), Some(b)) = (minutes(from), minutes(&row[end])) {
            let clock = f64::from((b + 24 * 60 - a) % (24 * 60)) / 60.0;
            if (clock - hours).abs() > CLOCK_SLACK_H {
                warnings.push(format!(
                    "warning: line {line}: end_time - start_time is {clock:.2} h, duration_h is \
                     {hours}"
                ));
            }
        }
        let n: u64 = row[no]
            .trim()
            .parse()
            .map_err(|_| format!("line {line}: event_no `{}` is not a whole number", row[no]))?;
        let p = people.entry(id).or_insert_with(|| Person {
            name: name.to_string(),
            ..Person::default()
        });
        match row[kind].trim().to_lowercase().as_str() {
            "none" => {
                if n != 0 {
                    return Err(format!("line {line}: a `none` row has event_no 0, not {n}"));
                }
                if let Some(first) = s.none_line.replace(line) {
                    return Err(format!(
                        "line {line}: second `none` row, first on line {first}"
                    ));
                }
            }
            k @ ("false_alarm" | "true_fall") => {
                if n == 0 {
                    return Err(format!("line {line}: event_no 0 is only for `none` rows"));
                }
                if let Some(first) = s.events.insert(n, line) {
                    return Err(format!(
                        "line {line}: event_no {n} repeats line {first} of the same wear session"
                    ));
                }
                if k == "false_alarm" {
                    s.alarms += 1;
                    p.alarms += 1;
                    p.cancelled += u32::from(flag(&row[cancel], "cancelled_by_user", line)?);
                } else {
                    p.falls += 1;
                }
            }
            other => {
                return Err(format!(
                    "line {line}: event_type `{other}` is not false_alarm, true_fall or none"
                ));
            }
        }
    }
    if sessions.is_empty() {
        return Err("no wear sessions in the file".to_string());
    }
    let mut per_day: BTreeMap<(String, String), u32> = BTreeMap::new();
    let mut worst_session = (0.0_f64, String::new());
    for ((id, day, _), s) in &sessions {
        let p = people.get_mut(id).expect("every session has a person");
        p.hours += s.hours;
        let at = format!("`{}`, line {}", p.name, s.first_line);
        if let (Some(none), Some((_, ev))) = (s.none_line, s.events.iter().next()) {
            return Err(format!(
                "line {none}: `none` row in a wear session that has events (line {ev})"
            ));
        }
        let r = per_4h(f64::from(s.alarms), s.hours);
        if r > worst_session.0 || worst_session.1.is_empty() {
            worst_session = (r, at.clone());
        }
        *per_day.entry((id.clone(), day.clone())).or_default() += 1;
        let max = s.events.keys().copied().max().unwrap_or(0);
        let missing: Vec<u64> = (1..=max).filter(|n| !s.events.contains_key(n)).collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "warning: session {at}: event_no {missing:?} missing; every started countdown \
                 stays in the table"
            ));
        }
        if s.hours < PER_H {
            warnings.push(format!(
                "warning: session {at} is {} h, shorter than the planned {PER_H} h",
                s.hours
            ));
        }
    }
    for ((id, day), n) in per_day {
        if n > 1 {
            warnings.push(format!(
                "warning: `{}` has {n} sessions on {day}; check that start_time is written the \
                 same way in all rows of one session",
                people[&id].name
            ));
        }
    }
    let hours: f64 = people.values().map(|p| p.hours).sum();
    let k: u32 = people.values().map(|p| p.alarms).sum();
    let cancelled: u32 = people.values().map(|p| p.cancelled).sum();
    let falls: u32 = people.values().map(|p| p.falls).sum();
    if people.len() != PLAN_PEOPLE || hours < PER_H * PLAN_PEOPLE as f64 {
        warnings.push(format!(
            "warning: the protocol plans {PLAN_PEOPLE} participants x {PER_H} h = {} h",
            PER_H * PLAN_PEOPLE as f64
        ));
    }
    let (lo, hi) = poisson_interval(k, 0.05);
    let (lo, hi) = (per_4h(lo, hours), per_4h(hi, hours));
    let up_mean = poisson_upper(k, 0.05);
    let up = per_4h(up_mean, hours);
    let mean = per_4h(f64::from(k), hours);

    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}, {hours:.2} h of wear, {}",
        plural(people.len(), "participant"),
        plural(sessions.len(), "session")
    );
    let _ = writeln!(
        out,
        "false alarms (started countdowns, cancelled included): {k} = {} per 4 h",
        rate(mean)
    );
    let _ = writeln!(out, "  cancelled with \"I am OK\": {cancelled} of {k}");
    let _ = writeln!(
        out,
        "  exact 95 % interval (Poisson, two-sided): {} to {} per 4 h",
        rate(lo),
        rate(hi)
    );
    let _ = writeln!(out, "  one-sided 95 % upper bound: {} per 4 h", rate(up));
    let _ = writeln!(out, "true falls during wear (not false alarms): {falls}");
    let _ = writeln!(out, "per participant (all sessions pooled):");
    let mut worst: Option<(f64, &Person)> = None;
    for p in people.values() {
        let r = per_4h(f64::from(p.alarms), p.hours);
        if p.alarms > 0 && worst.is_none_or(|(w, _)| r > w) {
            worst = Some((r, p));
        }
        let _ = writeln!(
            out,
            "  {}: {} in {:.2} h = {} per 4 h, {} cancelled",
            p.name,
            p.alarms,
            p.hours,
            rate(r),
            p.cancelled
        );
    }
    let side = |x: f64| {
        if x <= 1.0 {
            "point estimate within the target"
        } else {
            "point estimate above the target"
        }
    };
    let _ = writeln!(out, "target <= 1 per 4 h:");
    let _ = writeln!(out, "  average {} ({})", rate(mean), side(mean));
    match worst {
        Some((r, p)) => {
            let _ = writeln!(
                out,
                "  worst participant `{}`: {} in {:.2} h = {} ({})",
                p.name,
                p.alarms,
                p.hours,
                rate(r),
                side(r)
            );
        }
        None => {
            let _ = writeln!(out, "  worst participant: none had a false alarm");
        }
    }
    if worst_session.0 > 0.0 {
        let _ = writeln!(
            out,
            "  worst single session {}: {} per 4 h",
            worst_session.1,
            rate(worst_session.0)
        );
    }
    let _ = writeln!(
        out,
        "  {}",
        if up <= 1.0 {
            "one-sided 95 % bound within the target: the data show the rate is within it"
        } else if lo > 1.0 {
            "lower end of the interval above the target: the data show the rate is above it"
        } else {
            "the data cannot exclude a rate above the target"
        }
    );
    if up > 1.0 {
        let _ = writeln!(
            out,
            "  with {k} false alarms the bound reaches the target from {:.2} h of wear",
            up_mean * PER_H
        );
    }
    if k > 0 {
        let _ = writeln!(
            out,
            "  the protocol asks to record and explain the cause of every false alarm \
             (activity_at_event)"
        );
    }
    let _ = writeln!(
        out,
        "caveat: few people and hours; the interval treats alarms as a steady Poisson process, \
         while a single person or activity can cause several; volunteers are not people with \
         Parkinson's disease"
    );
    for w in warnings {
        let _ = writeln!(out, "{w}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "date,commit_fw,model_version,participant_id,start_time,end_time,\
duration_h,activity_summary,event_no,event_time,event_type,cancelled_by_user,activity_at_event,\
notes\n";

    fn row(who: &str, hours: &str, no: u32, kind: &str, cancel: &str) -> String {
        format!(
            "2027-03-01,abc,0.4,{who},09:00,13:00,{hours},walk,{no},10:00,{kind},{cancel},stairs,\n"
        )
    }

    fn at(who: &str, day: &str, from: &str, to: &str, hours: &str, no: u32, kind: &str) -> String {
        let cancel = if kind == "false_alarm" { "1" } else { "" };
        format!("{day},abc,0.4,{who},{from},{to},{hours},walk,{no},,{kind},{cancel},,\n")
    }

    #[test]
    fn zero_alarms_in_12_h_is_the_rule_of_three() {
        let csv = HEAD.to_string()
            + &row("P1", "4", 0, "none", "")
            + &row("P2", "4", 0, "none", "")
            + &row("P3", "4", 0, "none", "");
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("3 participants, 12.00 h of wear, 3 sessions"),
            "{s}"
        );
        assert!(s.contains("cancelled included): 0 = 0.00 per 4 h"), "{s}");
        // -ln(0.05) / 12 h * 4 h = 0.9986
        assert!(
            s.contains("one-sided 95 % upper bound: 0.9986 per 4 h"),
            "{s}"
        );
        assert!(s.contains("0.00 to 1.23 per 4 h"), "{s}");
        assert!(
            s.contains("worst participant: none had a false alarm"),
            "{s}"
        );
        assert!(s.contains("the data show the rate is within it"), "{s}");
        assert!(!s.contains("worst single session"), "{s}");
        assert!(!s.contains("explain the cause"), "{s}");
        assert!(!s.contains("warning"), "{s}");
    }

    #[test]
    fn a_bound_just_above_1_is_not_printed_as_1_00() {
        let csv = HEAD.to_string()
            + &row("P1", "4", 0, "none", "")
            + &row("P2", "4", 0, "none", "")
            + &at("P3", "2027-03-01", "09:00", "12:59", "3.98", 0, "none");
        let s = summary(&csv).unwrap();
        // 2.995732 / 11.98 * 4 = 1.000245
        assert!(
            s.contains("one-sided 95 % upper bound: 1.0002 per 4 h"),
            "{s}"
        );
        assert!(
            s.contains("the data cannot exclude a rate above the target"),
            "{s}"
        );
        // chi2.ppf(.95, 2) / 2 * 4 = 11.9829
        assert!(
            s.contains("with 0 false alarms the bound reaches the target from 11.98 h"),
            "{s}"
        );
        assert!(
            s.contains("warning: session `P3`, line 4 is 3.98 h, shorter"),
            "{s}"
        );
        assert!(
            s.contains("warning: the protocol plans 3 participants x 4 h = 12 h"),
            "{s}"
        );
        assert_eq!(rate(1.0000125), "1.000012");
        assert_eq!(rate(1.0), "1.00");
        assert_eq!(rate(0.999999), "0.999999");
    }

    #[test]
    fn counts_rates_cancels_and_the_worst_participant() {
        let csv = HEAD.to_string()
            + &row("P1", "4", 1, "false_alarm", "1")
            + &row("P1", "4", 2, "false_alarm", "0")
            + &row("Anna", "4", 1, "true_fall", "")
            + &row("P3", "4", 0, "none", "");
        let s = summary(&csv).unwrap();
        assert!(s.contains("cancelled included): 2 = 0.67 per 4 h"), "{s}");
        assert!(s.contains("cancelled with \"I am OK\": 1 of 2"), "{s}");
        assert!(
            s.contains("true falls during wear (not false alarms): 1"),
            "{s}"
        );
        assert!(
            s.contains("  P1: 2 in 4.00 h = 2.00 per 4 h, 1 cancelled"),
            "{s}"
        );
        assert!(
            s.contains("  Anna: 0 in 4.00 h = 0.00 per 4 h, 0 cancelled"),
            "{s}"
        );
        assert!(
            s.contains("  average 0.67 (point estimate within the target)"),
            "{s}"
        );
        assert!(
            s.contains("worst participant `P1`: 2 in 4.00 h = 2.00 (point estimate above"),
            "{s}"
        );
        assert!(
            s.contains("worst single session `P1`, line 2: 2.00 per 4 h"),
            "{s}"
        );
        // scipy: chi2.ppf(.025, 4)/2 = 0.242209, chi2.ppf(.975, 6)/2 = 7.224688, over 12 h
        assert!(s.contains("0.08 to 2.41 per 4 h"), "{s}");
        assert!(
            s.contains("the data cannot exclude a rate above the target"),
            "{s}"
        );
        // chi2.ppf(.95, 6) / 2 * 4 = 25.18
        assert!(
            s.contains("with 2 false alarms the bound reaches the target from 25.18 h"),
            "{s}"
        );
        assert!(s.contains("explain the cause"), "{s}");
        assert!(!s.contains("warning"), "{s}");
    }

    #[test]
    fn many_alarms_show_the_rate_is_above_the_target() {
        let mut csv = HEAD.to_string();
        for i in 1..=10 {
            csv += &row("P1", "4", i, "false_alarm", "0");
        }
        let s = summary(&csv).unwrap();
        // chi2.ppf(.025, 20) / 2 / 4 h * 4 h = 4.80 > 1
        assert!(s.contains("the data show the rate is above it"), "{s}");
    }

    #[test]
    fn exactly_one_per_4_h_meets_the_target() {
        let csv = HEAD.to_string() + &row("P1", "4", 1, "false_alarm", "1");
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("  average 1.00 (point estimate within the target)"),
            "{s}"
        );
        assert!(
            s.contains("4.00 h = 1.00 (point estimate within the target)"),
            "{s}"
        );
        assert!(s.contains("explain the cause"), "{s}");
    }

    #[test]
    fn hours_add_up_and_the_worst_session_is_shown() {
        let csv = HEAD.to_string()
            + &at("P1", "2027-03-01", "09:00", "13:00", "4", 1, "false_alarm")
            + &at("P1", "2027-03-01", "9:00", "13:00", "4", 2, "false_alarm")
            + &at("P1", "2027-03-02", "09:00", "13:00", "4", 0, "none")
            + &at("P1", "2027-03-03", "22:00", "02:00", "4", 0, "none");
        let s = summary(&csv).unwrap();
        // "9:00" and "09:00" are one session
        assert!(
            s.contains("1 participant, 12.00 h of wear, 3 sessions"),
            "{s}"
        );
        assert!(s.contains("  P1: 2 in 12.00 h = 0.67 per 4 h"), "{s}");
        assert!(
            s.contains("worst single session `P1`, line 2: 2.00 per 4 h"),
            "{s}"
        );
        assert!(!s.contains("end_time - start_time"), "{s}");
    }

    #[test]
    fn suspicious_sessions_are_warned() {
        let csv = HEAD.to_string()
            + &at("P1", "2027-03-01", "09:00", "13:00", "4", 1, "false_alarm")
            + &at("P1", "2027-03-01", "09:00", "13:00", "4", 3, "false_alarm")
            + &at("P1", "2027-03-01", "14:00", "16:00", "4", 0, "none");
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("warning: session `P1`, line 2: event_no [2] missing"),
            "{s}"
        );
        assert!(
            s.contains("warning: line 4: end_time - start_time is 2.00 h, duration_h is 4"),
            "{s}"
        );
        assert!(
            s.contains("warning: `P1` has 2 sessions on 2027-03-01"),
            "{s}"
        );
    }

    #[test]
    fn times_are_read_with_or_without_seconds() {
        assert_eq!(minutes("9:05"), Some(545));
        assert_eq!(minutes(" 09:05:30 "), Some(545));
        assert_eq!(minutes("24:00"), None);
        assert_eq!(minutes("9.05"), None);
        assert_eq!(minutes("9:05:00:1"), None);
    }

    #[test]
    fn bad_tables_are_reported() {
        let cases = [
            (String::new(), "no wear sessions"),
            (
                row("", "4", 0, "none", ""),
                "line 2: participant_id is empty",
            ),
            (
                row("P1", "0", 0, "none", ""),
                "line 2: duration_h 0 is not between 0 and 24 h",
            ),
            (
                row("P1", "40", 0, "none", ""),
                "line 2: duration_h 40 is not between",
            ),
            (row("P1", "\"4,5\"", 0, "none", ""), "decimal separator"),
            (
                row("P1", "4", 1, "none", ""),
                "line 2: a `none` row has event_no 0, not 1",
            ),
            (
                row("P1", "4", 0, "false_alarm", "1"),
                "line 2: event_no 0 is only for `none`",
            ),
            (row("P1", "4", 1, "fall", ""), "line 2: event_type `fall`"),
            (
                row("P1", "4", 1, "false_alarm", ""),
                "line 2: cancelled_by_user",
            ),
            (
                row("P1", "4", 1, "false_alarm", "1") + &row("P1", "5", 2, "false_alarm", "1"),
                "line 3: duration_h 5 differs from line 2",
            ),
            (
                row("P1", "4", 1, "false_alarm", "1") + &row("P1", "4", 1, "true_fall", ""),
                "line 3: event_no 1 repeats line 2",
            ),
            (
                row("P1", "4", 0, "none", "") + &row("P1", "4", 0, "none", ""),
                "line 3: second `none` row, first on line 2",
            ),
            (
                row("P1", "4", 0, "none", "") + &row("P1", "4", 1, "false_alarm", "0"),
                "line 2: `none` row in a wear session that has events (line 3)",
            ),
        ];
        for (body, want) in cases {
            let err = summary(&(HEAD.to_string() + &body)).unwrap_err();
            assert!(err.contains(want), "{want}: {err}");
        }
    }
}
