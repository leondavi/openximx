<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# Using the `openximx` crate

The `openximx` crate is the ISA's toolchain as a Rust library: the `.ximx`
front end, the IR and its validator, the canonical text emitter, the
binary form, diagnostics, the formatter, the linter, the instruction
tables, the static analyses and the conformance runner. It defines and
checks OpenXIMX; it does not execute it. This page shows the common tasks,
one example each. `cargo test` compiles and runs every Rust example here
as a doctest (`GuideDoctests` in `src/lib.rs`).

The reference pages give the details: [tools](../reference/tools.md),
[analyses](../reference/analysis.md) and the
[binary form](../reference/binary-form.md). The public API is listed in
[DESIGN.md §3.4](../../DESIGN.md#34-public-api-surface-of-the-crate).

## Add the dependency

The crate needs Rust 1.87 or later. Its dependencies are `serde`,
`serde_json` and `toml`.

```toml
[dependencies]
openximx = { git = "https://github.com/leondavi/openximx" }
```

## Assemble a kernel and report its errors

`assemble` runs the front end and the validator. On success it returns an
`Assembly`: the module, a source map from instructions to byte spans, and
the warnings. On failure the `Error` holds every diagnostic, each with a
stable code, a span and a help line; `diag::render` prints one as a
compiler would.

```rust
use openximx::diag::{self, Style};
use openximx::{assemble, AsmOptions, SourceFile};

let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    mov.u32 r1, 2\n    exit\n");
let asm = assemble(&src, &AsmOptions::default()).unwrap();
assert_eq!(asm.module.kernels()[0].name(), "k");
assert!(asm.warnings.is_empty());

let bad = SourceFile::new("bad.ximx", ".ximx 0.1\n.kernel k\n    mvo.u32 r1, 2\n");
let err = assemble(&bad, &AsmOptions::default()).unwrap_err();
assert_eq!(err.first().code().as_str(), "E103");
let text = diag::render(err.first(), &bad, Style::Human { color: false });
assert!(text.contains("did you mean `mov`?"));
```

`diag::render_json` writes diagnostics as JSON for tools, and
`diag::explain(code)` returns a code's catalogue entry: its meaning, an
example and the fix ([appendix C](../../spec/appendix-c-diagnostics.md)).

## Lint and format

`lint::check` reports what assembles but is probably wrong (W1xx), style
notes (N2xx) and mode-portability notes (X3xx). `fmt::format` returns the
canonical layout of a file with its comments kept: one instruction per
line, indented by four spaces, operands separated by a comma and a space,
and the comments of a run of lines aligned in one column.

```rust
use openximx::fmt::{format, FormatOptions};
use openximx::lint::{check, LintOptions};
use openximx::SourceFile;

let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    add.u32 r1, r0, 1\n    exit\n");
let notes = check(&src, &LintOptions::default()).unwrap();
assert!(notes.iter().any(|d| d.code().as_str() == "W102"), "r0 is read before it is written");

let messy = SourceFile::new("m.ximx", ".ximx 0.1\n.kernel k\nmov.u32   r1,2 // one\n exit\n");
let tidy = format(&messy, &FormatOptions::default()).unwrap();
assert_eq!(tidy, ".ximx 0.1\n.kernel k\n    mov.u32 r1, 2               // one\n    exit\n");
```

## Find the reconvergence points and the divergent branches

`analysis::Analysis::new` runs every analysis of one kernel: the
control-flow graph, the post-dominators and reconvergence points (spec
chapter 10), loops, divergence, spin loops and liveness. It accepts any
type that implements `analysis::CfgView`; the IR's `Kernel` does.

```rust
use openximx::analysis::Analysis;
use openximx::ids::Pc;
use openximx::{assemble, AsmOptions, SourceFile};

let src = SourceFile::new(
    "if_else.ximx",
    ".ximx 0.1
.kernel if_else
    mov.u32 r0, %lane
    and.u32 r1, r0, 1
    cmp.eq.u32 p0, r1, 0
    @p0 bra EVEN
    mov.u32 r2, 3
    bra JOIN
EVEN:
    mov.u32 r2, 2
JOIN:
    exit
",
);
let module = assemble(&src, &AsmOptions::default()).unwrap().module;
let kernel = &module.kernels()[0];
let analysis = Analysis::new(kernel);

// The branch at pc 3 depends on %lane, so it can diverge, and its lanes
// rejoin at JOIN, its immediate post-dominator.
let branch = Pc(3);
assert!(analysis.divergence().is_divergent_branch(branch));
assert_eq!(analysis.reconv().reconvergence(branch), kernel.label_pc("JOIN"));
```

`analysis::Report` writes the results as the `analyze-1` JSON report, and
`lint::portability` turns them into the X301-X305 notes.

## Encode and decode the binary form

`encode` writes a module as `.xbin`; `decode` reads it back, checking
every byte and then running the same validator as the text front end.
With `check_canonical`, only the one canonical encoding of each
instruction is accepted.

```rust
use openximx::{assemble, decode, encode, to_text, AsmOptions, DecodeOptions, SourceFile};

let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    mov.u32 r1, %lane\n    exit\n");
let module = assemble(&src, &AsmOptions::default()).unwrap().module;
let bytes = encode(&module).unwrap();
let back = decode(&bytes, DecodeOptions::new().check_canonical(true)).unwrap();
assert_eq!(back, module);
assert!(to_text(&back).contains("mov.u32 r1, %lane"));
```

`to_text` gives the canonical text of any module, also one decoded from a
binary, and that text assembles back to the same module.

## Run the conformance suite against your implementation

The runner in `openximx::conform` loads the suite, judges every result and
writes the reports; an implementation only executes launches. To run the
suite on your own simulator, implement `conform::Target`: describe the
implementation, declare its configuration points, and run one `Job` at a
time. This sketch declares one SIMT point and skips every launch, so only
the toolchain tests decide the verdict:

```rust
use openximx::conform::{load, run, suite_dir, Column, Declaration, Job, Outcome, Point, RunOptions, Target};

struct MySim {
    declaration: Declaration,
}

impl Target for MySim {
    fn describe(&self) -> String {
        "mysim 0.1".to_string()
    }
    fn declaration(&self) -> &Declaration {
        &self.declaration
    }
    fn run(&self, job: &Job<'_>) -> Outcome {
        // A real target configures itself from `job.point` and
        // `job.settings`, launches `job.entry` of `job.module` with
        // `job.launch`, `job.buffers` and `job.params`, and returns
        // `Outcome::Done` with the final buffers, or how the launch ended.
        Outcome::Skip(format!("{} is not implemented in this sketch", job.test))
    }
}

let target = MySim { declaration: Declaration::new("mysim", vec![Point::new("simt", Column::Simt)]) };
let suite = load(&suite_dir()).unwrap();
let report = run(&suite, Some(&target), &RunOptions::default().with_only(&["text.int.*"]));
assert!(report.passed(), "{}", report.to_human());
```

[Running and writing conformance tests](conformance.md) explains the
suite, the points file and the reports.
