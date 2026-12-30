# Appendix D. Relation to simpipe's `.simt` language (informative)

## D.1 Two languages, one engine

- simpipe's `.simt` language, its assembler and its SIMT model stay unchanged ("both, not a rename"). They are not part of this specification.
- Both front ends lower to simpipe's engine IR, so a `.simt` kernel and an equivalent `.ximx` kernel run identically, apart from the differences in D.2.
- The OpenXIMX front end lives in the openximx crate; the `.simt` front end stays in simpipe (`gpu/asm.rs`, frozen).

## D.2 What `.ximx` adds or changes

| Area | `.simt` | `.ximx` (OpenXIMX 0.1) |
|---|---|---|
| version header | none | `.ximx MAJOR.MINOR` (chapter 7) |
| progress declaration | `.model` list | `.progress sg`, with `.model` kept as an alias (chapter 3) |
| placement hints | none | `bra.thin`, `bra.wide`, `.hint` (chapter 15) |
| strong unordered accesses | none (`.cg` used as a stand-in) | `ld.global.relaxed.S`, `st.global.relaxed.S` (chapter 13) |
| ballot above 32 lanes | `.b32` truncates lanes 32-63, with a warning | `.b32` refused at launch (E604); `sgvote.ballot.b64` (chapter 11) |
| float bit patterns | hexadecimal integers | also `0fXXXXXXXX` (chapter 7) |
| lexical rules | permissive | stricter integer, float and predicate grammar (chapter 7 §7.2) |
| limits | `r255` accepted with a configuration change; 256 extension names | `r0`-`r254`; 128 extension names (chapter 8 §8.8.9) |
| collectives in divergent code (ITS, MIMD) | layout-dependent rendezvous | dynamic instances, identical in every column (chapter 11) |
| `%sgid` | the SG's slot in its compute unit | the SG's index in its WG (chapter 4) |
| binary form | none | `.xbin` (chapter 8) |

## D.3 Older spellings accepted by the `.ximx` front end

Every spelling below assembles to exactly the same IR as its primary spelling, and the canonical text shows the primary spelling.

| Older | Primary |
|---|---|
| `setp` | `cmp` |
| `selp` | `sel` |
| `mad.lo` | `mad` |
| `ld.param` | `ld.arg` |
| `bar.sync`, `bar` | `barrier.wait` |
| `bar.arrive` | `barrier.arrive` |
| `membar` | `fence` |
| `red` | `atom.noret` |
| `vote` | `sgvote` |
| `shfl` | `sgshuffle` |
| `ex2`, `lg2` | `exp2`, `log2` |
| `popc`, `brev` | `popcount`, `bitrev` |
| `ret` | `exit` |
| modifiers `.shared`, `.param` | `.local`, `.arg` |
| scopes `.cta`, `.gl` | `.wg`, `.dev` |
| shuffle mode `.bfly` | `.xor` |
| `%r5` | `r5` |
| directives `.regs`, `.shared`, `.param` | `.reg`, `.local`, `.params` |

The modifiers dropped at parse (`.lo`, `.sync`, `.pred`, `.uni`, `.rn` outside `cvt`, `.approx`, `.nc`, `.ca`, `.cg` outside `ld.global`, `.relaxed` on atomics) are listed in chapter 7, table 7.4-B.

## D.4 Translating a `.simt` kernel to `.ximx`

1. Add `.ximx 0.1` as the first line. Rename the file to `.ximx`.
2. Replace `.model its, mimd` (or any list used for a lock or another wait between threads of one SG) by `.progress sg`.
3. Replace `.cg` loads used as polls of a flag by `ld.global.relaxed.dev` (or `.acquire` when the poll must order later reads, chapter 13 §13.9).
4. Replace any `sgvote.ballot.b32` that may run with `%sgsize` above 32 by `sgvote.ballot.b64 {rN, rN+1}`.
5. If a kernel reads `%sgid` expecting the SG's slot in the compute unit, use `%cuid` and the linear thread id instead; `%sgid` is now the SG index in the WG.
6. Check registers: `r255` is not available.
7. Run `simpipe ximx check` (diagnostics, appendix C) and `simpipe ximx fmt --primary` to rewrite older spellings.

Older spellings need no change: the `.ximx` front end accepts them (D.3).
