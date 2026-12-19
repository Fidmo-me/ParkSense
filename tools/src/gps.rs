// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `gps-summary`: totals of the GPS test (docs/test-protocols/06-gps.md) from
//! `tests/gps/gps_fixes.csv`. Takes the team's `error_m` (distance to the reference point; the
//! protocol leaves the haversine code to the team) and prints, per place type, the error median,
//! 95th percentile and max, the share of fixes within 20 m and the attempts without a fix; then
//! the time to first fix per start type. The 20 m target is for the open street only; the
//! statistic compared with it is the team's choice (the protocol recommends the 95th percentile).

use crate::csv::{Table, non_negative};
use crate::stats::{Count, median, quantile};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Target from the protocol: error on the open street.
const LIMIT_M: f64 = 20.0;

/// Fixes per place the protocol asks for (step 4); below this the 95th percentile is
/// dominated by the top one or two values and is not printed.
const P95_MIN: usize = 20;

fn spread(v: &[f64], unit: &str) -> String {
    match (median(v), v.iter().copied().reduce(f64::max)) {
        (Some(m), Some(max)) => {
            let mid = match quantile(v, 0.95) {
                Some(q) if v.len() >= P95_MIN => format!(", 95th percentile {q:.2} {unit}"),
                _ => format!(", no 95th percentile below {P95_MIN} values"),
            };
            format!(
                "median {m:.2} {unit}{mid}, max {max:.2} {unit} (n = {})",
                v.len()
            )
        }
        _ => "no values".to_string(),
    }
}

#[derive(Default)]
struct Place {
    errors: Vec<f64>,
    within: Count,
    no_fix: u32,
    ref_acc: f64,
}

/// First line, ttff_s and "had a failed attempt" of one start (date, place, start_type).
type Group = (usize, Option<f64>, bool);

#[derive(Default)]
struct Start {
    ttff: Vec<f64>,
    without: u32,
    no_fix: u32,
}

