//! Portable streaming CSV, JSON, and NDJSON import/export helpers with Parquet/DuckDB
//! column schema inference hints (zero extra external dependencies).

use app_core::{AppError, AppResult};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Supported portable tabular serialization formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabularFormat {
    /// RFC 4180 comma-separated values.
    Csv,
    /// Pretty-printed JSON array.
    Json,
    /// Newline-delimited JSON objects (streaming friendly).
    Ndjson,
}

impl TabularFormat {
    /// Parse a format string (`csv`, `json`, `ndjson`).
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "csv" => Ok(Self::Csv),
            "json" => Ok(Self::Json),
            "ndjson" | "jsonl" => Ok(Self::Ndjson),
            other => Err(AppError::Validation(format!(
                "unsupported export format '{other}'; expected csv, json, or ndjson"
            ))),
        }
    }

    /// HTTP `Content-Type` header value for this format.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Csv => "text/csv; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
            Self::Ndjson => "application/x-ndjson; charset=utf-8",
        }
    }
}

/// Column type hint inferred from JSON records (useful for Parquet / DuckDB export targets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ColumnSchemaHint {
    /// Column name.
    pub name: String,
    /// Inferred SQL/Parquet-compatible column type.
    pub sql_type: String,
    /// Whether any inspected row had a missing or `null` value.
    pub nullable: bool,
}

fn neutralize_csv_formula(field: &str) -> std::borrow::Cow<'_, str> {
    if field.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        std::borrow::Cow::Owned(format!("'{field}"))
    } else {
        std::borrow::Cow::Borrowed(field)
    }
}

fn escape_csv_field(field: &str) -> String {
    let safe = neutralize_csv_formula(field);
    if safe.contains([',', '"', '\n', '\r']) {
        let escaped = safe.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        safe.into_owned()
    }
}

/// Encode headers and row vectors into RFC 4180 CSV text.
#[must_use]
pub fn encode_csv(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    let header_line: Vec<String> = headers.iter().map(|h| escape_csv_field(h)).collect();
    out.push_str(&header_line.join(","));
    out.push('\n');
    for row in rows {
        let cells: Vec<String> = row.iter().map(|c| escape_csv_field(c)).collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

/// Parse RFC 4180 CSV text into `(headers, rows)`, handling quoted commas, `""`, and `\r\n`.
pub fn decode_csv(input: &str) -> AppResult<(Vec<String>, Vec<Vec<String>>)> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut just_closed_quote = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                    just_closed_quote = true;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() && !just_closed_quote => in_quotes = true,
                ',' => {
                    just_closed_quote = false;
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    just_closed_quote = false;
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        records.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    just_closed_quote = false;
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        records.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                other if just_closed_quote => {
                    return Err(AppError::Validation(format!(
                        "unexpected character '{other}' after closing quote in CSV"
                    )));
                }
                other => field.push(other),
            }
        }
    }

    if in_quotes {
        return Err(AppError::Validation(
            "unterminated quoted field in CSV input".to_string(),
        ));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }
    if records.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let headers = records.remove(0);
    for (idx, r) in records.iter().enumerate() {
        if r.len() != headers.len() {
            return Err(AppError::Validation(format!(
                "CSV row {} has {} column(s), expected {}",
                idx + 2,
                r.len(),
                headers.len()
            )));
        }
    }
    Ok((headers, records))
}

