# 16. Versions and capabilities

Rules carry anchors `{#ver-…}`.

## 16.1 Versions

**R16.1** {#ver-numbering} The ISA version is `MAJOR.MINOR`. It is written in the `.ximx` header (chapter 7, R7.1) and in the `.xbin` header (`isa_major`, `isa_minor`, chapter 8 §8.8.2). A minor version adds only previously reserved encodings (chapter 8 §8.12), new directives, new modifiers, new diagnostics and new capabilities; it never changes the meaning or validity of a module that was valid in an earlier minor version. A major version MAY change meanings. Major version 0 is the exception (R16.2a).

**R16.2** {#ver-accept} An implementation of version x.y MUST accept modules of version x.z with z ≤ y, and MUST refuse a module of any other version before interpreting its content: text with E601, binary with E803. (Refusing a newer minor version up front gives a clear message instead of a failure at the first unknown construct, and makes text and binary accept the same versions.)

**R16.2a** {#ver-zero} While the major version is 0, the promises of R16.1, R16.7 and R16.8 do not hold: a new minor version MAY change the meaning, the validity or the encoding of any module, without a deprecation period. An implementation of version 0.y MUST accept modules of version 0.y and MUST refuse a module of any other version, older or newer, with the codes of R16.2. Appendix E lists every such change. Version 1.0 starts the compatibility that R16.1 and R16.2 describe.

Note (informative): a file written for 0.1 therefore needs a new version line, and perhaps other changes, for an implementation of 0.2; reading it with changed rules would run a kernel that means something else. A release of the specification or of a toolchain has a third number (`0.1.0`), which is not part of the ISA version and never appears in a file: the releases 0.1.0 and 0.1.1 define the same language.

Note (informative): the crate's front end refuses both older and newer minor versions (chapter 8 §8.14, item 9).

The binary container has its own version (`container_major.container_minor`, chapter 8 §8.11), which changes independently of the ISA version, because it versions the layout of the file and not the language. OpenXIMX 0.1 uses container version 1.0.

## 16.2 Capabilities

**R16.3** {#ver-capabilities} A capability names an optional feature that an implementation MAY lack. An implementation MUST refuse, at launch, a kernel that uses a feature of a capability it lacks (E603 for `matrix` under a column that cannot run it; an implementation-defined launch error otherwise), and MUST NOT run it with different semantics.

| Capability | Features | Required in 0.1? |
|---|---|---|
| `matrix` | `tmac` (appendix B) | no |
| `f16` | the types `f16`, `bf16`, `f16x2`, `bf16x2` | no |
| `sg64` | `%sgsize` = 64 | no |
| `channels` | `chan.*`, `.channel` | no |
| `programs` | `.program`, `.role`, `%role`, `%rlid`, `%rsize` | no |

Every other feature of this specification is required. A conformance test lists the capabilities it needs in `requires`; a test whose capability is missing reports SKIP, not FAIL (chapter 17).

**R16.4** {#ver-query} An implementation MUST document which capabilities it provides and its implementation-defined limits (appendix A: `%sgsize` values, registers per thread, local memory per WG, residency), in a form the conformance runner can read (the points file, chapter 17 §17.3).

## 16.3 Stability promises

**R16.5** {#ver-stable-codes} A diagnostic code, once published, keeps its meaning in every later version: it is never reused for another condition. A code may be retired; it is then never reissued. Message texts may change.

**R16.6** {#ver-stable-anchors} A rule anchor, once published, keeps its meaning. A rule that changes meaning gets a new anchor; the old one is listed in appendix E as retired.

**R16.7** {#ver-stable-encoding} An encoding assigned in a published version never changes within its major version (chapter 8 §8.11), from version 1.0 on (R16.2a). The extension range OPC 0x80-0xFF is never used by standard opcodes.

## 16.4 Deprecation

**R16.8** {#ver-deprecation} A feature is deprecated by an entry in appendix E and a warning when it is used, for at least one minor version before a major version removes it. Older spellings (appendix D) are accepted without warning by default; `--strict` linting reports them (N201).
