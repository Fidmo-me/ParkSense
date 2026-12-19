// AI-DRAFT: written by an AI assistant (Claude Code); the team must review it.
//! Laptop utilities. Implemented: `verify-model <file.psml>` (validates a PSML model file with
//! the same reader the firmware uses and prints its contents and size) and
//! `mat-summary <mat_falls.csv>` (totals of test protocol 03 with 95 % intervals),
//! `latency-summary <call_latency.csv>` (fall-to-SMS totals of test protocol 05).
//! `false-alarm-summary <daily.csv>` (false alarm rate of test protocol 04).
//! `gps-summary <gps_fixes.csv>` (position error and time to first fix of test protocol 06),
//! `battery-summary <summary.csv>` (runtime per load mode of test protocol 07),
//! `read-journal <journal.bin>` (the event journal from a copy of the belt's flash partition).
//! Datasets are converted in `ml/` (Python), not here (decision 45).

mod battery;
mod csv;
mod falsealarm;
mod gps;
mod journal;
mod latency;
mod mat;
mod stats;

use parksense_core::psml::{Dtype, Psml, PsmlError};
use std::process::ExitCode;

/// Human-readable summary of a PSML file, or the reason it was rejected.
fn describe(buf: &[u8]) -> Result<String, PsmlError> {
    let f = Psml::parse(buf)?;
    let mut out = format!(
        "PSML v1: {} tensors, {} test vectors\n",
        f.n_tensors(),
        f.n_vectors()
    );
    let mut weight_bytes = 0usize;
    for t in (0..f.n_tensors()).filter_map(|i| f.tensor(i)) {
        let (dtype, size) = match t.dtype {
            Dtype::Int8 => ("int8", 1),
            Dtype::Int32 => ("int32", 4),
        };
        let dims: Vec<String> = t.dims[..usize::from(t.ndim)]
            .iter()
            .map(u32::to_string)
            .collect();
        weight_bytes += t.len() * size;
        out += &format!(
            "  {:<16} {dtype} [{}]  scale {}  zero_point {}  {} values\n",
            t.name,
            dims.join(", "),
            t.scale,
            t.zero_point,
            t.len()
        );
    }
    for (i, v) in f.vectors().enumerate() {
        out += &format!(
            "  vector {i}: {} inputs -> {} outputs\n",
            v.input_len(),
            v.output_len()
        );
    }
    out += &format!(
        "weights: {weight_bytes} bytes; file: {} bytes ({:.2} KB)",
        buf.len(),
        buf.len() as f64 / 1024.0
    );
    Ok(out)
}

/// Read a CSV test table and summarise it; the text to print and the exit code.
fn csv_report(path: &str, summary: fn(&str) -> Result<String, String>) -> (String, u8) {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => (
            format!("{path}: not UTF-8 text; save it as \"CSV UTF-8\""),
            1,
        ),
        Err(e) => (format!("cannot read {path}: {e}"), 1),
        Ok(text) => match summary(&text) {
            Ok(out) => (out, 0),
            Err(e) => (format!("{path}: {e}"), 1),
        },
    }
}