/// Encode a slice of serializable records as newline-delimited JSON (NDJSON).
pub fn encode_ndjson<T: Serialize>(items: &[T]) -> AppResult<String> {
    let mut out = String::new();
    for item in items {
        let line = serde_json::to_string(item)
            .map_err(|e| AppError::Internal(format!("ndjson serialize failed: {e}")))?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

/// Decode newline-delimited JSON (NDJSON) into strongly typed records.
pub fn decode_ndjson<T: DeserializeOwned>(input: &str) -> AppResult<Vec<T>> {
    let mut out = Vec::new();
    for (idx, line) in input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let item: T = serde_json::from_str(trimmed)
            .map_err(|e| AppError::Validation(format!("invalid ndjson line {}: {e}", idx + 1)))?;
        out.push(item);
    }
    Ok(out)
}

fn json_cell_to_string(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Export a slice of serializable records as CSV, JSON, or NDJSON.
pub fn export_records<T: Serialize>(format: TabularFormat, items: &[T]) -> AppResult<String> {
    match format {
        TabularFormat::Json => serde_json::to_string_pretty(items)
            .map_err(|e| AppError::Internal(format!("json export failed: {e}"))),
        TabularFormat::Ndjson => encode_ndjson(items),
        TabularFormat::Csv => {
            let values: Vec<Value> = items
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<_, _>>()
                .map_err(|e| AppError::Internal(format!("csv serialize failed: {e}")))?;
            let mut key_set = BTreeSet::new();
            for val in &values {
                if let Value::Object(map) = val {
                    for k in map.keys() {
                        key_set.insert(k.clone());
                    }
                }
            }
            let headers: Vec<String> = key_set.into_iter().collect();
            let rows: Vec<Vec<String>> = values
                .iter()
                .map(|val| match val {
                    Value::Object(map) => headers
                        .iter()
                        .map(|h| json_cell_to_string(map.get(h)))
                        .collect(),
                    _ => Vec::new(),
                })
                .collect();
            Ok(encode_csv(&headers, &rows))
        }
    }
}

fn parse_csv_cell(cell: String) -> Value {
    let unescaped = cell
        .strip_prefix('\'')
        .filter(|rest| rest.starts_with(['=', '+', '-', '@', '\t', '\r']));
    let s = unescaped.unwrap_or(&cell);
    if s.is_empty() {
        return Value::String(String::new());
    }
    if s == "true" {
        return Value::Bool(true);
    }
    if s == "false" {
        return Value::Bool(false);
    }
    if let Ok(n) = s.parse::<i64>() {
        return Value::Number(n.into());
    }
    if let Ok(f) = s.parse::<f64>()
        && f.is_finite()
        && s.contains(['.', 'e', 'E'])
        && let Some(num) = serde_json::Number::from_f64(f)
    {
        return Value::Number(num);
    }
    let looks_json =
        (s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']'));
    if looks_json && let Ok(v) = serde_json::from_str::<Value>(s) {
        return v;
    }
    Value::String(s.to_string())
}

/// Import strongly typed records from CSV, JSON, or NDJSON text.
pub fn import_records<T: DeserializeOwned>(format: TabularFormat, raw: &str) -> AppResult<Vec<T>> {
    match format {
        TabularFormat::Json => serde_json::from_str(raw)
            .map_err(|e| AppError::Validation(format!("invalid json import: {e}"))),
        TabularFormat::Ndjson => decode_ndjson(raw),
        TabularFormat::Csv => {
            let (headers, rows) = decode_csv(raw)?;
            let mut out = Vec::with_capacity(rows.len());
            for (idx, row) in rows.into_iter().enumerate() {
                let mut map = Map::new();
                for (h, cell) in headers.iter().zip(row) {
                    map.insert(h.clone(), parse_csv_cell(cell));
                }
                let item: T = serde_json::from_value(Value::Object(map)).map_err(|e| {
                    AppError::Validation(format!("csv row {} deserialize failed: {e}", idx + 2))
                })?;
                out.push(item);
            }
            Ok(out)
        }
    }
}

fn widen_sql_type(existing: Option<&'static str>, incoming: &'static str) -> &'static str {
    match (existing, incoming) {
        (None, t) => t,
        (Some(a), b) if a == b => a,
        (Some("BIGINT"), "DOUBLE PRECISION") | (Some("DOUBLE PRECISION"), "BIGINT") => {
            "DOUBLE PRECISION"
        }
        _ => "TEXT",
    }
}

