# References

Every source cited by the specification, in two groups. Each entry gives authors, title, venue, year and a DOI or URL, and how it was verified:

- **Crossref**: the DOI's metadata (title, authors, venue, year) was checked against api.crossref.org on 2026-12-28.
- **fetched**: the cited text was read at the URL on 2026-12-28.
- **UNVERIFIED**: not checked against the source; the entry says why.

### Specifications and standards

- Khronos Group, *SPIR-V Specification*, version 1.6 (unified), §2.2 Terms (invocation, dynamic instance, tangle, tangled instruction, uniform control flow), §2.3 Physical Layout of a SPIR-V Module and Instruction (magic number 0x07230203). https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html (fetched).
- NVIDIA, *Parallel Thread Execution ISA*, version 9.5: §4.5.2 Floating-Point Constants (the `0f` + 8 hex digit exact single-precision form); §8 Memory Consistency Model; §9.7.15 barriers. https://docs.nvidia.com/cuda/parallel-thread-execution/index.html (fetched).
- A. Waterman, K. Asanović, et al. (eds.), *The RISC-V Instruction Set Manual, Volume I: Unprivileged Architecture*, source `src/unpriv/intro.adoc` (illegal all-zero and all-ones encodings; instruction-length encoding) and `src/unpriv/rv32.adoc` (register specifiers at the same position in all formats) and `src/unpriv/rv-32-64g.adoc` (major opcode map; custom-0 to custom-3). https://github.com/riscv/riscv-isa-manual (fetched, branch main).
- W3C, *Portable Network Graphics (PNG) Specification (Third Edition)*, §5.2 PNG signature, §5.4 chunk naming conventions (critical and ancillary chunks), §5.5 CRC algorithm. https://www.w3.org/TR/png-3/ (fetched).
- LLVM Project, *Syntax of AMDGPU Instruction Operands*, "literal": "An instruction may use only one literal, but several operands may refer to the same literal." https://llvm.org/docs/AMDGPUOperandSyntax.html (fetched). AMD's own *RDNA3 Instruction Set Architecture Reference Guide* (2023) could not be fetched (the server refused automated access): UNVERIFIED at AMD's site; the LLVM page stands in for it.
- Khronos Group, *SPV_KHR_maximal_reconvergence*. https://github.khronos.org/SPIRV-Registry/extensions/KHR/SPV_KHR_maximal_reconvergence.html (verified; revision 2, 2024-04-18, read again on 2026-12-30). Chapter 11.
- LLVM Project, *Convergent Operation Semantics*. https://llvm.org/docs/ConvergentOperations.html (verified); *Convergence And Uniformity*. https://llvm.org/docs/ConvergenceAndUniformity.html (verified; the definition of maximal converged-with, and "Extended Cycles: Divergent Exit from a Loop" in the former, read again on 2026-12-30 in the documents' source). Chapters 10, 11.
- LLVM Project, *User Guide for AMDGPU Backend*, memory model ("HRF-indirect with scope inclusion"). https://llvm.org/docs/AMDGPUUsage.html (verified).
- Khronos Group, *Vulkan Specification*, appendix Memory Model. https://docs.vulkan.org/spec/latest/appendices/memorymodel.html (verified).
- Khronos Group, *The OpenCL C Specification* v3.0, §6.15.8 barriers. https://registry.khronos.org/OpenCL/specs/3.0-unified/html/OpenCL_C.html (verified).
- ISO/IEC 14882 working draft, [intro.progress] and [thread.barrier.class]. https://eel.is/c++draft/intro.progress (verified).
- S. Bradner, "Key words for use in RFCs to Indicate Requirement Levels", RFC 2119, 1997, and B. Leiba, "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", RFC 8174, 2017 (BCP 14). https://www.rfc-editor.org/rfc/rfc8174 (verified).
- FSFE, *REUSE Specification* 3.3. https://reuse.software/spec-3.3/ (verified).

### Papers (Crossref unless marked)

