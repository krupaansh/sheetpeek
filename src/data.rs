//! Loading and searching. Read-only: files are only ever opened for reading.
use calamine::{Data, Reader, open_workbook_auto};
use std::path::Path;

pub struct Sheet {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    cells: Vec<Box<str>>,
}

impl Sheet {
    pub fn get(&self, r: usize, c: usize) -> &str {
        if r < self.rows && c < self.cols { &self.cells[r * self.cols + c] } else { "" }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    pub sheet: usize,
    pub row: usize,
    pub col: usize,
}

/// Case-insensitive "contains" search, in sheet, row, column order.
pub fn search(sheets: &[Sheet], query: &str, only: Option<usize>) -> Vec<Hit> {
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    if q.is_empty() {
        return hits;
    }
    for (s, sheet) in sheets.iter().enumerate() {
        if only.is_some_and(|o| o != s) {
            continue;
        }
        for (i, v) in sheet.cells.iter().enumerate() {
            if !v.is_empty() && v.to_lowercase().contains(&q) {
                hits.push(Hit { sheet: s, row: i / sheet.cols, col: i % sheet.cols });
            }
        }
    }
    hits
}

/// Excel column letters: 0 -> A, 26 -> AA.
pub fn col_name(mut c: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

fn text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::Float(f) => number(*f),
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Data::DateTime(dt) if dt.is_duration() => {
            let secs = (dt.as_f64() * 86400.0).round() as i64;
            format!("{}:{:02}:{:02}", secs / 3600, (secs / 60 % 60).abs(), (secs % 60).abs())
        }
        Data::DateTime(dt) => match dt.as_datetime() {
            Some(t) => {
                let s = t.format("%d-%m-%Y %H:%M:%S").to_string();
                if dt.as_f64() < 1.0 {
                    s[11..].to_string()
                } else {
                    s.strip_suffix(" 00:00:00").map(str::to_string).unwrap_or(s)
                }
            }
            None => number(dt.as_f64()),
        },
        other => other.to_string(),
    }
}

/// Hide floating point noise such as 0.30000000000000004.
fn number(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        return format!("{}", f as i64);
    }
    let digits = 15 - (f.abs().log10().floor() as i32 + 1);
    let s = format!("{:.*}", digits.clamp(0, 15) as usize, f);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn load(path: &Path) -> Result<Vec<Sheet>, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
        return load_csv(path, if ext == "csv" { b',' } else { b'\t' }).map(|s| vec![s]);
    }
    let mut wb = open_workbook_auto(path).map_err(|e| e.to_string())?;
    let mut sheets = Vec::new();
    for name in wb.sheet_names() {
        // Chart sheets and the like have no cell range; show them as empty.
        let range = match wb.worksheet_range(&name) {
            Ok(r) => r,
            Err(e) => return Err(format!("Sheet '{name}': {e}")),
        };
        // Keep real Excel addresses: pad from A1 up to the first used cell.
        let (r0, c0) = range.start().map_or((0, 0), |(r, c)| (r as usize, c as usize));
        let (h, w) = range.get_size();
        let (rows, cols) = if h == 0 { (0, 0) } else { (r0 + h, c0 + w) };
        if rows.saturating_mul(cols) > 30_000_000 {
            return Err(format!("Sheet '{name}' is too large ({rows} x {cols} cells). Open it in Excel."));
        }
        let mut cells = vec![Box::<str>::default(); rows * cols];
        for (r, c, v) in range.used_cells() {
            cells[(r0 + r) * cols + c0 + c] = text(v).into_boxed_str();
        }
        sheets.push(Sheet { name, rows, cols, cells });
    }
    Ok(sheets)
}

fn load_csv(path: &Path, delim: u8) -> Result<Sheet, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let mut rd = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delim).from_reader(bytes);
    let mut records = Vec::new();
    for r in rd.byte_records() {
        records.push(r.map_err(|e| e.to_string())?);
    }
    let rows = records.len();
    let cols = records.iter().map(|r| r.len()).max().unwrap_or(0);
    if rows.saturating_mul(cols) > 30_000_000 {
        return Err("This file is too large to view.".into());
    }
    let mut cells = vec![Box::<str>::default(); rows * cols];
    for (r, rec) in records.iter().enumerate() {
        for (c, v) in rec.iter().enumerate() {
            cells[r * cols + c] = String::from_utf8_lossy(v).into();
        }
    }
    let name = path.file_stem().map_or_else(|| "CSV".into(), |s| s.to_string_lossy().into_owned());
    Ok(Sheet { name, rows, cols, cells })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(16383), "XFD");
    }

    #[test]
    fn numbers() {
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(12500.0), "12500");
        assert_eq!(number(-2.5), "-2.5");
    }

    /// Fixtures are generated by tests/make_fixtures.py.
    #[test]
    fn loads_and_searches() {
        let s = load(Path::new("tests/sample.xlsx")).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].get(2, 1), "Item"); // table starts at B3
        assert_eq!(s[0].get(3, 1), "Dell Monitor 24");
        assert_eq!(s[0].get(3, 3), "24-12-2026");
        assert_eq!(s[2].rows, 0);
        assert_eq!(search(&s, "MONITOR", None).len(), 2);
        assert_eq!(search(&s, "monitor", Some(1)), vec![Hit { sheet: 1, row: 0, col: 0 }]);
        assert!(search(&s, "", None).is_empty());
        let c = load(Path::new("tests/sample.csv")).unwrap();
        assert_eq!(c[0].get(1, 0), "SSD, 1TB");
    }

    #[test]
    fn bad_file_gives_error() {
        assert!(load(Path::new("tests/broken.xlsx")).is_err());
    }

    #[test]
    #[ignore]
    fn timing() {
        let t = std::time::Instant::now();
        let s = load(Path::new("tests/big.xlsx")).unwrap();
        println!("load {} x {}: {:?}", s[0].rows, s[0].cols, t.elapsed());
        let t = std::time::Instant::now();
        println!("hits {} in {:?}", search(&s, "item 1999", None).len(), t.elapsed());
    }
}