/// Summary text of the CSV, or what is wrong with it.
pub fn summary(text: &str) -> Result<String, String> {
    let t = Table::parse(text)?;
    let c = |n: &str| t.column(n);
    let (date, place, ptype, start, fix_no, ttff) = (
        c("date")?,
        c("place")?,
        c("place_type")?,
        c("start_type")?,
        c("fix_no")?,
        c("ttff_s")?,
    );
    let (ref_lat, ref_lon, ref_acc, lat, lon, error, sats, hdop, notes) = (
        c("ref_lat_e7")?,
        c("ref_lon_e7")?,
        c("ref_accuracy_m")?,
        c("lat_e7")?,
        c("lon_e7")?,
        c("error_m")?,
        c("sats")?,
        c("hdop")?,
        c("notes")?,
    );
    let mut places: BTreeMap<String, Place> = BTreeMap::new();
    let mut groups: BTreeMap<(String, String, String), Group> = BTreeMap::new();
    let mut place_kind: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut per_place: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: BTreeMap<(String, String, String, u64), usize> = BTreeMap::new();
    let (mut blank, mut no_fix_no) = (0u32, 0u32);
    for (line, row) in t.rows() {
        let line = *line;
        let set = |i: usize| !row[i].trim().is_empty();
        if ![lat, lon, error, sats, hdop, ttff, notes]
            .iter()
            .any(|&i| set(i))
        {
            blank += 1;
            continue;
        }
        let kind = row[ptype].trim().to_lowercase();
        let where_ = row[place].trim().to_lowercase();
        let start_type = row[start].trim().to_lowercase();
        for (v, col) in [
            (&kind, "place_type"),
            (&where_, "place"),
            (&start_type, "start_type"),
        ] {
            if v.is_empty() {
                return Err(format!("line {line}: {col} is empty"));
            }
        }
        let (k0, l0) = place_kind
            .entry(where_.clone())
            .or_insert((kind.clone(), line))
            .clone();
        if k0 != kind {
            return Err(format!(
                "line {line}: place `{where_}` is `{kind}` here and `{k0}` on line {l0}"
            ));
        }
        let day = row[date].trim().to_string();
        match row[fix_no].trim().parse::<u64>() {
            Ok(n) => {
                let key = (day.clone(), where_.clone(), start_type.clone(), n);
                if let Some(first) = seen.insert(key, line) {
                    return Err(format!(
                        "line {line}: same date, place, start_type and fix_no as line {first}; \
                         number the fixes of one day, place and start type continuously"
                    ));
                }
            }
            Err(_) if row[fix_no].trim().is_empty() => no_fix_no += 1,
            Err(_) => {
                return Err(format!(
                    "line {line}: fix_no `{}` is not a whole number",
                    row[fix_no]
                ));
            }
        }
        let fixed = set(error);
        let g = groups
            .entry((day, where_.clone(), start_type))
            .or_insert((line, None, false));
        g.2 |= !fixed;
        if set(ttff) {
            if !fixed {
                return Err(format!(
                    "line {line}: ttff_s in a row without a fix; leave it empty and write the \
                     timeout in notes"
                ));
            }
            if g.1.is_some() {
                return Err(format!(
                    "line {line}: second ttff_s in the start of line {}; write it once per start",
                    g.0
                ));
            }
            g.1 = Some(non_negative(&row[ttff], "ttff_s", line)?);
        }
        let p = places.entry(kind).or_default();
        if fixed {
            for (i, col) in [
                (lat, "lat_e7"),
                (lon, "lon_e7"),
                (ref_lat, "ref_lat_e7"),
                (ref_lon, "ref_lon_e7"),
            ] {
                if !set(i) {
                    return Err(format!("line {line}: error_m is set but {col} is empty"));
                }
            }
            p.ref_acc = p
                .ref_acc
                .max(non_negative(&row[ref_acc], "ref_accuracy_m", line)?);
            let m = non_negative(&row[error], "error_m", line)?;
            p.errors.push(m);
            p.within.add(m <= LIMIT_M);
            *per_place.entry(where_).or_default() += 1;
        } else if set(lat) || set(lon) {
            return Err(format!(
                "line {line}: coordinates are set but error_m is empty; fill error_m, or clear \
                 the coordinates of an attempt without a fix"
            ));
        } else {
            p.no_fix += 1;
        }
    }
    if places.is_empty() {
        return Err("no fixes in the file".to_string());
    }
    let mut starts: BTreeMap<String, Start> = BTreeMap::new();
    for ((_, _, st), (_, tt, failed)) in &groups {
        let s = starts.entry(st.clone()).or_default();
        match tt {
            Some(v) => s.ttff.push(*v),
            None => s.without += 1,
        }
        s.no_fix += u32::from(*failed);
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "position error by place type (the {LIMIT_M:.0} m target is for the open street only; \
         compared unrounded):"
    );
    for (kind, p) in &places {
        let _ = writeln!(out, "  {kind}: {}", spread(&p.errors, "m"));
        let _ = writeln!(
            out,
            "    within {LIMIT_M:.0} m: {} of fixes; {} attempts, {} without a fix; reference \
             accuracy up to {:.1} m",
            p.within.line(),
            p.errors.len() as u32 + p.no_fix,
            p.no_fix,
            p.ref_acc
        );
    }
    let _ = writeln!(
        out,
        "time to first fix by start type (one value per start):"
    );
    for (kind, s) in &starts {
        let _ = writeln!(
            out,
            "  {kind}: {}; starts without ttff_s: {}, starts with a failed attempt: {}",
            spread(&s.ttff, "s"),
            s.without,
            s.no_fix
        );
    }
    let _ = writeln!(
        out,
        "target: error <= {LIMIT_M:.0} m on the open street; say which statistic is compared \
         (the protocol recommends the 95th percentile). Even {P95_MIN} of {P95_MIN} fixes within \
         {LIMIT_M:.0} m does not show the 95th percentile is within it at 95 % confidence (lower \
         end 83.2 %). Consecutive fixes at one place are not independent; the reference point \
         has its own error"
    );
    for (pl, n) in &per_place {
        if *n < P95_MIN {
            let _ = writeln!(
                out,
                "warning: place `{pl}` has {n} fixes; the protocol asks for at least {P95_MIN}"
            );
        }
    }
    if blank > 0 {
        let _ = writeln!(
            out,
            "warning: {blank} rows with no measurement at all were skipped (template rows?)"
        );
    }
    if no_fix_no > 0 {
        let _ = writeln!(
            out,
            "warning: {no_fix_no} rows have no fix_no, so duplicates among them are not caught"
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "date,commit_fw,place,place_type,start_type,ref_lat_e7,ref_lon_e7,\
ref_accuracy_m,fix_no,ttff_s,lat_e7,lon_e7,error_m,sats,hdop,weather,notes\n";

    fn row(place: &str, kind: &str, start: &str, no: &str, ttff: &str, err: &str) -> String {
        let (lat, lon, sats) = if err.is_empty() {
            ("", "", "0")
        } else {
            ("431234567", "769000010", "9")
        };
        format!(
            "2027-03-01,abc,{place},{kind},{start},431234500,769000000,3,{no},{ttff},{lat},{lon},{err},{sats},0.9,clear,\n"
        )
    }

    #[test]
    fn errors_per_place_type_and_one_ttff_per_start() {
        let csv = HEAD.to_string()
            + &row("yard", "street", "cold", "1", "41.5", "8")
            + &row("yard", "street", "cold", "2", "", "20")
            + &row("yard", "street", "cold", "3", "", "20.04")
            + &row("yard", "street", "warm", "1", "", "12")
            + &row("hall", "window", "cold", "1", "", "");
        let s = summary(&csv).unwrap();
        assert!(
            s.contains(
                "  street: median 16.00 m, no 95th percentile below 20 values, max 20.04 m (n = 4)"
            ),
            "{s}"
        );
        assert!(s.contains("within 20 m: 3 of 4 = 75.0 %"), "{s}");
        assert!(
            s.contains("of fixes; 4 attempts, 0 without a fix; reference accuracy up to 3.0 m"),
            "{s}"
        );
        assert!(
            s.contains(
                "  window: no values\n    within 20 m: no rows of fixes; 1 attempts, 1 without"
            ),
            "{s}"
        );
        assert!(s.contains("  cold: median 41.50 s, no 95th percentile below 20 values, max 41.50 s (n = 1); starts without ttff_s: 1, starts with a failed attempt: 1"), "{s}");
        assert!(
            s.contains(
                "  warm: no values; starts without ttff_s: 1, starts with a failed attempt: 0"
            ),
            "{s}"
        );
        assert!(s.contains("warning: place `yard` has 4 fixes"), "{s}");
    }

    #[test]
    fn the_95th_percentile_needs_20_values_and_blank_rows_are_skipped() {
        let mut csv = HEAD.to_string();
        for i in 1..=20 {
            csv += &row("yard", "street", "warm", &i.to_string(), "", &i.to_string());
        }
        csv += "2027-03-01,abc,yard,street,warm,431234500,769000000,3,21,,,,,,,,\n";
        csv += &row("yard", "street", "warm", "", "", "5");
        let s = summary(&csv).unwrap();
        assert!(
            s.contains("95th percentile 19.00 m, max 20.00 m (n = 21)"),
            "{s}"
        );
        assert!(
            s.contains("warning: 1 rows with no measurement at all were skipped"),
            "{s}"
        );
        assert!(s.contains("warning: 1 rows have no fix_no"), "{s}");
        assert!(!s.contains("warning: place"), "{s}");
    }

    #[test]
    fn bad_tables_are_reported() {
        let r = |no: &str, err: &str| row("yard", "street", "cold", no, "", err);
        let cases = [
            (String::new(), "no fixes"),
            (
                row("yard", "", "cold", "1", "", "5"),
                "line 2: place_type is empty",
            ),
            (
                row("yard", "street", "", "1", "", "5"),
                "line 2: start_type is empty",
            ),
            (r("1", "-3"), "line 2: error_m `-3`"),
            (r("x", "3"), "line 2: fix_no `x`"),
            (
                row("yard", "street", "cold", "1", "300", ""),
                "line 2: ttff_s in a row without a fix",
            ),
            (
                row("yard", "street", "cold", "1", "30", "5")
                    + &row("yard", "street", "cold", "2", "30", "5"),
                "line 3: second ttff_s in the start of line 2",
            ),
            (
                r("1", "5").replace(",5,9,", ",,9,"),
                "line 2: coordinates are set but error_m is empty",
            ),
            (
                r("1", "5").replace("769000010", ""),
                "line 2: error_m is set but lon_e7 is empty",
            ),
            (
                r("1", "5") + &row("Yard", "street", "cold", "01", "", "6"),
                "line 3: same date, place, start_type and fix_no as line 2",
            ),
            (
                r("1", "5") + &row("yard", "window", "cold", "2", "", "6"),
                "line 3: place `yard` is `window` here and `street` on line 2",
            ),
        ];
        for (body, want) in cases {
            let err = summary(&(HEAD.to_string() + &body)).unwrap_err();
            assert!(err.contains(want), "{want}: {err}");
        }
    }
}
