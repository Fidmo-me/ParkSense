// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! Minimal CSV reader for the test tables in `tests/` (docs/test-protocols): comma separated,
//! first line is the header, fields may be quoted with `"` (a doubled `""` is a quote inside).
//! Newlines inside quoted fields are not supported: the notes column must stay on one line.
//! Rows whose fields are all empty (Excel often appends `,,,,` lines) are skipped like blank
//! lines. A `;` separated export (Excel with a Russian list separator) is refused with a hint.

/// A table: header names and rows of the same width, each with its 1-based line in the file.
#[derive(Debug)]
pub struct Table {
    header: Vec<String>,
    rows: Vec<(usize, Vec<String>)>,
}

impl Table {
    /// Parse the text. Blank and all-empty lines are skipped. Errors name the 1-based line.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty());
        let (_, head) = lines.next().ok_or("empty file, no header")?;
        let header: Vec<String> = split(head.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("line 1: {e}"))?
            .into_iter()
            .map(|h| h.trim().to_string())
            .collect();
        if header.len() == 1 && head.contains(';') {
            return Err(
                "the header has `;` but no commas: export as \"CSV UTF-8 (comma \
                        delimited)\" or download from Google Sheets"
                    .into(),
            );
        }
        let mut rows = Vec::new();
        for (i, line) in lines {
            let row = split(line).map_err(|e| format!("line {}: {e}", i + 1))?;
            if row.iter().all(|f| f.trim().is_empty()) {
                continue;
            }
            if row.len() != header.len() {
                return Err(format!(
                    "line {}: {} fields, the header has {}",
                    i + 1,
                    row.len(),
                    header.len()
                ));
            }
            rows.push((i + 1, row));
        }
        Ok(Self { header, rows })
    }

    /// Index of a column, or an error naming it.
    pub fn column(&self, name: &str) -> Result<usize, String> {
        self.header
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("column `{name}` is missing"))
    }

    /// Rows as (line in the file, fields).
    pub fn rows(&self) -> &[(usize, Vec<String>)] {
        &self.rows
    }
}

/// A `1` / `0` field; `col` and `line` name it in the error.
pub fn flag(v: &str, col: &str, line: usize) -> Result<bool, String> {
    match v.trim() {
        "1" => Ok(true),
        "0" => Ok(false),
        other => Err(format!("line {line}: {col} must be 1 or 0, not `{other}`")),
    }
}

/// A finite number `>= 0` (a time or a distance).
pub fn non_negative(v: &str, col: &str, line: usize) -> Result<f64, String> {
    let v = v.trim();
    v.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && *x >= 0.0)
        .ok_or_else(|| {
            let hint = if v.contains(',') {
                " (use a dot as the decimal separator)"
            } else {
                ""
            };
            format!("line {line}: {col} `{v}` is not a number >= 0{hint}")
        })
}

fn split(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut chars = line.trim_end_matches('\r').chars().peekable();
    let mut quoted = false;
    let mut at_start = true;
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (false, '"') if at_start => quoted = true,
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => {
                quoted = false;
                if !matches!(chars.peek(), None | Some(',')) {
                    return Err("text after a closing quote".into());
                }
            }
            (false, ',') => {
                out.push(std::mem::take(&mut field));
                at_start = true;
                continue;
            }
            _ => field.push(c),
        }
        at_start = false;
    }
    if quoted {
        return Err(
            "unclosed quote (a line break inside a quoted note? keep notes on one line)".into(),
        );
    }
    out.push(field);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quotes_and_blank_lines() {
        let t = Table::parse("a,b,c\r\n1,\"x, \"\"y\"\"\",\n\n2,z,w\n").unwrap();
        assert_eq!(t.column("c"), Ok(2));
        assert_eq!(
            t.rows()[0],
            (2, vec!["1".into(), "x, \"y\"".into(), String::new()])
        );
        assert_eq!(t.rows()[1], (4, vec!["2".into(), "z".into(), "w".into()]));
        // A quote inside an unquoted field is plain text.
        let t = Table::parse("a,b\n5 \"inch\",x\n").unwrap();
        assert_eq!(t.rows()[0].1, ["5 \"inch\"", "x"]);
    }

    #[test]
    fn excel_empty_rows_are_skipped_and_semicolons_refused() {
        let t = Table::parse("a,b,c\n1,2,3\n,,\n , ,\n,,,,,\n").unwrap();
        assert_eq!(t.rows().len(), 1);
        let e = Table::parse("\u{feff}a;b;c\r\n1;2;3\r\n").unwrap_err();
        assert!(e.contains("`;` but no commas"), "{e}");
    }

    #[test]
    fn a_bom_in_the_header_is_dropped() {
        let t = Table::parse("\u{feff}a,b\n1,2\n").unwrap();
        assert_eq!(t.column("a"), Ok(0));
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(Table::parse("").unwrap_err(), "empty file, no header");
        assert_eq!(
            Table::parse("a,b\n1,2\n\n3\n").unwrap_err(),
            "line 4: 1 fields, the header has 2"
        );
        assert_eq!(
            Table::parse("a\n\"x\n").unwrap_err(),
            "line 2: unclosed quote (a line break inside a quoted note? keep notes on one line)"
        );
        assert_eq!(
            Table::parse("a\n\"x\"y\n").unwrap_err(),
            "line 2: text after a closing quote"
        );
        assert!(Table::parse("a\n1\n").unwrap().column("b").is_err());
    }

    #[test]
    fn field_helpers() {
        assert_eq!(flag(" 1 ", "ok", 3), Ok(true));
        assert_eq!(flag("0", "ok", 3), Ok(false));
        assert_eq!(
            flag("yes", "ok", 3).unwrap_err(),
            "line 3: ok must be 1 or 0, not `yes`"
        );
        assert_eq!(non_negative(" 12.5", "t", 4), Ok(12.5));
        assert_eq!(non_negative("0", "t", 4), Ok(0.0));
        assert_eq!(
            non_negative("44,5", "t", 4).unwrap_err(),
            "line 4: t `44,5` is not a number >= 0 (use a dot as the decimal separator)"
        );
        for bad in ["", "x", "-1", "inf", "NaN"] {
            assert_eq!(
                non_negative(bad, "t", 4).unwrap_err(),
                format!("line 4: t `{bad}` is not a number >= 0")
            );
        }
    }
}
