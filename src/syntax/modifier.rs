// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Mnemonics and modifiers (spec section 7.4, steps 2-4): older spellings
//! mapped to primary ones, the modifiers of table 7.4-B dropped, the table
//! entry looked up, each modifier bound to one of the entry's groups or
//! counted as a type, and the opcode with its sub-fields formed.

use crate::diag::{codes, Code};
use crate::ir::{
    AtomOp, BarrierFence, Cmp, MemOrder, MulPart, Opcode, RedOp, Region, Rnd, ScanKind, Scope, ShflMode, Space, Tile,
    Ty, VecWidth, VoteMode, XopUnit,
};
use crate::tables::{self, Group, InstrInfo, TypeSuffixes};

/// Older spellings of instruction names: (older, primary). `mad.lo`,
/// `ld.param`, `bar.sync`, `bar.arrive` and `red` are handled through their
/// modifiers (spec appendix D).
const MNEMONIC_ALIASES: [(&str, &str); 11] = [
    ("setp", "cmp"),
    ("selp", "sel"),
    ("membar", "fence"),
    ("vote", "sgvote"),
    ("shfl", "sgshuffle"),
    ("ex2", "exp2"),
    ("lg2", "log2"),
    ("popc", "popcount"),
    ("brev", "bitrev"),
    ("ret", "exit"),
    ("bar", "barrier"),
];

/// Older spellings of modifiers: (older, primary) (spec table 7.4-A).
const MODIFIER_ALIASES: [(&str, &str); 4] = [("shared", "local"), ("param", "arg"), ("cta", "wg"), ("gl", "dev")];

/// Modifiers dropped at parse everywhere (spec table 7.4-B); `.sync`,
/// `.rn` and `.cg` have exceptions handled in [`primary_spelling`].
const DROPPED: [&str; 6] = ["lo", "pred", "uni", "approx", "nc", "ca"];

/// Type names of other GPU assembly languages that OpenXIMX does not have.
const FOREIGN_TYPES: [&str; 7] = ["u64", "s64", "f64", "b16", "b8", "b128", "tf32"];

/// The primary spelling of a base mnemonic and its modifiers (lower case),
/// with the dropped modifiers removed (spec section 7.4, step 2).
pub(crate) fn primary_spelling(base: &str, mods: &mut Vec<String>) -> String {
    let base = MNEMONIC_ALIASES.iter().find(|(old, _)| *old == base).map_or(base, |(_, new)| *new).to_string();
    let has = |mods: &[String], m: &str| mods.iter().any(|x| x == m);
    match base.as_str() {
        // `bar.sync` and bare `barrier` are `barrier.wait`.
        "barrier" if !has(mods, "arrive") && !has(mods, "wait") => match mods.iter().position(|m| m == "sync") {
            Some(i) => mods[i] = "wait".into(),
            None => mods.insert(0, "wait".into()),
        },
        "red" => {
            if !has(mods, "noret") {
                mods.insert(0, "noret".into());
            }
            return primary_spelling("atom", mods);
        }
        "sgshuffle" => mods.iter_mut().filter(|m| *m == "bfly").for_each(|m| *m = "xor".into()),
        _ => {}
    }
    mods.retain(|m| {
        !(DROPPED.contains(&m.as_str())
            || (m == "sync" && base != "grid")
            || (m == "rn" && base != "cvt")
            || (m == "cg" && base != "ld"))
    });
    for m in mods.iter_mut() {
        if let Some((_, new)) = MODIFIER_ALIASES.iter().find(|(old, _)| old == m) {
            *m = (*new).to_string();
        }
    }
    base
}

/// The table entry of a primary base mnemonic, taking the modifiers that
/// are part of the name (`atom.noret`, `barrier.wait`, `grid.sync`,
/// `chan.send`) out of `mods`.
pub(crate) fn entry(base: &str, mods: &mut Vec<String>) -> Result<&'static InstrInfo, (Code, String)> {
    let mut take = |m: &str| mods.iter().position(|x| x == m).map(|i| mods.remove(i)).is_some();
    let name = match base {
        "atom" if take("noret") => "atom.noret",
        "barrier" if take("arrive") => "barrier.arrive",
        "barrier" if take("wait") => "barrier.wait",
        "grid" if take("sync") => "grid.sync",
        "grid" => return Err((codes::E303, "the grid barrier is written `grid.sync`".into())),
        "chan" => match mods.first().map(String::as_str) {
            Some(op @ ("send" | "recv" | "trysend" | "tryrecv" | "count")) => {
                let name = tables::lookup(&format!("chan.{op}")).map(|e| e.name);
                mods.remove(0);
                name.unwrap_or("chan")
            }
            _ => return Err((codes::E303, "chan needs an operation: .send .recv .trysend .tryrecv .count".into())),
        },
        b => b,
    };
    tables::lookup(name).ok_or_else(|| (codes::E103, format!("unknown instruction `{base}`")))
}

