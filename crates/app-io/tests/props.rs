//! Property-based tests for `app-io` CSV, JSON, and NDJSON round-trips and formula neutralization.

use app_io::{TabularFormat, decode_csv, encode_csv, export_records, import_records};
use proptest::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;

proptest! {
    #[test]
    fn csv_round_trips_arbitrary_safe_text(
        rows in prop::collection::vec(
            prop::collection::vec("[a-zA-Z0-9 ,.\"'_]{0,32}", 3..=3),
            0..12
        )
    ) {
        let headers = vec!["col_a".to_string(), "col_b".to_string(), "col_c".to_string()];
        let encoded = encode_csv(&headers, &rows);
        let (dec_h, dec_r) = decode_csv(&encoded).expect("decode_csv succeeds");
        prop_assert_eq!(dec_h, headers);
        prop_assert_eq!(dec_r, rows);
    }

    #[test]
    fn csv_formula_prefixes_are_always_neutralized(
        prefix in prop::sample::select(vec!["=", "+", "-", "@"]),
        body in "[a-zA-Z0-9_]{0,16}"
    ) {
        let dangerous = format!("{prefix}{body}");
        let headers = vec!["cell".to_string()];
        let rows = vec![vec![dangerous.clone()]];
        let encoded = encode_csv(&headers, &rows);
        let data_line = encoded.lines().nth(1).expect("csv data line");
        let unquoted = data_line.strip_prefix('"').unwrap_or(data_line);
        prop_assert!(
            unquoted.starts_with('\''),
            "expected formula prefix to be neutralized with leading quote, got: {data_line}"
        );
        let (_, dec_r) = decode_csv(&encoded).expect("decode ok");
        prop_assert_eq!(&dec_r[0][0], &format!("'{dangerous}"));
    }

    #[test]
    fn json_and_ndjson_round_trip_structured_records(
        records in prop::collection::vec(
            ("[a-z]{1,12}", any::<i32>(), any::<bool>()),
            0..10
        )
    ) {
        let maps: Vec<BTreeMap<String, Value>> = records
            .into_iter()
            .map(|(name, count, active)| {
                let mut m = BTreeMap::new();
                m.insert("name".to_string(), Value::String(name));
                m.insert("count".to_string(), Value::from(count));
                m.insert("active".to_string(), Value::Bool(active));
                m
            })
            .collect();

        for fmt in [TabularFormat::Json, TabularFormat::Ndjson] {
            let encoded = export_records(fmt, &maps).expect("export ok");
            let decoded: Vec<BTreeMap<String, Value>> =
                import_records(fmt, &encoded).expect("import ok");
            prop_assert_eq!(decoded, maps.clone());
        }
    }
}
