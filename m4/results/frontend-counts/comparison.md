# Frontend counts: M3 build (29e5467) vs M4 build (final, work/m4-bin)

`difftest frontend` in-process (lex, parse, check, lower, verify, drop), median of 5 processes, measured
2026-12-15 on battery power: instruction and allocation counts are the comparison (power-independent);
times are informational only. Produced by `m3/bench/frontend.py` with `RESULTS_ROOT=m4/results/frontend-counts`.

| workload | phase | M3 instr (M) | M4 instr (M) | change | M3 alloc calls | M4 alloc calls |
|---|---|---:|---:|---:|---:|---:|
| hello | lex | 0.0 | 0.0 | +2.3% | 2 | 2 |
| hello | parse | 0.0 | 0.0 | +16.5% | 39 | 48 |
| hello | check | 0.1 | 0.2 | +214.4% | 55 | 260 |
| hello | lower | 0.0 | 0.0 | +11.2% | 42 | 45 |
| hello | verify | 0.0 | 0.0 | -1.9% | 6 | 6 |
| hello | drop | 0.0 | 0.1 | +134.4% | 0 | 0 |
| **hello** | **total** | **0.1** | **0.2** | **+95.7%** | **142** | **359** |
| S3 | lex | 0.9 | 1.0 | +4.0% | 2 | 2 |
| S3 | parse | 2.5 | 2.7 | +8.5% | 498 | 570 |
| S3 | check | 3.8 | 3.3 | -13.6% | 4508 | 2748 |
| S3 | lower | 3.5 | 3.4 | -1.7% | 4242 | 3555 |
| S3 | verify | 0.4 | 0.4 | -3.5% | 120 | 120 |
| S3 | drop | 0.2 | 0.3 | +30.9% | 0 | 0 |
| **S3** | **total** | **10.3** | **9.9** | **-3.6%** | **9368** | **6993** |
| S4 | lex | 9.3 | 9.7 | +4.2% | 2 | 2 |
| S4 | parse | 24.3 | 26.4 | +8.6% | 3990 | 4565 |
| S4 | check | 37.7 | 31.5 | -16.5% | 44192 | 24803 |
| S4 | lower | 34.5 | 33.9 | -1.7% | 41868 | 34991 |
| S4 | verify | 3.9 | 3.8 | -3.4% | 1113 | 1113 |
| S4 | drop | 1.9 | 2.2 | +19.8% | 0 | 0 |
| **S4** | **total** | **100.4** | **95.8** | **-4.7%** | **91163** | **65472** |
| S5 | lex | 96.6 | 100.3 | +3.8% | 2 | 2 |
| S5 | parse | 251.7 | 272.1 | +8.1% | 38666 | 44197 |
| S5 | check | 381.5 | 314.2 | -17.6% | 445342 | 245100 |
| S5 | lower | 344.9 | 339.7 | -1.5% | 418071 | 349319 |
| S5 | verify | 39.0 | 37.4 | -4.0% | 11016 | 11016 |
| S5 | drop | 18.5 | 21.9 | +18.0% | 0 | 0 |
| **S5** | **total** | **1017.3** | **964.0** | **-5.2%** | **913095** | **649632** |

OIR instruction counts are identical in both builds for every workload (S5: 451,027).