- S. Chetput, A. Nallathambi, S. Bowles, J. Cambridge, A. Chitsazzadeh, G. Gundala, Z. Han, J. Hong, G. Hu, R. Nallagatla, A. Patel, K. Pham, A. Ramshanker, H. Yan, F. Zhang, Z. Lagpacan, C. Hughes, K. Pedretti, M. Johnson, T. G. Rogers, "Integrating RISC-V SIMT and Scalar Cores: Loosely to Tightly Coupled", in *High Performance Computing. ISC High Performance 2024 International Workshops*, LNCS, Springer, 2024, pp. 339-353. doi:10.1007/978-3-031-73716-9_24. Full text read from the open copy https://www.osti.gov/servlets/purl/2585015.
- H. J. Siegel, L. J. Siegel, F. C. Kemmerer, P. T. Mueller, H. E. Smalley, S. D. Smith, "PASM: A Partitionable SIMD/MIMD System for Image Processing and Pattern Recognition", *IEEE Transactions on Computers* C-30(12), 1981, pp. 934-947. doi:10.1109/TC.1981.1675732.
- W. W. L. Fung, I. Sham, G. Yuan, T. M. Aamodt, "Dynamic Warp Formation and Scheduling for Efficient GPU Control Flow", MICRO 2007, pp. 407-420. doi:10.1109/MICRO.2007.30.
- J. Meng, D. Tarjan, K. Skadron, "Dynamic Warp Subdivision for Integrated Branch and Memory Divergence Tolerance", ISCA 2010, pp. 235-246. doi:10.1145/1815961.1815992.
- A. ElTantawy, J. W. Ma, M. O'Connor, T. M. Aamodt, "A Scalable Multi-Path Microarchitecture for Efficient GPU Control Flow", HPCA 2014, pp. 248-259. doi:10.1109/HPCA.2014.6835936.
- T. G. Rogers, D. R. Johnson, M. O'Connor, S. W. Keckler, "A Variable Warp Size Architecture", ISCA 2015, pp. 489-501. doi:10.1145/2749469.2750410.
- K.-C. Chen, C.-H. Chen, "Enabling SIMT Execution Model on Homogeneous Multi-Core System", *ACM TACO* 15(1), 2018, pp. 1-26. doi:10.1145/3177960.
- R. Krashinsky, C. Batten, M. Hampton, S. Gerding, B. Pharris, J. Casper, K. Asanović, "The Vector-Thread Architecture", ISCA 2004, pp. 52-63. doi:10.1109/ISCA.2004.1310763.
- Y. Lee, R. Avizienis, A. Bishara, R. Xia, D. Lockhart, C. Batten, K. Asanović, "Exploring the Tradeoffs between Programmability and Efficiency in Data-Parallel Accelerators", ISCA 2011, pp. 129-140. doi:10.1145/2000064.2000080.
- A. ElTantawy, T. M. Aamodt, "MIMD Synchronization on SIMT Architectures", MICRO 2016, pp. 1-14. doi:10.1109/MICRO.2016.7783714.
- N. Brunie, C. Collange, G. Diamos, "Simultaneous Branch and Warp Interweaving for Sustained GPU Performance", ISCA 2012, pp. 49-60. doi:10.1109/ISCA.2012.6237005.
- S. Kalathingal, C. Collange, B. N. Swamy, A. Seznec, "Dynamic Inter-Thread Vectorization Architecture: Extracting DLP from TLP", SBAC-PAD 2016, pp. 18-25. doi:10.1109/SBAC-PAD.2016.11.
- B. Tine, K. P. Yalamarthy, F. Elsabbagh, H. Kim, "Vortex: Extending the RISC-V ISA for GPGPU and 3D-Graphics", MICRO 2021, pp. 754-766. doi:10.1145/3466752.3480128.
- Y. Yang, Y. Zheng, T. Yu, A. Quinn, "HetGPU: The pursuit of making binary compatibility towards GPUs", arXiv:2506.15993, 2025 (verified).
- F. Bourdoncle, "Efficient chaotic iteration strategies with widenings", in *Formal Methods in Programming and Their Applications*, LNCS 735, Springer, 1993. doi:10.1007/BFb0039704 (Crossref title and author; the year is from the LNCS volume, Crossref gives none).
- B. Coutinho, D. Sampaio, F. M. Q. Pereira, W. Meira Jr., "Divergence Analysis and Optimizations", PACT 2011, pp. 320-329. doi:10.1109/PACT.2011.63.
- D. Sampaio, R. Martins de Souza, C. Collange, F. M. Q. Pereira, "Divergence Analysis", *ACM TOPLAS* 35(4), 2013. doi:10.1145/2523815.
- D. Lustig, S. Sahasrabuddhe, O. Giroux, "A Formal Analysis of the NVIDIA PTX Memory Consistency Model", ASPLOS 2019, pp. 257-270. doi:10.1145/3297858.3304043.
- D. R. Hower, B. A. Hechtman, B. M. Beckmann, B. R. Gaster, M. D. Hill, S. K. Reinhardt, D. A. Wood, "Heterogeneous-Race-Free Memory Models", ASPLOS 2014, pp. 427-440. doi:10.1145/2541940.2541981.
- B. R. Gaster, D. Hower, L. Howes, "HRF-Relaxed: Adapting HRF to the Complexities of Industrial Heterogeneous Memory Models", *ACM TACO* 12(1), 2015. doi:10.1145/2701618.
- M. Batty, S. Owens, S. Sarkar, P. Sewell, T. Weber, "Mathematizing C++ Concurrency", POPL 2011, pp. 55-66. doi:10.1145/1926385.1926394.
- J. Alglave, M. Batty, A. F. Donaldson, G. Gopalakrishnan, J. Ketema, D. Poetzl, T. Sorensen, J. Wickerson, "GPU Concurrency: Weak Behaviours and Programming Assumptions", ASPLOS 2015, pp. 577-591. doi:10.1145/2694344.2694391.
- J. Alglave, L. Maranget, M. Tautschnig, "Herding Cats: Modelling, Simulation, Testing, and Data Mining for Weak Memory", *ACM TOPLAS* 36(2), 2014. doi:10.1145/2627752.
- T. Sorensen, A. F. Donaldson, M. Batty, G. Gopalakrishnan, Z. Rakamarić, "Portable Inter-workgroup Barrier Synchronisation for GPUs", OOPSLA 2016, pp. 39-58. doi:10.1145/2983990.2984032.
- T. Sorensen, H. Evrard, A. F. Donaldson, "GPU Schedulers: How Fair Is Fair Enough?", CONCUR 2018, LIPIcs 118, 23:1-23:17. doi:10.4230/LIPIcs.CONCUR.2018.23 (a DataCite DOI, not in Crossref; fetched).
- T. Sorensen, L. F. Salvador, H. Raval, H. Evrard, J. Wickerson, M. Martonosi, A. F. Donaldson, "Specifying and Testing GPU Workgroup Progress Models", *Proc. ACM Program. Lang.* 5(OOPSLA), 2021. doi:10.1145/3485508.
- A. K. Kamath, A. A. George, A. Basu, "ScoRD: A Scoped Race Detector for GPUs", ISCA 2020, pp. 1036-1049. doi:10.1109/ISCA45697.2020.00088.
- M. Khairy, Z. Shen, T. M. Aamodt, T. G. Rogers, "Accel-Sim: An Extensible Simulation Framework for Validated GPU Modeling", ISCA 2020, pp. 473-486. doi:10.1109/ISCA45697.2020.00047.
- P. J. Fleming, J. J. Wallace, "How Not to Lie with Statistics: The Correct Way to Summarize Benchmark Results", *Communications of the ACM*, 1986, pp. 218-221. doi:10.1145/5666.5673.
- A. Gutierrez, B. M. Beckmann, A. Dutu, J. Gross, M. LeBeane, J. Kalamatianos, et al., "Lost in Abstraction: Pitfalls of Analyzing GPUs at the Intermediate Language Level", HPCA 2018, pp. 608-619. doi:10.1109/HPCA.2018.00058.
- Y. Lee, R. Krashinsky, V. Grover, S. W. Keckler, K. Asanović, "Convergence and Scalarization for Data-Parallel Architectures", CGO 2013, pp. 1-11. doi:10.1109/CGO.2013.6494995.
- Z. Jia, M. Maggioni, B. Staiger, D. P. Scarpazza, "Dissecting the NVIDIA Volta GPU Architecture via Microbenchmarking", arXiv:1804.06826, 2018 (fetched; reports "Volta uses one 128-bit word to encode each instruction"). Comparison only.
- A. V. Aho, M. S. Lam, R. Sethi, J. D. Ullman, *Compilers: Principles, Techniques, and Tools*, 2nd ed., Addison-Wesley, 2006, §9.2 (data-flow analysis). Edition checked against the Open Library record for ISBN 978-0-321-48681-3 (2nd edition, Pearson/Addison Wesley, 2006), fetched 2026-12-28; the section number §9.2 is from the book's table of contents, not re-checked (the text is not freely available): UNVERIFIED section.