/// Infer SQL/Parquet-ready column schema hints from a sample of JSON objects.
#[must_use]
pub fn infer_tabular_schema(items: &[Value]) -> Vec<ColumnSchemaHint> {
    let mut keys = BTreeSet::new();
    for item in items {
        if let Value::Object(map) = item {
            for k in map.keys() {
                keys.insert(k.clone());
            }
        }
    }
    keys.into_iter()
        .map(|name| {
            let mut nullable = false;
            let mut detected: Option<&'static str> = None;
            for item in items {
                let val = item.as_object().and_then(|m| m.get(&name));
                match val {
                    None | Some(Value::Null) => nullable = true,
                    Some(Value::Bool(_)) => detected = Some(widen_sql_type(detected, "BOOLEAN")),
                    Some(Value::Number(n)) if n.is_i64() || n.is_u64() => {
                        detected = Some(widen_sql_type(detected, "BIGINT"));
                    }
                    Some(Value::Number(_)) => {
                        detected = Some(widen_sql_type(detected, "DOUBLE PRECISION"));
                    }
                    Some(Value::String(_)) => detected = Some(widen_sql_type(detected, "TEXT")),
                    Some(Value::Array(_)) | Some(Value::Object(_)) => {
                        detected = Some(widen_sql_type(detected, "JSONB"));
                    }
                }
            }
            ColumnSchemaHint {
                name,
                sql_type: detected.unwrap_or("TEXT").to_string(),
                nullable,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleRow {
        id: String,
        note: String,
    }

    #[test]
    fn csv_round_trips_quotes_commas_and_crlf() {
        let headers = vec!["id".to_string(), "note".to_string()];
        let rows = vec![vec!["1".to_string(), "hello, \"world\"\nline2".to_string()]];
        let encoded = encode_csv(&headers, &rows);
        let (dec_h, dec_r) = decode_csv(&encoded).expect("decode ok");
        assert_eq!(dec_h, headers);
        assert_eq!(dec_r, rows);
        let (crlf_h, crlf_r) =
            decode_csv("id,note\r\n1,\"hello, \"\"world\"\"\nline2\"\r\n").expect("crlf ok");
        assert_eq!(crlf_h, headers);
        assert_eq!(crlf_r, rows);
    }

    #[test]
    fn decode_csv_rejects_unterminated_quote_and_mismatched_width() {
        assert!(decode_csv("a,b\n\"unterminated,2").is_err());
        assert!(decode_csv("a,b\n1").is_err());
    }

    #[test]
    fn export_and_import_records_work_for_all_formats() {
        let items = vec![
            SampleRow {
                id: "a1".into(),
                note: "alpha, beta".into(),
            },
            SampleRow {
                id: "b2".into(),
                note: "gamma".into(),
            },
        ];
        for fmt in [
            TabularFormat::Csv,
            TabularFormat::Json,
            TabularFormat::Ndjson,
        ] {
            let encoded = export_records(fmt, &items).expect("export ok");
            let decoded: Vec<SampleRow> = import_records(fmt, &encoded).expect("import ok");
            assert_eq!(decoded, items);
        }
        assert!(TabularFormat::parse("xml").is_err());
    }

    #[test]
    fn infer_tabular_schema_detects_types_and_nullability() {
        let sample = vec![
            serde_json::json!({ "name": "a", "count": 1, "active": true, "meta": { "k": 1 } }),
            serde_json::json!({ "name": "b", "count": 2.5, "active": null, "meta": {} }),
        ];
        let hints = infer_tabular_schema(&sample);
        let find = |k: &str| hints.iter().find(|h| h.name == k).expect("hint exists");
        assert_eq!(find("active").sql_type, "BOOLEAN");
        assert!(find("active").nullable);
        assert_eq!(find("count").sql_type, "DOUBLE PRECISION");
        assert_eq!(find("meta").sql_type, "JSONB");
        assert_eq!(find("name").sql_type, "TEXT");
    }
}
