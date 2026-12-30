// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! A validator for the JSON Schema keywords the committed schemas use
//! (`conformance/schema/analyze-1.json`, `conform-1.json`); any other
//! keyword fails, so a schema cannot grow past what is checked.

#![allow(dead_code, reason = "each test binary uses a different part of the support")]
#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test support: a panic is a test failure")]

use serde_json::Value;

/// Validates `v` against `schema` (inside `root`, for `$ref`); any
/// other keyword fails, so the schema cannot grow past what is checked.
pub fn validate(root: &Value, schema: &Value, v: &Value, at: &str) {
    let obj = schema.as_object().unwrap_or_else(|| panic!("{at}: schema is an object"));
    for (key, s) in obj {
        match key.as_str() {
            "$schema" | "$id" | "title" | "description" | "$defs" => {}
            "$ref" => {
                let name = s.as_str().unwrap().strip_prefix("#/$defs/").expect("a local $ref");
                validate(root, &root["$defs"][name], v, at);
            }
            "type" => {
                let types: Vec<&str> = match s {
                    Value::String(t) => vec![t.as_str()],
                    Value::Array(ts) => ts.iter().map(|t| t.as_str().unwrap()).collect(),
                    _ => panic!("{at}: bad type"),
                };
                let ok = types.iter().any(|t| match *t {
                    "object" => v.is_object(),
                    "array" => v.is_array(),
                    "string" => v.is_string(),
                    "boolean" => v.is_boolean(),
                    "integer" => v.is_u64() || v.is_i64(),
                    "null" => v.is_null(),
                    other => panic!("{at}: type {other}"),
                });
                assert!(ok, "{at}: {v} is not {types:?}");
            }
            "const" => assert_eq!(v, s, "{at}"),
            "enum" => assert!(s.as_array().unwrap().contains(v), "{at}: {v} not in {s}"),
            "required" => {
                for k in s.as_array().unwrap() {
                    assert!(v.get(k.as_str().unwrap()).is_some(), "{at}: missing {k}");
                }
            }
            "properties" => {
                for (k, sub) in s.as_object().unwrap() {
                    if let Some(x) = v.get(k) {
                        validate(root, sub, x, &format!("{at}.{k}"));
                    }
                }
            }
            "additionalProperties" if s == &Value::Bool(false) => {
                let props = obj["properties"].as_object().unwrap();
                for k in v.as_object().unwrap().keys() {
                    assert!(props.contains_key(k), "{at}: unexpected key {k}");
                }
            }
            "additionalProperties" => {
                assert!(!obj.contains_key("properties"), "{at}: a map schema has no `properties`");
                for (k, x) in v.as_object().unwrap() {
                    validate(root, s, x, &format!("{at}.{k}"));
                }
            }
            "items" => {
                for (i, x) in v.as_array().unwrap().iter().enumerate() {
                    validate(root, s, x, &format!("{at}[{i}]"));
                }
            }
            "minItems" => assert!(v.as_array().unwrap().len() as u64 >= s.as_u64().unwrap(), "{at}"),
            "maxItems" => assert!(v.as_array().unwrap().len() as u64 <= s.as_u64().unwrap(), "{at}"),
            "minimum" => assert!(v.as_i64().unwrap() >= s.as_i64().unwrap(), "{at}"),
            "maximum" => assert!(v.as_i64().unwrap() <= s.as_i64().unwrap(), "{at}"),
            "oneOf" => {
                let matches = s
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|sub| std::panic::catch_unwind(|| validate(root, sub, v, at)).is_ok())
                    .count();
                assert_eq!(matches, 1, "{at}: {v} matches {matches} alternatives");
            }
            "pattern" => {
                let p = s.as_str().unwrap();
                let t = v.as_str().unwrap();
                let ok = match p {
                    "^[0-9]+\\.[0-9]+$" => t.split_once('.').is_some_and(|(a, b)| digits(a) && digits(b)),
                    "^X3[0-9]{2}@(pc)?[0-9]+$" => t.split_once('@').is_some_and(|(c, n)| {
                        c.len() == 4
                            && c.starts_with("X3")
                            && digits(&c[2..])
                            && digits(n.strip_prefix("pc").unwrap_or(n))
                    }),
                    other => panic!("{at}: pattern {other} has no checker"),
                };
                assert!(ok, "{at}: {t} does not match {p}");
            }
            other => panic!("{at}: keyword {other} is not checked"),
        }
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}