/// The value one modifier gives a group.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ModValue {
    Space(Space),
    AtomOp(AtomOp),
    RedOp(RedOp),
    Scan(ScanKind),
    Cmp(Cmp),
    Vote(VoteMode),
    Shfl(ShflMode),
    Tile(Tile),
    Hi,
    Order(MemOrder),
    Scope(Scope),
    Cache,
    Width(VecWidth),
    Rounding { dir: Rnd, integral: bool },
    Hint(Region),
}

/// The value `m` gives `group`, if `m` is one of the group's spellings.
fn group_value(group: Group, m: &str) -> Option<ModValue> {
    Some(match group {
        Group::Space => ModValue::Space(Space::parse(m)?),
        Group::AtomOp => ModValue::AtomOp(AtomOp::parse(m)?),
        Group::RedOp => ModValue::RedOp(RedOp::parse(m)?),
        Group::ScanKind => ModValue::Scan(ScanKind::parse(m)?),
        Group::Cmp => ModValue::Cmp(Cmp::parse(m)?),
        Group::VoteMode => ModValue::Vote(VoteMode::parse(m)?),
        Group::ShflMode => ModValue::Shfl(ShflMode::parse(m)?),
        Group::Tile => ModValue::Tile(Tile::parse(m)?),
        Group::MulPart if m == "hi" => ModValue::Hi,
        Group::Order if m != MemOrder::Weak.name() => ModValue::Order(MemOrder::parse(m)?),
        Group::Scope => ModValue::Scope(Scope::parse(m)?),
        Group::Cache if m == "cg" => ModValue::Cache,
        Group::Vector if m == "v2" || m == "v4" => ModValue::Width(VecWidth::parse(m)?),
        Group::Rounding => {
            let (dir, integral) = match m.strip_suffix('i') {
                Some(d) if d.len() == 2 => (d, true),
                _ => (m, false),
            };
            ModValue::Rounding { dir: Rnd::parse(dir).filter(|&r| r != Rnd::None)?, integral }
        }
        Group::Hint => ModValue::Hint(Region::parse(m)?),
        _ => return None,
    })
}

/// The spellings of a group, for messages.
fn group_spellings(group: Group) -> Vec<String> {
    let names = |all: &[&str]| all.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    match group {
        Group::Space => Space::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::AtomOp => AtomOp::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::RedOp => RedOp::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::ScanKind => ScanKind::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::Cmp => Cmp::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::VoteMode => VoteMode::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::ShflMode => ShflMode::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::Tile => Tile::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::MulPart => names(&["hi"]),
        Group::Order => names(&["relaxed", "acquire", "release", "acq_rel", "sc"]),
        Group::Scope => Scope::ALL.iter().map(|v| v.name().to_string()).collect(),
        Group::Cache => names(&["cg"]),
        Group::Vector => names(&["v2", "v4"]),
        Group::Rounding => names(&["rn", "rz", "rm", "rp", "rni", "rzi", "rmi", "rpi"]),
        Group::Hint => names(&["thin", "wide"]),
    }
}

/// The modifiers of one instruction, bound to its entry's groups.
#[derive(Default)]
pub(crate) struct Bound {
    /// The group values, in source order.
    pub(crate) values: Vec<ModValue>,
    /// The type suffixes, in source order.
    pub(crate) types: Vec<Ty>,
}

impl Bound {
    /// The first value `f` selects.
    pub(crate) fn find<T>(&self, f: impl Fn(ModValue) -> Option<T>) -> Option<T> {
        self.values.iter().copied().find_map(f)
    }
}

/// Binds every modifier to a group of `info` or counts it as a type.
pub(crate) fn bind_modifiers(info: &InstrInfo, mods: &[String], mn: &str) -> Result<Bound, (Code, String)> {
    let mut bound = Bound::default();
    let mut seen: Vec<(Group, &str)> = Vec::new();
    for m in mods {
        if let Some(t) = Ty::parse(m) {
            if info.type_suffixes == TypeSuffixes::None {
                return Err((codes::E301, format!("`{}` does not take a type, found `.{m}` in `{mn}`", info.name)));
            }
            bound.types.push(t);
            continue;
        }
        if FOREIGN_TYPES.contains(&m.as_str()) {
            return Err((
                codes::E301,
                format!(
                    "unsupported type `.{m}` in `{mn}`: registers are 32-bit; supported types are .u32 .s32 .f32 \
                     .b32 and .f16x2 .bf16x2 (and .u8 .s8 .u16 .s16 .f16 .bf16 for ld/st/cvt)"
                ),
            ));
        }
        let hit = info.groups.iter().find_map(|&g| group_value(g, m).map(|v| (g, v)));
        let Some((group, value)) = hit else {
            let own: Vec<String> =
                info.groups.iter().flat_map(|&g| group_spellings(g)).map(|s| format!(".{s}")).collect();
            let own = if own.is_empty() { "no modifiers besides its type".to_string() } else { own.join(" ") };
            return Err((
                codes::E302,
                format!(
                    "unsupported modifier `.{m}` in `{mn}`: `{}` accepts {own} (ignored on purpose: .rn .approx .nc .ca .cg)",
                    info.name
                ),
            ));
        };
        if let Some((_, prev)) = seen.iter().find(|(g, _)| *g == group) {
            return Err((codes::E302, format!("conflicting modifiers `.{prev}` and `.{m}` in `{mn}`")));
        }
        seen.push((group, m));
        bound.values.push(value);
    }
    Ok(bound)
}