/// Run with the arguments after the program name; returns the text to print and the exit code.
fn run(args: &[String]) -> (String, u8) {
    const USAGE: &str = "usage: parksense-tools verify-model <file.psml>\n       parksense-tools mat-summary <mat_falls.csv>\n       parksense-tools latency-summary <call_latency.csv>\n       parksense-tools false-alarm-summary <daily.csv>\n       parksense-tools gps-summary <gps_fixes.csv>\n       parksense-tools battery-summary <summary.csv>\n       parksense-tools read-journal <journal.bin>";
    match args {
        [cmd, path] if cmd == "mat-summary" => csv_report(path, mat::summary),
        [cmd, path] if cmd == "latency-summary" => csv_report(path, latency::summary),
        [cmd, path] if cmd == "false-alarm-summary" => csv_report(path, falsealarm::summary),
        [cmd, path] if cmd == "gps-summary" => csv_report(path, gps::summary),
        [cmd, path] if cmd == "battery-summary" => csv_report(path, battery::summary),
        [cmd, path] if cmd == "read-journal" => match std::fs::read(path) {
            Err(e) => (format!("cannot read {path}: {e}"), 1),
            Ok(bytes) => match journal::report(&bytes) {
                Ok(out) => (out, 0),
                Err(e) => (format!("{path}: {e}"), 1),
            },
        },
        [cmd, path] if cmd == "verify-model" => match std::fs::read(path) {
            Err(e) => (format!("cannot read {path}: {e}"), 1),
            Ok(buf) => match describe(&buf) {
                Ok(text) => (text, 0),
                Err(e) => (format!("{path}: not a valid PSML file: {e:?}"), 1),
            },
        },
        _ => (USAGE.to_string(), 2),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (text, code) = run(&args);
    if code == 0 {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &[u8] = include_bytes!("../../firmware/core/testdata/psml_golden.bin");

    #[test]
    fn describes_the_golden_file() {
        let text = describe(GOLDEN).unwrap();
        assert!(
            text.contains("PSML v1: 3 tensors, 2 test vectors"),
            "{text}"
        );
        assert!(text.contains("conv1.w"), "{text}");
        assert!(text.contains("int8 [2, 3]"), "{text}");
        assert!(text.contains("int32 [2]"), "{text}");
        assert!(text.contains("int8 [1, 1, 1, 3]"), "{text}");
        // 6 + 8 + 3 = 17 bytes of weights; the file itself is 276 bytes
        assert!(text.contains("weights: 17 bytes"), "{text}");
        assert!(text.contains("file: 276 bytes (0.27 KB)"), "{text}");
    }

    #[test]
    fn reports_a_damaged_file() {
        let mut bad = GOLDEN.to_vec();
        bad[100] ^= 1;
        assert_eq!(describe(&bad), Err(PsmlError::BadCrc));
    }

    #[test]
    fn usage_without_a_subcommand_is_an_error() {
        let (text, code) = run(&[]);
        assert_eq!(code, 2);
        assert!(text.contains("usage"), "{text}");
        let (_, code) = run(&["unknown".to_string()]);
        assert_eq!(code, 2);
        let (_, code) = run(&["verify-model".to_string()]);
        assert_eq!(code, 2);
        let (text, code) = run(&["mat-summary".to_string()]);
        assert_eq!(code, 2);
        assert!(text.contains("mat-summary"), "{text}");
        let (text, code) = run(&["latency-summary".to_string()]);
        assert_eq!(code, 2);
        assert!(text.contains("latency-summary"), "{text}");
        assert!(text.contains("false-alarm-summary"), "{text}");
        assert!(text.contains("gps-summary"), "{text}");
        assert!(text.contains("battery-summary"), "{text}");
        assert!(text.contains("read-journal"), "{text}");
    }

    #[test]
    fn mat_summary_names_a_non_utf8_file() {
        let dir = std::env::temp_dir().join(format!("mat-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cp1251.csv");
        // "notes" header followed by Cyrillic text in cp1251, which is not valid UTF-8.
        std::fs::write(&path, b"notes\n\xcf\xf0\xe8\xe2\xe5\xf2\n").unwrap();
        let (text, code) = run(&["mat-summary".into(), path.display().to_string()]);
        assert_eq!(code, 1);
        assert!(
            text.ends_with("not UTF-8 text; save it as \"CSV UTF-8\""),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verify_model_reads_a_file_and_fails_on_a_missing_one() {
        let dir = std::env::temp_dir().join(format!("psml-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.psml");
        std::fs::write(&good, GOLDEN).unwrap();
        let (text, code) = run(&["verify-model".into(), good.display().to_string()]);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("3 tensors"));

        let mut damaged = GOLDEN.to_vec();
        damaged[100] ^= 1;
        let bad = dir.join("bad.psml");
        std::fs::write(&bad, damaged).unwrap();
        let (text, code) = run(&["verify-model".into(), bad.display().to_string()]);
        assert_eq!(code, 1);
        assert!(text.contains("BadCrc"), "{text}");

        let (text, code) = run(&[
            "verify-model".into(),
            dir.join("nope.psml").display().to_string(),
        ]);
        assert_eq!(code, 1);
        assert!(text.contains("cannot read"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
