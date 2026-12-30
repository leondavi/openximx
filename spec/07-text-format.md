# 7. Text format (`.ximx`)

The text form is the primary interchange format of OpenXIMX. This chapter gives its lexical rules, its complete grammar, its directives, the order in which a line becomes an IR instruction, and the canonical form that makes text and IR round-trip exactly. Rules carry anchors `{#text-…}`.

## 7.1 Files and versions

**R7.1** {#text-file} A `.ximx` file is UTF-8 text, one statement per line. It MAY begin with a version header `.ximx MAJOR.MINOR` (default 0.1), which MUST be the first statement and MUST appear at most once (E102). The file holds one or more kernels; a kernel starts at `.kernel NAME` and extends to the next `.kernel` or `.program`, or to the end of the file, and MAY be closed by `.end`. Lines before the first `.kernel` form a kernel named `kernel`. A version that the implementation does not read is refused with E601 (chapter 16, R16.2 and R16.2a).

**R7.2** {#text-implicit-exit} The front end appends an unguarded `exit` to a kernel whose last instruction is not an unguarded `exit` or an unguarded `bra`. The appended `exit` is part of the IR (so the canonical text shows it), and labels written after the last written instruction name it. When the last written instruction is an unguarded `exit` or `bra`, nothing is appended, and a label written after it names the position `code_count` (one past the last instruction): it is kept in the IR and printed by the canonical text in the same place, but it names no instruction, so a `bra` to it is E403. Every kernel therefore ends with an unguarded `exit` or `bra` (the binary form enforces the same rule, chapter 8 R8.30), which makes both round trips exact: text → IR → text keeps such a label without adding an `exit`, and binary → IR → binary keeps `pc = code_count` in `SYMS`.

## 7.2 Lexical rules

**R7.3** {#text-lexical} The lexical rules are:

1. **Comments** run from `//` or `#` to the end of the line. A `#` inside an operand starts a comment there (`0x10#20` is `0x10`; the linter warns, W106).
2. **Case.** Mnemonics, modifiers and directive names are case-insensitive. Registers, predicates, special registers, labels and kernel names are case-sensitive (`R0` is E201).
3. **Names** (kernels, extension units, channels, roles) match `[A-Za-z_][A-Za-z0-9_]*`. `.kernel` MUST be followed by whitespace and a name (E105).
4. **Labels** match `[A-Za-z0-9_.$]+` followed by `:`; several labels may precede one instruction. A label that looks like a register (`r0:`) is accepted; the linter warns.
5. **Integer literals:** `[+-]? ( digits | 0[xX] hexdigits | 0[bB] bindigits )`; `_` is allowed only between two digits; no sign after a prefix. A value outside −2^31 .. 2^32−1, or outside the slot's type (chapter 5, R5.10), is E204.
6. **Float literals:** decimal forms (`1.5`, `-2e3`, `.5`, `1.5f`), `inf`, `infinity` and `nan` in any case with an optional sign, and `0fXXXXXXXX` with exactly 8 hexadecimal digits for an exact binary32 pattern (PTX ISA 9.5 §4.5.2).
7. **Predicates:** `p` followed by one digit 0-7. A negation `!` precedes the predicate (`!p1`). A `p`-operand that is not `p0`-`p7` is E202.
8. **Registers:** `r` followed by a decimal number 0-254, with no leading sign; `%r` is an older spelling (appendix D). `r255` and above are E201.
9. **Operands** are separated by commas; a trailing comma after the last operand is ignored with warning W105. A `;` is not a separator.

## 7.3 Grammar

**R7.4** {#text-grammar} The grammar, in ISO/IEC 14977 EBNF (`|` choice, `[ ]` option, `{ }` repetition, terminals in quotes, `(* *)` comments). Whitespace other than newlines may appear between tokens; `NL` is the end of a line; comments are removed first.

```ebnf
file        = [ version ] { unit } ;
version     = ".ximx" , major , "." , minor , NL ;               (* first statement only *)
unit        = kernel | program ;
kernel      = [ ".kernel" , name , NL ] , { kdirective | line } , [ ".end" , NL ] ;
kdirective  = ( params | reg | local | model | progress | hint ) , NL ;
params      = ( ".params" | ".param" ) , ( count | kind , { [ "," ] , kind } ) ;
kind        = "buffer" | "scalar" | "int" | "float" ;
reg         = ( ".reg" | ".regs" ) , count ;                     (* 1 to 255 *)
local       = ( ".local" | ".shared" ) , count ;                 (* bytes *)
model       = ".model" , ( "any" | modelname , { [ "," ] , modelname } ) ;
modelname   = "simt" | "its" | "mimd" | "dualflow" | "simd" | "sisd" ;
progress    = ".progress" , "sg" ;
hint        = ".hint" , label , hintkey , "=" , hintvalue ;
hintkey     = name ;                                             (* 0.1 knows "region" *)
hintvalue   = name ;                                             (* "thin" | "wide" for region *)
program     = ".program" , name , NL , { pline , NL } , ".end" , NL ;   (* planned *)
pline       = ".role" , name , "kernel=" , name , "threads=" , count
            | ".channel" , name , "depth=" , count
            | ".local" , count ;
line        = { label , ":" } , [ [ guard ] , instruction ] , NL ;
guard       = "@" , [ "!" ] , predicate ;
instruction = mnemonic , { "." , modifier } , [ operand , { "," , operand } , [ "," ] ] ;
mnemonic    = letter , { letter | digit } ;
modifier    = ( letter | digit ) , { letter | digit | "_" } ;
operand     = register | [ "!" ] , predicate | special | immediate
            | memref | vector | label | name ;                   (* label: bra target; name: channel *)
register    = "r" , regnumber ;                                  (* 0 to 254 *)
predicate   = "p" , ( "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" ) ;
special     = "%" , letter , { letter } , [ "." , ( "x" | "y" | "z" ) ] ;
memref      = "[" , ( register , [ ( "+" | "-" ) , integer ] | integer ) , "]" ;
vector      = "{" , register , { "," , register } , "}"
            | "{" , register , ".." , register , "}" ;           (* consecutive, 1 to 64 *)
immediate   = integer | float ;
integer     = [ "+" | "-" ] , ( decdigits | ( "0x" | "0X" ) , hexdigits | ( "0b" | "0B" ) , bindigits ) ;
float       = [ "+" | "-" ] , ( decimal | "inf" | "infinity" | "nan" ) | "0f" , hex8 ;
decimal     = ( decdigits , [ "." , [ decdigits ] ] | "." , decdigits ) , [ exponent ] , [ "f" ] ;
exponent    = ( "e" | "E" ) , [ "+" | "-" ] , decdigits ;
decdigits   = digit , { [ "_" ] , digit } ;
hexdigits   = hexdigit , { [ "_" ] , hexdigit } ;
bindigits   = bindigit , { [ "_" ] , bindigit } ;
hex8        = hexdigit , hexdigit , hexdigit , hexdigit , hexdigit , hexdigit , hexdigit , hexdigit ;
regnumber   = digit , { digit } ;
count       = decdigits | ( "0x" | "0X" ) , hexdigits ;
major       = decdigits ;   minor = decdigits ;
name        = ( letter | "_" ) , { letter | digit | "_" } ;
label       = ( letter | digit | "_" | "." | "$" ) , { letter | digit | "_" | "." | "$" } ;
letter      = "A" | … | "Z" | "a" | … | "z" ;
digit       = "0" | … | "9" ;   bindigit = "0" | "1" ;
hexdigit    = digit | "A" | … | "F" | "a" | … | "f" ;
```

Where a token could be read two ways (a label that looks like a register, `inf` as a label), the operand is read by the kind the instruction's signature expects in that slot (chapter 6 §6.5): `bra` reads a label, a value slot reads a register, special register or immediate. In a slot that accepts a vector (V) but not a register (R), a register `rN` is read as the one-register vector `{rN}` (the canonical text writes `{rN}`).

**R7.5** {#text-directive-args} Each directive takes exactly the arguments the grammar gives; extra arguments are E105. `.params`, `.reg`, `.local`, `.model` and `.progress` appear at most once per kernel (E105). A `.reg` argument outside 1-255 is E105 (chapter 8 §8.8.9).

## 7.4 Decode rules (text to IR), in order
1. Lex the line into tokens with byte spans.
2. Split the mnemonic into base and modifiers, lower-cased. Map older spellings to primary spellings (table 7.4-A and appendix D), then **drop** every modifier of table 7.4-B. A dropped modifier leaves no trace in the IR (chapter 6, R6.1).
3. Look up the table entry by base mnemonic (E103 if unknown).
4. Bind modifiers to the entry's modifier groups (chapter 6 §6.4; E302 on an unknown, duplicate or conflicting modifier, E303 on a missing one) and fill the IR fields. Absent groups take their defaults (chapter 6, R6.2).
5. Bind operands to the entry's operand signature, slot by slot (chapter 6 §6.5; E104 on a count mismatch, E201-E206 on a kind or value mismatch).
6. Validate the instruction against chapter 6 §6.6 (V-1 to V-17, and V-21).
7. After the whole kernel: resolve labels (E401, E402), check the kernel rules V-18 to V-20 and V-22, and compute the CFG and reconvergence points (chapter 10).

Every diagnostic carries a code and a byte span.

**R7.6** {#text-drop-modifiers} {#text-decode-order} The front end MUST apply steps 1-7 in this order, and MUST drop exactly the modifiers of table 7.4-B. A binary module is checked by the same step-6 and step-7 rules (chapter 8, R8.24).

Table 7.4-A. Accepted spellings that map onto IR values (besides the older spellings of appendix D):

| Written | Means | Where |
|---|---|---|
| `.rn` | RN | `cvt` int → float, and float → int (same as `.rni`) |
| `.rz`, `.rm`, `.rp` | RZ, RM, RP | `cvt` float → int (same as `.rzi`, `.rmi`, `.rpi`) and `cvt` narrowing |
| `.rzi`, `.rni`, `.rmi`, `.rpi` | RZ, RN, RM, RP | `cvt` float → int and same-format float → float |
| `.bfly` | `xor` | `sgshuffle` |
| `.cta`, `.gl` | `wg`, `dev` | scopes |
| `.shared`, `.param` | `local`, `arg` | spaces |

Table 7.4-B. Modifiers accepted and dropped at parse:

| Modifier | Where it is dropped | Why |
|---|---|---|
| `.lo` | everywhere (`mad.lo`, `mul.lo`) | the low half is the default |
| `.sync` | everywhere except `grid.sync` | older spellings (`bar.sync`, `vote.sync`) |
| `.pred` | everywhere | older spelling of a predicate result |
| `.uni` | everywhere | older uniformity marker. It leaves no trace in any instruction; a toolchain MAY record it as linter input (X305), which is not part of module equality and has no binary encoding in container 1.0 (chapter 8, R8.2a) |
| `.rn` | everywhere except `cvt` | every other floating-point operation already rounds to nearest even |
| `.rz`, `.rn`, `.rm`, `.rp` | `cvt` same-format float → float | same-format rounding loses no precision; only the integral forms `.rzi`… change the value |
| `.approx` | everywhere | results are computed as chapter 9 specifies |
| `.nc`, `.ca` | everywhere | cache operators with no functional effect |
| `.cg` | everywhere except `ld.global` | `.cg` is a cache hint of global loads only; dropping it elsewhere keeps the kernels of earlier releases assembling. The IR rule V-7 forbids the hint on other loads, which only a binary can carry |
| `.relaxed` | `atom`, `atom.noret` | relaxed is the default order of atomics |
| `.model any` (the directive) | — | means the same as no `.model` (chapter 3, R3.8) |
| `.params N` (the count form of the directive) | — | an older form that declares nothing: it records no parameter kinds, and V-9's E502 check applies only to a kinds list |

## 7.5 Directives with constrained arguments and limits
The architectural limits of chapter 8 §8.8.9 apply to text: `r255` is E201; `.reg N` needs 1 ≤ N ≤ 255 (E105; `.reg 0` is refused because the binary form uses 0 for "no `.reg`"); more than 128 extension-unit names is E503; more than 2^24 instructions in a kernel or more than 65,535 kernels in a file is E507.

**R7.7** {#text-hint-directive} `.hint LABEL region=thin` and `.hint LABEL region=wide` mean the same as writing `bra.thin` or `bra.wide` on the `bra` that `LABEL` labels; it is E105 if `LABEL` does not label a `bra` or the value is not `thin` or `wide`. Any other key is reported with warning W108 and dropped, as a binary decoder ignores an unknown `HINT` key (chapter 8, R8.31). A hint on an unguarded `bra` is accepted (it has no effect; the linter warns, W109). Implementation-defined hint keys (chapter 8 §8.8.6) have no text spelling in OpenXIMX 0.1.

## 7.6 Canonical text form and round trip

**R7.8** {#text-canonical} The canonical text of a module is:

1. `.ximx MAJOR.MINOR` once, as the first line;
2. per kernel, in module order: `.kernel NAME`; then the directives that are present, in the order `.params` (as a kinds list), `.reg`, `.local`, `.model` (the set in the order `simt its mimd dualflow simd sisd`), `.progress sg`; then one instruction per line, indented by four spaces, each preceded by its labels on their own lines (`NAME:`), in source order, or `L<pc>:` for a branch target with no known label; no `.end`;
3. operands separated by `, `; registers `rN`; vectors `{rA..rB}` (or `{rA}` for one register); memory references `[rB]`, `[rB+N]`, `[rB-N]` or `[N]`;
4. immediates that reassemble to the same 32 bits: for `s32`, `s8` and `s16` slots the signed decimal value; for other integer slots the unsigned decimal value; for `f32` the shortest decimal that rounds to the same pattern, `inf`, `-inf`, or `0fXXXXXXXX` for a NaN; for `f16`, `bf16` and the packed types the shortest decimal that rounds to the same pattern, or the hexadecimal bit pattern when no number gives it (a NaN, or packed halves that differ).

Placement hints are printed as `bra.thin` and `bra.wide`, never as `.hint` directives.

**R7.9** {#text-canonical-mnemonic} An instruction's canonical spelling is synthesised from its IR fields: the base mnemonic, then the modifier groups in this order, each printed only when its value is not the group's default, except where stated:

1. fixed part of the mnemonic (`barrier.wait`, `barrier.arrive`, `atom.noret`, `grid.sync`);
2. space (always printed: `ld.global`, `ld.arg`, `atom.local`);
3. operation, reduction, comparison, vote mode, shuffle mode, shape, `hi`, or extension unit and function (the function only when not 0); always printed when the instruction has the group;
4. scan kind (`.excl`; inclusive is the default);
5. memory order (`fence.sc`, the default of `fence`, prints as `fence`; the relaxed order of atomics is not printed);
6. scope (`.dev`, the default, is not printed; on a barrier the fence scope is always printed);
7. cache hint (`.cg`);
8. vector width (`.v2`, `.v4`);
9. rounding (always printed on `cvt` when not none, with the spelling of its conversion class, chapter 8 R8.10);
10. placement hint (`.thin`, `.wide` on `bra`);
11. types: the type, then the second type, for every instruction that takes a type suffix (chapter 6 §6.6, type sets), even when the type is the default.

Examples: `ld.global.acquire.wg.u32`, `st.global.v4.f32`, `atom.global.cas.b32`, `sgscan.min.excl.s32`, `cvt.rni.s32.f32`, `cvt.rn.f16.f32`, `tmac.m8n8k8.f32.f16`, `barrier.wait.dev`, `mul.hi.u32`, `bra.thin`, `fence.acq_rel.wg`.

**R7.10** {#text-roundtrip} `assemble(emit(m)) = m` for every valid module `m`, and `emit(assemble(t))` is the canonical form of `t`; `emit` is idempotent on canonical text.