/// The opcode an entry and its bound modifiers denote, or the E303 message
/// for a missing modifier.
pub(crate) fn opcode(info: &InstrInfo, b: &Bound, xop: Option<(XopUnit, u8)>) -> Result<Opcode, String> {
    use Opcode as O;
    let space = || b.find(|v| if let ModValue::Space(s) = v { Some(s) } else { None });
    let atom_op = || b.find(|v| if let ModValue::AtomOp(a) = v { Some(a) } else { None });
    let red = |name: &str| {
        b.find(|v| if let ModValue::RedOp(r) = v { Some(r) } else { None })
            .ok_or_else(|| format!("{name} needs an operation: .add .min .max"))
    };
    let scan = b.find(|v| if let ModValue::Scan(s) = v { Some(s) } else { None }).unwrap_or(ScanKind::Incl);
    let fence = if b.find(|v| if let ModValue::Scope(s) = v { Some(s) } else { None }).is_some() {
        BarrierFence::Fenced
    } else {
        BarrierFence::Plain
    };
    Ok(match info.name {
        "mov" => O::Mov,
        "sel" => O::Sel,
        "cvt" => O::Cvt,
        "add" => O::Add,
        "sub" => O::Sub,
        "mul" => O::Mul(if b.find(|v| matches!(v, ModValue::Hi).then_some(())).is_some() {
            MulPart::Hi
        } else {
            MulPart::Lo
        }),
        "mad" => O::Mad,
        "fma" => O::Fma,
        "div" => O::Div,
        "rem" => O::Rem,
        "neg" => O::Neg,
        "abs" => O::Abs,
        "min" => O::Min,
        "max" => O::Max,
        "and" => O::And,
        "or" => O::Or,
        "xor" => O::Xor,
        "not" => O::Not,
        "shl" => O::Shl,
        "shr" => O::Shr,
        "popcount" => O::Popcount,
        "clz" => O::Clz,
        "bitrev" => O::Bitrev,
        "bfe" => O::Bfe,
        "bfi" => O::Bfi,
        "perm" => O::Perm,
        "dot4" => O::Dot4,
        "cmp" => O::Cmp(b.find(|v| if let ModValue::Cmp(c) = v { Some(c) } else { None }).ok_or(
            "cmp needs a comparison: .eq .ne .lt .le .gt .ge (and for .f32 .equ .neu .ltu .leu .gtu .geu .num .nan)",
        )?),
        "rcp" => O::Rcp,
        "sqrt" => O::Sqrt,
        "rsqrt" => O::Rsqrt,
        "sin" => O::Sin,
        "cos" => O::Cos,
        "exp2" => O::Exp2,
        "log2" => O::Log2,
        "ld" => O::Ld(space().ok_or("ld needs a state space: .global .local .arg")?),
        "st" => O::St(space().ok_or("st needs a state space: .global .local")?),
        "atom" => O::Atom(
            space().ok_or("atom needs .global or .local")?,
            atom_op().ok_or("atom needs an operation: .add .min .max .exch .cas .and .or .xor")?,
        ),
        "atom.noret" => O::AtomNoret(
            space().ok_or("atom.noret needs .global or .local")?,
            atom_op().ok_or("atom.noret needs an operation: .add .min .max .and .or .xor")?,
        ),
        "fence" => O::Fence,
        "bra" => O::Bra,
        "exit" => O::Exit,
        "nop" => O::Nop,
        "barrier.wait" => O::BarrierWait(fence),
        "barrier.arrive" => O::BarrierArrive(fence),
        "grid.sync" => O::GridSync,
        "wgreduce" => O::WgReduce(red("wgreduce")?),
        "wgscan" => O::WgScan(red("wgscan")?, scan),
        "wgbcast" => O::WgBcast,
        "sgvote" => O::SgVote(
            b.find(|v| if let ModValue::Vote(m) = v { Some(m) } else { None })
                .ok_or("sgvote needs a mode: .any .all .ballot")?,
        ),
        "sgshuffle" => O::SgShuffle(
            b.find(|v| if let ModValue::Shfl(m) = v { Some(m) } else { None })
                .ok_or("sgshuffle needs a mode: .idx .up .down .xor")?,
        ),
        "sgreduce" => O::SgReduce(red("sgreduce")?),
        "sgscan" => O::SgScan(red("sgscan")?, scan),
        "tmac" => O::Tmac(
            b.find(|v| if let ModValue::Tile(t) = v { Some(t) } else { None })
                .ok_or("tmac needs a tile shape: .m8n8k8 or .m16n16k16")?,
        ),
        "chan.send" => O::ChanSend,
        "chan.recv" => O::ChanRecv,
        "chan.trysend" => O::ChanTrySend,
        "chan.tryrecv" => O::ChanTryRecv,
        "chan.count" => O::ChanCount,
        _ => match xop {
            Some((unit, func)) => O::Xop { unit, func },
            None => return Err(format!("`{}` has no opcode", info.name)),
        },
    })
}
