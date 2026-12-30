// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Typed reading of the TOML tables of test and points files, with errors
//! that name the field (`launch.grid: expected 3 integers`).
//!
//! Every reader consumes the keys it understands from a [`Fields`] view;
//! [`Fields::finish`] then rejects whatever is left, so a misspelt key is
//! an error instead of being silently ignored (FORMAT.md §2: unknown keys
//! are refused).

use super::target::Value;
use toml::{Table, Value as Toml};

/// A field error: the dotted path of the field and what is wrong with it.
pub(crate) type FieldError = (String, String);

/// A table being read, with the path of its fields for messages.
pub(crate) struct Fields {
    table: Table,
    prefix: String,
}

impl Fields {
    /// A view of `table`, whose keys are reported as `prefix.key`.
    pub(crate) fn new(table: Table, prefix: &str) -> Fields {
        Fields { table, prefix: prefix.to_string() }
    }

    /// The path of `key` for messages.
    pub(crate) fn path(&self, key: &str) -> String {
        if self.prefix.is_empty() {
            key.to_string()
        } else {
            format!("{}.{key}", self.prefix)
        }
    }

    fn err<T>(&self, key: &str, msg: impl Into<String>) -> Result<T, FieldError> {
        Err((self.path(key), msg.into()))
    }

    /// Removes and returns the raw value of `key`.
    pub(crate) fn take(&mut self, key: &str) -> Option<Toml> {
        self.table.remove(key)
    }

    /// A required string.
    pub(crate) fn string(&mut self, key: &str) -> Result<String, FieldError> {
        self.opt_string(key)?.map_or_else(|| self.err(key, "missing"), Ok)
    }

    /// An optional string.
    pub(crate) fn opt_string(&mut self, key: &str) -> Result<Option<String>, FieldError> {
        match self.take(key) {
            None => Ok(None),
            Some(Toml::String(s)) => Ok(Some(s)),
            Some(v) => self.err(key, format!("expected a string, found {}", v.type_str())),
        }
    }

    /// An optional list of strings (absent: empty).
    pub(crate) fn strings(&mut self, key: &str) -> Result<Vec<String>, FieldError> {
        match self.take(key) {
            None => Ok(Vec::new()),
            Some(Toml::Array(a)) => a
                .into_iter()
                .map(|v| match v {
                    Toml::String(s) => Ok(s),
                    v => self.err(key, format!("expected strings, found {}", v.type_str())),
                })
                .collect(),
            Some(v) => self.err(key, format!("expected a list of strings, found {}", v.type_str())),
        }
    }

    /// An optional non-negative integer that fits `u32`.
    pub(crate) fn opt_u32(&mut self, key: &str) -> Result<Option<u32>, FieldError> {
        match self.take(key) {
            None => Ok(None),
            Some(v) => to_u32(&v).map(Some).ok_or_else(|| (self.path(key), "expected an integer in 0..2^32".into())),
        }
    }

    /// An optional boolean.
    pub(crate) fn opt_bool(&mut self, key: &str) -> Result<Option<bool>, FieldError> {
        match self.take(key) {
            None => Ok(None),
            Some(Toml::Boolean(b)) => Ok(Some(b)),
            Some(v) => self.err(key, format!("expected a boolean, found {}", v.type_str())),
        }
    }

    /// An optional sub-table.
    pub(crate) fn opt_table(&mut self, key: &str) -> Result<Option<Fields>, FieldError> {
        match self.take(key) {
            None => Ok(None),
            Some(Toml::Table(t)) => Ok(Some(Fields::new(t, &self.path(key)))),
            Some(v) => self.err(key, format!("expected a table, found {}", v.type_str())),
        }
    }

    /// An optional array of tables (`[[name]]`).
    pub(crate) fn tables(&mut self, key: &str) -> Result<Vec<Fields>, FieldError> {
        match self.take(key) {
            None => Ok(Vec::new()),
            Some(Toml::Array(a)) => a
                .into_iter()
                .enumerate()
                .map(|(i, v)| match v {
                    Toml::Table(t) => Ok(Fields::new(t, &format!("{}[{i}]", self.path(key)))),
                    v => self.err(key, format!("expected tables, found {}", v.type_str())),
                })
                .collect(),
            Some(v) => self.err(key, format!("expected an array of tables, found {}", v.type_str())),
        }
    }

    /// An optional table of settings (`set = { key = value }`), in key order.
    pub(crate) fn settings(&mut self, key: &str) -> Result<Vec<(String, Value)>, FieldError> {
        let Some(t) = self.opt_table(key)? else { return Ok(Vec::new()) };
        let path = t.prefix.clone();
        let mut out = t
            .table
            .into_iter()
            .map(|(k, v)| {
                to_value(&v).map(|v| (k.clone(), v)).ok_or_else(|| (format!("{path}.{k}"), "expected a scalar".into()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Sorted here, not by the table type: another crate in a build can
        // enable toml's `preserve_order`.
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// The remaining keys, for callers that read dynamic keys.
    pub(crate) fn into_table(self) -> Table {
        self.table
    }

    /// The remaining entries, sorted by key (independent of whether toml's
    /// `preserve_order` is enabled anywhere in the build).
    pub(crate) fn into_sorted(self) -> Vec<(String, toml::Value)> {
        let mut v: Vec<(String, toml::Value)> = self.table.into_iter().collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// Fails if any key was not consumed.
    pub(crate) fn finish(self) -> Result<(), FieldError> {
        match self.table.keys().next() {
            None => Ok(()),
            Some(k) => self.err(k, "unknown key"),
        }
    }
}

/// `v` as a `u32`, if it is a non-negative integer that fits.
pub(crate) fn to_u32(v: &Toml) -> Option<u32> {
    v.as_integer().and_then(|i| u32::try_from(i).ok())
}

/// A TOML scalar as a setting [`Value`].
pub(crate) fn to_value(v: &Toml) -> Option<Value> {
    Some(match v {
        Toml::Integer(i) => Value::Int(*i),
        Toml::Float(f) => Value::Float(*f),
        Toml::Boolean(b) => Value::Bool(*b),
        Toml::String(s) => Value::Str(s.clone()),
        _ => return None,
    })
}

/// `v` as three dimensions (`[x, y, z]`, each at least 1).
pub(crate) fn to_dims(v: &Toml) -> Option<[u32; 3]> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let mut d = [0u32; 3];
    for (slot, x) in d.iter_mut().zip(a) {
        *slot = to_u32(x).filter(|&n| n > 0)?;
    }
    Some(d)
}
