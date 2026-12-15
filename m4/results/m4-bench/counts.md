**Equal work: both compilers compile and link the program with the same `base:runtime`.** Instructions retired and peak RSS of the compiler process (median of 5, `/usr/bin/time -l`). Both compilers link by running `clang`/`ld` as child processes, which these figures do not include (Vili's R0 phases add up to its whole-process count).

| Workload | lines | official `-o:none` instr (M) | Vili native instr (M) | ratio | official RSS (MiB) | Vili RSS (MiB) | ratio |
|---|---:|---:|---:|---:|---:|---:|---:|
| R0 | 3 | 898 | 101 | 8.9× | 152 | 38 | 4.0× |
| R1 | 7 | 889 | 101 | 8.8× | 152 | 38 | 4.0× |
| S3 | 1,197 | 1,029 | 114 | 9.0× | 154 | 39 | 4.0× |
| S4 | 11,840 | 2,358 | 229 | 10.3× | 174 | 39 | 4.5× |
| S5 | 118,265 | 15,667 | 1,416 | 11.1× | 396 | 83 | 4.8× |
| A1 | 899 | 1,179 | 130 | 9.1× | 157 | 39 | 4.0× |
| A2 | 9,406 | 3,474 | 386 | 9.0× | 190 | 40 | 4.8× |
| A3 | 91,184 | 26,695 | 3,158 | 8.5× | 541 | 146 | 3.7× |

**Other configurations** (instructions in millions; same programs, same runtime unless marked):

| Workload | official `-o:minimal` | Vili native-baseline | Vili Cranelift | Vili native, subset mode (**not equal work**) |
|---|---:|---:|---:|---:|
| R0 | 863 | 103 | 174 | 22 |
| R1 | 851 | 102 | 173 | — |
| S3 | 975 | 117 | 222 | 36 |
| S4 | 2,110 | 246 | 644 | 153 |
| S5 | 13,716 | 1,566 | 4,882 | 1,337 |
| A1 | 1,113 | 134 | 306 | 48 |
| A2 | 3,101 | 412 | 1,480 | 269 |
| A3 | 22,765 | 3,404 | 13,302 | 2,646 |

**Where Vili's instructions go** (native backend, with the runtime; `--timings`, millions):

| Workload | startup | parse | check | lower | verify | codegen | write_object | link |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| R0 | 19 | 50 | 12 | 6 | 1 | 8 | 1 | 1 |
| R1 | 19 | 50 | 13 | 6 | 1 | 8 | 1 | 1 |
| S3 | 19 | 54 | 16 | 10 | 1 | 11 | 1 | 1 |
| S4 | 19 | 81 | 45 | 41 | 5 | 37 | 1 | 1 |
| S5 | 19 | 351 | 333 | 353 | 39 | 294 | 2 | 1 |
| A1 | 19 | 56 | 21 | 14 | 2 | 16 | 1 | 1 |
| A2 | 19 | 99 | 90 | 84 | 8 | 81 | 1 | 1 |
| A3 | 19 | 520 | 977 | 783 | 81 | 736 | 4 | 1 |

The `link` phase counts only Vili's own instructions; `clang` and `ld` run as child processes and are not counted for either compiler.

**Machine-code size: the `__text` section** (bytes, `size -m`):

| Workload | official -o:none | official -o:minimal | Vili native | Vili native-baseline | Vili cranelift | Vili native (subset) |
|---|---:|---:|---:|---:|---:|---:|
| R0 | 30,916 | 21,648 | 38,832 | 99,076 | 33,956 | 52 |
| R1 | 30,964 | 21,676 | 38,872 | 99,176 | 33,996 | — |
| S3 | 52,636 | 37,992 | 53,368 | 147,360 | 45,660 | 14,588 |
| S4 | 247,552 | 184,392 | 183,940 | 579,976 | 150,448 | 145,160 |
| S5 | 2,197,716 | 1,650,268 | 1,490,604 | 4,906,276 | 1,199,712 | 1,451,824 |
| A1 | 60,340 | 44,328 | 80,096 | 202,844 | 78,980 | 30,584 |
| A2 | 312,300 | 232,644 | 429,324 | 1,070,708 | 482,596 | 299,936 |
| A3 | 2,846,492 | 2,118,136 | 3,936,052 | 9,796,616 | 4,475,224 | 3,019,968 |