### Added by the specification text

- IEEE, *IEEE Standard for Floating-Point Arithmetic*, IEEE Std 754-2019. doi:10.1109/IEEESTD.2019.8766229 (Crossref, title). Chapter 5.
- IEEE, *IEEE Standard for Floating-Point Arithmetic*, IEEE Std 754-2008 (minNum and maxNum, §5.3.1). doi:10.1109/IEEESTD.2008.4610935 (Crossref, title and DOI). The clause cited (§5.3.1, minNum and maxNum) is UNVERIFIED: the standard's text is sold by IEEE and could not be fetched; the definitions used are restated in full in chapter 5, R5.6, so the specification does not depend on the clause number. Chapter 5.
- ISO/IEC 14977:1996, *Information technology — Syntactic metalanguage — Extended BNF*. UNVERIFIED: the standard is sold by ISO and the catalogue page refused automated access (2026-12-28). Chapter 7 uses only the notation it restates itself (`|`, `[ ]`, `{ }`, `,`, `;`, quoted terminals, `(* *)` comments), so the grammar does not depend on the standard's text.
- Khronos Group, *SPIR-V Specification* 1.6, revision 9 (unified): §2.2 Terms ("Different loop iterations and different dynamic function-call-site chains yield different dynamic instances"; invocations "may only resume executing the same dynamic instances when all invocations reach the same static instruction"), §2.3 Physical Layout, §2.11 Structured Control Flow, OpControlBarrier. https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html (fetched; quotations and section numbers checked). Chapters 8, 10, 11, 12.
- NVIDIA, *CUDA C++ Programming Guide*, version 13.5: §4.4.8 (cooperative launch), §5.4.4 (warp functions), §5.9 (forward progress). https://docs.nvidia.com/cuda/cuda-programming-guide/ (fetched). Chapters 12, 14.
- NVIDIA, *NVIDIA Tesla V100 GPU Architecture*, whitepaper WP-08608-001_v1.1, 2017 (independent thread scheduling). https://images.nvidia.com/content/volta-architecture/pdf/volta-architecture-whitepaper.pdf (fetched). Chapter 14.
- Khronos Group, *The OpenCL API Specification* v3.0 (sub-group independent forward progress) and OpenCL 3.0 reference pages `memory_order`, `memory_scope`. https://registry.khronos.org/OpenCL/specs/3.0-unified/html/OpenCL_API.html, https://registry.khronos.org/OpenCL/sdk/3.0/docs/man/html/memory_order.html (verified). Chapters 13, 14.
- LLVM Project, *AMDGPU Execution Synchronization*. https://llvm.org/docs/AMDGPUExecutionSynchronization.html (verified). Chapter 12.
- ISO/IEC 14882 working draft, [atomics.order] ("reasonable amount of time"). https://eel.is/c++draft/atomics.order (fetched 2026-12-28; phrase checked). Chapter 13.
- HSA Foundation, *HSA Platform System Architecture Specification*, version 1.2, 2 May 2018, chapter 3 (memory model: §3.3.7 scope instances, §3.13.1.5 synchronization through scope inclusion, the wavefront scope). http://hsafoundation.com/wp-content/uploads/2021/02/HSA-SysArch-1.2.pdf (fetched 2026-12-28). Chapter 13.
- The Rust `libm` crate (a port of musl's libm), used by simpipe for `sin`, `cos`, `exp2`, `log2`. https://crates.io/crates/libm (fetched 2026-12-28: "libm in pure Rust"; README: "A port of MUSL's libm to Rust"; repository https://github.com/rust-lang/compiler-builtins). Chapter 5, informative note.

- G. Diamos, B. Ashbaugh, S. Maiyuran, A. Kerr, H. Wu, S. Yalamanchili, "SIMD Re-Convergence At Thread Frontiers", MICRO 2011. https://casl.gatech.edu/publications/simd-re-convergence-at-thread-frontiers (fetched 2026-12-30, with the paper). Chapter 10.
- S. K. Kim, A. J. Venet, A. V. Thakur, "Memory-Efficient Fixpoint Computation", arXiv:2009.05865, 2020 (fetched 2026-12-30). Definition 2 restates Bourdoncle's weak topological order; Bourdoncle's own paper was not read. Chapter 10.
