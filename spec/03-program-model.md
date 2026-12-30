# 3. Program model

This chapter defines how a kernel is launched: the thread hierarchy, residency, the kernel interface (parameters), the declarations a kernel makes about its needs, and the checks a launch performs. Rules carry anchors `{#prog-model-…}`.

## 3.1 Hierarchy

- A **launch** runs one kernel over a **grid** of **work-groups** (WGs). The grid has `%nwg.x × %nwg.y × %nwg.z` WGs; each WG has `%wgsize.x × %wgsize.y × %wgsize.z` threads. Both are fixed for the launch.
- A **thread** (SPIR-V: invocation; OpenCL: work-item) has its own registers and predicates (chapter 4).

**R3.1** {#prog-model-linear} The **linear thread id** of a thread in its WG is `lid.x + wgsize.x · (lid.y + wgsize.y · lid.z)`. Its **global id** in dimension *d* is `%gid.d = %wgid.d · %wgsize.d + %lid.d` (modulo 2^32).

**R3.2** {#prog-model-sg} A WG is divided into **sub-groups** (SGs) of `%sgsize` threads with consecutive linear thread ids: SG *s* holds linear ids `s·%sgsize` to `(s+1)·%sgsize − 1`, and the thread with linear id *t* has `%lane = t mod %sgsize` and `%sgid = ⌊t / %sgsize⌋`. If the WG size is not a multiple of `%sgsize`, the last SG is **partial**: its missing lanes are not threads, are never live, and never participate in a tangled instruction. `%sgsize` is implementation-defined, 1 to 64, and the same for every SG of a launch: a thread of a partial SG reads the configured width in `%sgsize`, not the number of its SG's threads.

## 3.2 Residency

**R3.3** {#prog-model-residency} A WG is **resident** from its dispatch to the exit of its last thread. Only threads of resident WGs make progress (chapter 14). A **cooperative launch** makes every WG of the grid resident at once, or is refused before any thread runs. Outcome class: implementation-defined (how many WGs are resident); erroneous (a cooperative launch that cannot be made resident).

## 3.3 Kernel interface (ABI)

**R3.4** {#prog-model-params} A kernel's parameters are declared by `.params` with a kind per parameter: `buffer` (a 32-bit device address of a global-memory buffer), `int` (a 32-bit integer), `float` (a binary32 value) or `scalar` (a 32-bit value of undeclared type). Parameter *i* occupies argument slot *i*, one 32-bit word; `ld.arg d, [i]` reads slot *i*. The argument space is read-only during the launch and the same for every thread (chapter 4 §4.5).

**R3.5** {#prog-model-binding} A host binds arguments in order: the *i*-th buffer argument to the *i*-th `buffer` parameter, the *i*-th scalar argument to the *i*-th non-buffer parameter. An `int` parameter takes an integer value (a float argument MUST be a whole number); a `float` parameter takes a number, converted to the nearest binary32; a `scalar` parameter takes either, an integer as its 32-bit two's-complement pattern and a float as its binary32 pattern. A launch whose arguments do not match the parameters in number or kind MUST be refused with E506.

Note (informative): the count form `.params N` of earlier releases declares no kinds (chapter 7, table 7.4-B); with it, or with no `.params`, the host's arguments are bound by position and E502 is not checked.

**R3.6** {#prog-model-resources} `.reg N` (1-255) declares the general registers per thread the kernel may use; a kernel that names a register `rN` or above is invalid (E501, V-18). Without `.reg`, the kernel uses the highest register it names plus one. `.local N` declares `N` bytes of local memory per WG (default 0). An implementation MUST refuse a launch whose register count or local-memory size exceeds its limits (implementation-defined, chapter 4).

## 3.4 Declarations

**R3.7** {#prog-model-progress} `.progress sg` declares that the kernel needs independent forward progress between threads of one SG (for example a lock taken by one lane and waited for by another). A launch in a configuration whose progress class does not provide it MUST be refused with E603, naming the class (chapter 14, R14.6). Outcome class: erroneous.

**R3.8** {#prog-model-model-alias} `.model m1, m2, …` (with models from `simt its mimd dualflow simd sisd`) is accepted as a legacy spelling. It declares that the kernel needs a progress class at least as strong as that of the weakest listed model, with each model's class taken from chapter 14, R14.8 (`dualflow` counts as yield-based, the class DualFlow gives when it splits; a DualFlow configuration that never splits has SIMT's class and is refused for such a kernel); the list is a set and its order has no meaning (chapter 8 §8.8.5). `.model any` means the same as no `.model`. A launch that does not meet the requirement MUST be refused with E603.

## 3.5 Launch checks

**R3.9** {#prog-model-launch-checks} Before any thread runs, a launch MUST check, and refuse with the given code:

| Check | Code |
|---|---|
| the named kernel exists in the module | E505 |
| the arguments match the parameters | E506 |
| the configuration provides the declared progress class (`.progress`, `.model`) | E603 |
| the kernel uses no mode exception of the column (`tmac` under MIMD) | E603 |
| a `sgvote.ballot.b32` is used only with `%sgsize` ≤ 32 | E604 |
| every barrier thread count satisfies B-2 (a multiple of `%sgsize`, at most the WG size) | E605 |
| registers and local memory are within the implementation's limits | implementation-defined code |
| a cooperative launch can be made fully resident (when the kernel uses `grid.sync`) | implementation-defined code |

Checks that depend on run-time values (WG collectives at different instructions, chapter 12 R12.6; misaligned and out-of-bounds accesses, chapter 4 R4.9-R4.10; deadlock and livelock) stop the launch when they occur, with the run-time codes of chapter 17 §17.5.

## 3.6 Programs and roles

MIMD programs, roles and channels (`.program`, `.role`, `.channel`, `chan.*`, `%role`, `%rlid`, `%rsize`) group several kernels into one launch with FIFOs between them. They are specified in outline in chapter 12 §12.8 and are not runnable in OpenXIMX 0.1 implementations unless they declare the `programs` capability (chapter 16); the binary container 1.0 does not encode them (chapter 8 §8.8.8).
