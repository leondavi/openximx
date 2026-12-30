// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Expanding a test's sweeps into runs, and binding its arguments to the
//! entry kernel's parameters (FORMAT.md §2.3 and §4).
//!
//! The runs of a test are the cartesian product of its `%sgsize` values and
//! its sweep axes, in that order (O(product), at most
//! [`super::MAX_SWEEP_POINTS`]). Each run's label (`sgsize=8
//! scalar.step=4 memory_model=relaxed`) names it in reports.

use super::format::{AxisValue, SweepAxis};
use super::target::{Param, Value};
use crate::ir::{Module, ParamKind};

/// One sweep value: the `%sgsize`, then one value per axis.
#[derive(Clone, Debug)]
pub(crate) struct Coord {
    pub(crate) sgsize: Option<u32>,
    pub(crate) values: Vec<(usize, AxisValue)>,
    pub(crate) label: String,
}

/// The cartesian product of the `%sgsize` values and the axes, in order.
pub(crate) fn expand(sgsizes: &[u32], axes: &[&SweepAxis]) -> Vec<Coord> {
    let sizes: Vec<Option<u32>> =
        if sgsizes.is_empty() { vec![None] } else { sgsizes.iter().map(|&n| Some(n)).collect() };
    let mut coords: Vec<Coord> =
        sizes.into_iter().map(|sgsize| Coord { sgsize, values: Vec::new(), label: String::new() }).collect();
    for (a, axis) in axes.iter().enumerate() {
        coords = coords
            .into_iter()
            .flat_map(|c| axis.values.iter().map(move |v| (c.clone(), v)))
            .map(|(mut c, v)| {
                c.values.push((a, v.clone()));
                c
            })
            .collect();
    }
    for c in &mut coords {
        let mut parts: Vec<String> = c.sgsize.map(|n| format!("sgsize={n}")).into_iter().collect();
        for (a, v) in &c.values {
            let shown = match v {
                AxisValue::Scalar(x) => x.to_string(),
                AxisValue::Dims(d) => format!("{}x{}x{}", d[0], d[1], d[2]),
            };
            parts.push(format!("{}={shown}", axes[*a].key));
        }
        c.label = parts.join(" ");
    }
    coords
}

/// The 32-bit word of scalar `v` for a slot of kind `kind`: an integer's
/// two's complement, a float's `f32` bits, converted to a declared `int`
/// or `float` slot (FORMAT.md §2).
fn scalar_word(v: &Value, kind: Option<ParamKind>) -> u32 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "32-bit kernel parameters, converted as the slot kind says"
    )]
    match (v, kind) {
        (Value::Int(i), Some(ParamKind::Float)) => (*i as f32).to_bits(),
        (Value::Float(f), Some(ParamKind::Int)) => (*f as i64) as u32,
        (Value::Int(i), _) => *i as u32,
        (Value::Float(f), _) => (*f as f32).to_bits(),
        (Value::Bool(b), _) => u32::from(*b),
        (Value::Str(_), _) => 0,
    }
}

/// Binds buffers and scalars to the entry kernel's `.params` slots: buffers
/// to `buffer` slots in order, scalars to the other slots in order. What
/// does not fit is appended in that order, so the implementation sees and
/// refuses a mismatch (E506) instead of the runner hiding it.
pub(crate) fn bind(module: &Module, entry: &str, buffers: usize, scalars: &[Value]) -> Vec<Param> {
    let kinds = module.kernel(entry).and_then(|k| k.meta().params.clone());
    let mut out = Vec::with_capacity(buffers + scalars.len());
    let (mut b, mut s) = (0usize, 0usize);
    for kind in kinds.iter().flatten() {
        if *kind == ParamKind::Buffer {
            if b == buffers {
                break;
            }
            out.push(Param::Buffer(b));
            b += 1;
        } else {
            let Some(v) = scalars.get(s) else { break };
            out.push(Param::Word(scalar_word(v, Some(*kind))));
            s += 1;
        }
    }
    out.extend((b..buffers).map(Param::Buffer));
    out.extend(scalars[s.min(scalars.len())..].iter().map(|v| Param::Word(scalar_word(v, None))));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_words_follow_the_slot_kind() {
        assert_eq!(scalar_word(&Value::Int(-3), Some(ParamKind::Int)), 0xffff_fffd);
        assert_eq!(scalar_word(&Value::Int(2), Some(ParamKind::Float)), 2.0f32.to_bits());
        assert_eq!(scalar_word(&Value::Float(2.5), Some(ParamKind::Scalar)), 0x4020_0000);
        assert_eq!(scalar_word(&Value::Float(64.0), Some(ParamKind::Int)), 64);
    }
}
