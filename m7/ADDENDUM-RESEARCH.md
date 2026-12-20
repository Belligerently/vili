M7 Addendum — Public Research Documentation

Create a root-level "RESEARCH.md" document that provides a comprehensive, evidence-backed account of the engineering research behind Vili.

Its purpose is to allow experienced developers to understand why Vili was created, how its architecture was developed, what experiments informed its design, and how its correctness and performance claims can be independently evaluated.

Requirements

Review the actual repository history, milestone reports, benchmark data, source code, design documents, audit reports and regression tests from M0 through M7.

Construct the document from existing evidence rather than generating a retrospective narrative unsupported by the repository.

Include the following sections:

1. Research motivation: Explain the problems identified in the official Odin compiler and the original research questions.
2. Baseline investigation: Document M0's measurements of compilation phases, LLVM overhead, memory usage, linking and scaling.
3. Architecture: Explain the reasoning behind Rust, the original frontend, OIR, the independent ARM64 backend, and Cranelift's role as a development reference.
4. Research chronology: Summarize each milestone, its hypotheses, experiments, findings, limitations and resulting engineering decisions.
5. Experimental results: Include representative measurements and link directly to raw benchmark evidence.
6. Failed approaches: Document unsuccessful experiments, rejected optimizations and architectural trade-offs.
7. Correctness research: Explain differential testing, ABI verification, instruction encoding validation, fuzzing, regression testing and the defects discovered through audits.
8. Real-world compatibility: Document the progression from minimal programs to standard library support and existing Odin projects.
9. Research limitations: Explicitly acknowledge unequal compiler workloads, incomplete language support, hardware limitations and gaps in independent verification.
10. External references: Cite relevant upstream Odin sources, ARM64 documentation, Darwin ABI documentation, compiler literature and other resources actually consulted.
11. Reproducibility: Provide instructions allowing external developers to reproduce representative findings from a fresh clone.
12. AI-assisted development disclosure: Accurately describe AI involvement and distinguish automated verification from independent human review.

Evidence requirements

For significant technical claims, provide traceable links to:

- Milestone reports.
- Raw benchmark results.
- Experiment scripts.
- Relevant source files.
- Regression tests.
- Audit findings.
- Git commits and release tags where applicable.

Include a research evidence table with the following columns:

| Research question | Method | Finding | Supporting evidence | Limitations |

Preserve historical findings even when later milestones contradict or supersede them. Explain how the results evolved.

Do not fabricate research papers, references, experiments, human reviews or historical design decisions.

Do not imply that a passing test suite proves complete correctness.

If additional literature is consulted while preparing this document, clearly distinguish it from research originally conducted during earlier milestones.

Use a professional, factual engineering tone. Avoid defensive language, marketing exaggeration or arguments about whether AI-generated software is inherently good or bad.

Add a prominent link to "RESEARCH.md" in the repository README.

Keep detailed existing milestone reports and benchmark records intact. "RESEARCH.md" should function as the central research narrative and evidence index, not replace those records.

The final document should allow a technically skeptical reader to independently investigate and challenge Vili's engineering claims.
