# M0 generated tables

All times are medians. *Wall* is hyperfine end-to-end elapsed time (includes `dsymutil` for `-debug`). Phase columns come from Odin's `-export-timings` (elapsed stage time on the main thread; parallel stages are wall time, not summed CPU). *CPU* is user+sys process time. Warm file cache throughout.

## Clean builds: wall time, CPU, memory

| Workload | Config | Wall ms | CV % | Drift % | First-runs wall ms | CPU ms | CPU/wall | Peak RSS MB | Binary KB | Lines (Odin count) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| W1_runtime_hello | C1_none_debug | 126.1 | 2.7 | -3.2 | 210 | 234 | 1.87 | 164 | 103 | 11,096 |
| W1_runtime_hello | C2_none | 89.8 | 2.8 | -1.5 | 80 | 188 | 2.07 | 159 | 90 | 11,096 |
| W1_runtime_hello | C3_minimal | 90.1 | 3.3 | 7.6 | 80 | 187 | 2.08 | 161 | 74 | 11,096 |
| W1_runtime_hello | C4_speed | 168.4 | 4.0 | -7.9 | 170 | 216 | 1.27 | 142 | 51 | 11,096 |
| W1_runtime_hello | C5_check | 19.9 | 3.2 | 1.6 | 20 | 40 | 2.00 | 54 | – | 11,096 |
| W2_fmt_hello | C1_none_debug | 273.7 | 2.7 | -2.0 | 270 | 949 | 3.45 | 319 | 523 | 98,756 |
| W2_fmt_hello | C2_none | 216.0 | 1.8 | 2.1 | 260 | 801 | 3.70 | 308 | 474 | 98,756 |
| W2_fmt_hello | C3_minimal | 192.4 | 3.7 | 1.8 | 180 | 739 | 3.81 | 306 | 409 | 98,756 |
| W2_fmt_hello | C4_speed | 1,542.4 | 1.3 | -0.6 | 1,590 | 1,745 | 1.13 | 283 | 260 | 98,756 |
| W2_fmt_hello | C5_check | 48.3 | 3.2 | -2.5 | 40 | 225 | 4.60 | 142 | – | 98,756 |
| W3_demo | C1_none_debug | 386.5 | 1.9 | 2.4 | 380 | 1,666 | 4.32 | 375 | 1,029 | 115,110 |
| W3_demo | C2_none | 309.0 | 0.9 | -0.1 | 310 | 1,424 | 4.61 | 360 | 946 | 115,110 |
| W3_demo | C3_minimal | 279.3 | 1.4 | -1.4 | 280 | 1,324 | 4.73 | 359 | 801 | 115,110 |
| W3_demo | C4_speed | 3,471.2 | 1.4 | -2.0 | 3,490 | 3,738 | 1.07 | 362 | 479 | 115,110 |
| W3_demo | C5_check | 52.7 | 1.9 | -3.3 | 50 | 255 | 4.83 | 159 | – | 115,110 |
| W4_core_all | C5_check | 387.7 | 0.6 | -0.3 | 380 | 1,974 | 5.09 | 988 | – | 460,576 |
| W5_tests_core | C1_none_debug | 7,327.6 | 1.4 | 2.5 | 7,030 | 47,504 | 6.46 | 2,257 | 43,224 | 368,470 |
| W5_tests_core | C2_none | 8,515.7 | 3.9 | 9.7 | 5,740 | 59,793 | 7.10 | 2,344 | 41,230 | 368,470 |
| W5_tests_core | C3_minimal | 9,068.5 | 1.7 | 1.9 | 8,400 | 58,733 | 6.45 | 2,352 | 36,307 | 368,470 |
| W5_tests_core | C4_speed | 169,263.7 | 0.1 | -0.0 | 169,480 | 171,289 | 1.01 | 2,969 | 24,099 | 368,470 |
| W6a_ols | C1_none_debug | 1,032.2 | 1.0 | 0.5 | 1,060 | 6,312 | 6.11 | 748 | 4,651 | 189,641 |
| W6a_ols | C2_none | 801.9 | 0.6 | 1.2 | 800 | 5,407 | 6.75 | 697 | 4,291 | 189,641 |
| W6a_ols | C3_minimal | 781.7 | 0.8 | 0.6 | 780 | 5,169 | 6.60 | 725 | 3,789 | 189,641 |
| W6a_ols | C4_speed | 17,504.1 | 0.1 | 0.0 | 17,460 | 18,026 | 1.03 | 955 | 2,246 | 189,641 |
| W6a_ols | C5_check | 99.1 | 2.8 | 5.0 | 90 | 557 | 5.56 | 324 | – | 189,641 |
| W6b_karl2d_snake | C1_none_debug | 829.8 | 1.6 | -2.7 | 820 | 4,602 | 5.53 | 890 | 3,014 | 304,801 |
| W6b_karl2d_snake | C2_none | 664.8 | 0.7 | 0.9 | 670 | 3,965 | 5.96 | 852 | 2,712 | 304,801 |
| W6b_karl2d_snake | C3_minimal | 665.3 | 2.2 | 0.9 | 660 | 3,880 | 5.80 | 871 | 2,501 | 304,801 |
| W6b_karl2d_snake | C4_speed | 10,705.6 | 0.1 | -0.2 | 10,690 | 11,665 | 1.09 | 944 | 1,452 | 304,801 |
| W6b_karl2d_snake | C5_check | 165.9 | 1.7 | -2.5 | 160 | 994 | 5.99 | 548 | – | 304,801 |
| W6c_http_complete | C1_none_debug | 350.3 | 0.7 | -1.1 | 350 | 1,690 | 4.82 | 418 | 1,138 | 130,138 |
| W6c_http_complete | C2_none | 273.0 | 2.4 | -0.5 | 260 | 1,439 | 5.25 | 400 | 1,033 | 130,138 |
| W6c_http_complete | C3_minimal | 255.2 | 1.1 | 1.0 | 250 | 1,328 | 5.20 | 399 | 871 | 130,138 |
| W6c_http_complete | C4_speed | 3,103.7 | 0.7 | -0.2 | 3,100 | 3,415 | 1.10 | 389 | 572 | 130,138 |
| W6c_http_complete | C5_check | 60.9 | 1.4 | -2.3 | 60 | 314 | 5.14 | 187 | – | 130,138 |
| W7a_syn10k | C1_none_debug | 335.1 | 1.4 | 1.5 | 330 | 1,658 | 4.93 | 376 | 987 | 107,838 |
| W7a_syn10k | C2_none | 262.2 | 1.0 | 0.9 | 260 | 1,421 | 5.41 | 360 | 893 | 107,838 |
| W7a_syn10k | C3_minimal | 245.5 | 0.4 | -0.7 | 240 | 1,298 | 5.29 | 362 | 764 | 107,838 |
| W7a_syn10k | C4_speed | 5,727.4 | 0.2 | 0.2 | 5,720 | 5,966 | 1.04 | 408 | 493 | 107,838 |
| W7a_syn10k | C5_check | 53.5 | 1.8 | -1.4 | 50 | 261 | 4.88 | 162 | – | 107,838 |
| W7b_syn100k | C1_none_debug | 1,268.7 | 1.4 | 1.4 | 1,250 | 8,068 | 6.36 | 829 | 5,221 | 193,332 |
| W7b_syn100k | C2_none | 1,013.8 | 0.9 | 1.6 | 980 | 7,011 | 6.91 | 774 | 4,721 | 193,332 |
| W7b_syn100k | C3_minimal | 949.8 | 1.0 | 0.8 | 920 | 6,457 | 6.79 | 811 | 4,042 | 193,332 |
| W7b_syn100k | C4_speed | 28,279.5 | 0.1 | 0.1 | 28,250 | 28,867 | 1.02 | 1,208 | 2,774 | 193,332 |
| W7b_syn100k | C5_check | 109.1 | 1.7 | 2.8 | 100 | 640 | 5.85 | 351 | – | 193,332 |
| W7c_syn1m | C5_check | 1,103.9 | 0.9 | 0.2 | 1,100 | 4,400 | 3.98 | 2,226 | – | 1,035,806 |

## Phase breakdown (median ms over instrumented runs; share of Odin total)

| Workload | Config | n | Total | parse | check | LLVM setup | LLVM IR gen | LLVM opt | LLVM codegen (obj) | link | other | LLVM share | Frontend share |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| W1_runtime_hello | C1_none_debug | 3 | 190.3 | 2.7 | 5.4 | 9.8 | 3.6 | 1.5 | 28.3 | 114.1 | 0.0 | 22.7% | 5.5% |
| W1_runtime_hello | C2_none | 3 | 72.5 | 1.9 | 3.8 | 6.6 | 1.4 | 1.1 | 10.8 | 45.8 | 0.0 | 27.3% | 10.1% |
| W1_runtime_hello | C3_minimal | 3 | 71.4 | 2.2 | 3.8 | 6.6 | 1.3 | 4.6 | 5.7 | 46.1 | 0.0 | 25.4% | 10.6% |
| W1_runtime_hello | C4_speed | 3 | 157.6 | 1.8 | 3.3 | 0.3 | 2.4 | 57.5 | 41.8 | 50.3 | 0.0 | 64.7% | 4.4% |
| W1_runtime_hello | C5_check | 3 | 6.7 | 2.0 | 3.2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 101.0% |
| W2_fmt_hello | C1_none_debug | 5 | 255.3 | 10.1 | 22.6 | 12.9 | 10.5 | 4.5 | 103.1 | 86.6 | 0.0 | 51.4% | 13.5% |
| W2_fmt_hello | C2_none | 3 | 221.0 | 11.2 | 25.5 | 12.8 | 7.7 | 4.6 | 87.7 | 51.2 | 0.0 | 51.0% | 17.3% |
| W2_fmt_hello | C3_minimal | 5 | 168.6 | 10.5 | 22.0 | 11.8 | 6.5 | 25.5 | 41.4 | 49.7 | 0.0 | 50.5% | 20.2% |
| W2_fmt_hello | C4_speed | 3 | 1,572.5 | 10.4 | 22.0 | 0.3 | 18.7 | 917.4 | 547.0 | 55.6 | 0.0 | 94.3% | 2.2% |
| W2_fmt_hello | C5_check | 3 | 32.9 | 10.3 | 21.4 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 100.6% |
| W3_demo | C1_none_debug | 5 | 361.6 | 11.2 | 26.3 | 14.0 | 18.3 | 8.4 | 189.9 | 95.5 | 0.0 | 63.8% | 10.8% |
| W3_demo | C2_none | 3 | 288.7 | 11.4 | 26.2 | 13.6 | 12.7 | 9.6 | 163.2 | 50.0 | 0.0 | 68.9% | 13.5% |
| W3_demo | C3_minimal | 5 | 266.6 | 11.4 | 26.6 | 13.0 | 12.7 | 50.2 | 99.3 | 54.9 | 0.0 | 65.7% | 14.8% |
| W3_demo | C4_speed | 3 | 3,479.7 | 14.6 | 28.1 | 0.9 | 36.8 | 2,101.6 | 1,247.0 | 46.3 | 0.0 | 97.3% | 1.3% |
| W3_demo | C5_check | 3 | 37.9 | 11.6 | 24.9 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 100.0% |
| W4_core_all | C5_check | 3 | 360.9 | 73.3 | 286.1 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 100.0% |
| W5_tests_core | C1_none_debug | 5 | 6,883.1 | 69.6 | 346.1 | 46.1 | 563.8 | 389.7 | 4,587.9 | 747.1 | 0.0 | 81.2% | 6.1% |
| W5_tests_core | C2_none | 3 | 5,649.0 | 72.8 | 347.4 | 45.4 | 406.8 | 418.2 | 4,270.5 | 198.1 | 0.0 | 91.0% | 7.5% |
| W5_tests_core | C3_minimal | 5 | 8,251.6 | 89.0 | 429.4 | 65.2 | 502.5 | 2,335.2 | 4,445.8 | 281.3 | 0.0 | 89.1% | 6.3% |
| W5_tests_core | C4_speed | 3 | 169,375.2 | 83.2 | 324.1 | 1.5 | 1,262.3 | 93,905.0 | 73,678.2 | 141.2 | 0.0 | 99.7% | 0.2% |
| W6a_ols | C1_none_debug | 5 | 1,035.6 | 20.8 | 67.4 | 20.4 | 75.5 | 36.5 | 652.3 | 161.4 | 0.0 | 75.8% | 8.7% |
| W6a_ols | C2_none | 3 | 782.8 | 21.1 | 64.6 | 19.2 | 50.7 | 41.2 | 527.8 | 56.2 | 0.0 | 81.6% | 11.2% |
| W6a_ols | C3_minimal | 5 | 757.8 | 19.5 | 64.5 | 19.0 | 49.4 | 192.0 | 355.2 | 55.2 | 0.0 | 81.2% | 11.3% |
| W6a_ols | C4_speed | 3 | 17,436.1 | 23.1 | 62.7 | 1.0 | 167.3 | 10,395.3 | 6,726.5 | 58.1 | 0.0 | 99.2% | 0.5% |
| W6a_ols | C5_check | 3 | 82.7 | 19.6 | 61.5 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 99.9% |
| W6b_karl2d_snake | C1_none_debug | 5 | 799.7 | 36.8 | 113.2 | 23.1 | 45.3 | 18.5 | 366.9 | 192.2 | 0.0 | 56.7% | 18.9% |
| W6b_karl2d_snake | C2_none | 3 | 644.3 | 37.4 | 115.1 | 22.2 | 29.3 | 21.0 | 304.5 | 109.9 | 0.0 | 58.5% | 23.9% |
| W6b_karl2d_snake | C3_minimal | 5 | 640.0 | 36.9 | 113.0 | 21.5 | 28.8 | 109.1 | 213.1 | 113.1 | 0.0 | 58.2% | 23.6% |
| W6b_karl2d_snake | C4_speed | 3 | 10,668.4 | 37.1 | 111.1 | 0.3 | 98.1 | 6,046.8 | 4,265.8 | 105.8 | 0.0 | 97.6% | 1.4% |
| W6b_karl2d_snake | C5_check | 3 | 146.6 | 37.1 | 106.5 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 98.9% |
| W6c_http_complete | C1_none_debug | 5 | 334.8 | 14.9 | 32.2 | 16.6 | 19.3 | 7.9 | 140.8 | 98.3 | 0.0 | 55.2% | 14.5% |
| W6c_http_complete | C2_none | 3 | 249.6 | 13.8 | 32.2 | 15.6 | 12.5 | 7.8 | 115.6 | 50.5 | 0.0 | 60.7% | 19.0% |
| W6c_http_complete | C3_minimal | 5 | 235.5 | 13.8 | 32.2 | 16.2 | 12.5 | 39.6 | 67.9 | 50.3 | 0.0 | 57.8% | 20.1% |
| W6c_http_complete | C4_speed | 3 | 3,085.7 | 15.1 | 32.0 | 0.3 | 39.3 | 1,819.4 | 1,132.1 | 46.0 | 0.0 | 96.9% | 1.6% |
| W6c_http_complete | C5_check | 3 | 46.0 | 14.2 | 31.2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 101.7% |
| W7a_syn10k | C1_none_debug | 3 | 313.8 | 11.4 | 26.7 | 15.9 | 17.0 | 6.9 | 143.2 | 90.5 | 0.0 | 58.3% | 12.6% |
| W7a_syn10k | C2_none | 3 | 242.8 | 12.5 | 25.5 | 14.3 | 11.3 | 7.5 | 122.0 | 47.9 | 0.0 | 63.9% | 16.3% |
| W7a_syn10k | C3_minimal | 3 | 227.3 | 11.9 | 26.2 | 14.5 | 11.0 | 37.0 | 75.9 | 48.2 | 0.0 | 60.9% | 17.3% |
| W7a_syn10k | C4_speed | 3 | 5,702.8 | 13.3 | 26.2 | 0.3 | 35.5 | 4,203.6 | 1,378.7 | 44.1 | 0.0 | 98.5% | 0.7% |
| W7a_syn10k | C5_check | 3 | 38.7 | 12.9 | 25.4 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 102.7% |
| W7b_syn100k | C1_none_debug | 5 | 1,226.4 | 24.8 | 70.3 | 25.1 | 74.9 | 37.0 | 812.0 | 181.8 | 0.0 | 77.4% | 7.9% |
| W7b_syn100k | C2_none | 3 | 959.7 | 23.8 | 69.6 | 24.7 | 53.0 | 40.8 | 688.5 | 57.7 | 0.0 | 84.1% | 9.9% |
| W7b_syn100k | C3_minimal | 5 | 894.5 | 23.7 | 69.9 | 24.5 | 53.5 | 180.8 | 481.3 | 57.8 | 0.0 | 82.7% | 10.6% |
| W7b_syn100k | C4_speed | 3 | 28,232.0 | 27.8 | 68.2 | 0.3 | 179.3 | 19,564.6 | 8,345.3 | 46.0 | 0.0 | 99.5% | 0.3% |
| W7b_syn100k | C5_check | 3 | 91.7 | 23.6 | 66.3 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 99.5% |
| W7c_syn1m | C5_check | 3 | 1,070.9 | 136.2 | 936.2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0% | 100.3% |

## Gate A: upper bounds on end-to-end speedup from replacing the LLVM stages (Amdahl)

Computed from the phase medians above (Odin total). *Rest* = everything that is not an LLVM stage (init, parse, check, link incl. dsymutil). *Max* assumes a zero-cost backend; *10x* and *5x* assume a backend 10x or 5x faster than all LLVM stages combined; *no dSYM* additionally removes the measured stand-alone dsymutil time (only where measured). These are bounds, not predictions.

| Workload | Config | Total ms | LLVM ms | Rest ms | Max | 10x | 5x | 10x, no dSYM |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| W1_runtime_hello | C1_none_debug | 190.3 | 43.2 | 147.1 | 1.29x | 1.26x | 1.22x | – |
| W1_runtime_hello | C3_minimal | 71.4 | 18.1 | 53.2 | 1.34x | 1.30x | 1.26x | – |
| W2_fmt_hello | C1_none_debug | 255.3 | 131.1 | 124.2 | 2.06x | 1.86x | 1.70x | 2.40x |
| W2_fmt_hello | C3_minimal | 168.6 | 85.2 | 83.4 | 2.02x | 1.83x | 1.68x | – |
| W3_demo | C1_none_debug | 361.6 | 230.7 | 130.9 | 2.76x | 2.35x | 2.04x | 3.13x |
| W3_demo | C3_minimal | 266.6 | 175.1 | 91.4 | 2.92x | 2.45x | 2.11x | – |
| W5_tests_core | C1_none_debug | 6,883.1 | 5,587.5 | 1,295.6 | 5.31x | 3.71x | 2.85x | 5.19x |
| W5_tests_core | C3_minimal | 8,251.6 | 7,348.6 | 902.9 | 9.14x | 5.04x | 3.48x | – |
| W6a_ols | C1_none_debug | 1,035.6 | 784.7 | 250.8 | 4.13x | 3.14x | 2.54x | 4.52x |
| W6a_ols | C3_minimal | 757.8 | 615.4 | 142.4 | 5.32x | 3.72x | 2.85x | – |
| W6b_karl2d_snake | C1_none_debug | 799.7 | 453.8 | 345.9 | 2.31x | 2.04x | 1.83x | – |
| W6b_karl2d_snake | C3_minimal | 640.0 | 372.5 | 267.5 | 2.39x | 2.10x | 1.87x | – |
| W6c_http_complete | C1_none_debug | 334.8 | 184.7 | 150.2 | 2.23x | 1.99x | 1.79x | – |
| W6c_http_complete | C3_minimal | 235.5 | 136.1 | 99.3 | 2.37x | 2.08x | 1.86x | – |
| W7a_syn10k | C1_none_debug | 313.8 | 183.0 | 130.8 | 2.40x | 2.10x | 1.87x | – |
| W7a_syn10k | C3_minimal | 227.3 | 138.4 | 88.9 | 2.56x | 2.21x | 1.95x | – |
| W7b_syn100k | C1_none_debug | 1,226.4 | 949.0 | 277.5 | 4.42x | 3.29x | 2.62x | – |
| W7b_syn100k | C3_minimal | 894.5 | 740.1 | 154.4 | 5.79x | 3.92x | 2.96x | – |

## Link-only and dsymutil-only (hyperfine, captured commands)

| Cell | .o files | ld-link ms | CV % | dsymutil ms | CV % |
|---|---:|---:|---:|---:|---:|
| W2_fmt_hello__C1_none_debug | 63 | 36.4 | 1.0 | 31.0 | 1.7 |
| W2_fmt_hello__C3_minimal | 55 | 35.9 | 1.2 | – | – |
| W3_demo__C1_none_debug | 76 | 38.9 | 1.2 | 38.6 | 0.6 |
| W3_demo__C3_minimal | 68 | 38.6 | 1.1 | – | – |
| W5_tests_core__C1_none_debug | 290 | 129.6 | 1.1 | 526.9 | 0.6 |
| W5_tests_core__C3_minimal | 282 | 125.4 | 1.1 | – | – |
| W6a_ols__C1_none_debug | 109 | 44.2 | 1.3 | 100.0 | 0.6 |
| W6a_ols__C3_minimal | 101 | 45.0 | 1.3 | – | – |

## Rebuild scenarios (`-o:none -debug` unless marked nodebug)

| Workload | Scenario | Wall ms | CV % | Min ms | Drift % |
|---|---|---:|---:|---:|---:|
| W3_demo | e1_noop | 379.7 | 1.5 | 368.8 | -1.7 |
| W3_demo | e2_noop_cached | 431.1 | 1.3 | 422.6 | 0.8 |
| W3_demo | e2b_noop_cached_nodebug | 43.6 | 0.9 | 43.3 | 0.0 |
| W3_demo | e3_leaf_body | 375.2 | 1.1 | 367.5 | -1.1 |
| W6a_ols | e1_noop | 1,009.6 | 2.4 | 1,002.0 | -0.0 |
| W6a_ols | e2_noop_cached | 1,100.7 | 0.7 | 1,088.5 | 1.5 |
| W6a_ols | e2b_noop_cached_nodebug | 64.1 | 1.1 | 62.7 | -0.0 |
| W6a_ols | e3_leaf_body | 1,019.6 | 1.1 | 1,000.5 | 2.9 |
| W7b_syn100k | e1_noop | 1,364.3 | 3.8 | 1,289.7 | 9.8 |
| W7b_syn100k | e2_noop_cached | 1,648.8 | 6.5 | 1,430.6 | 13.2 |
| W7b_syn100k | e2b_noop_cached_nodebug | 68.1 | 1.8 | 67.2 | -1.5 |
| W7b_syn100k | e3_leaf_body | 1,700.7 | 8.7 | 1,431.4 | 22.7 |
| W7b_syn100k | e3_leaf_body_cached_nodebug | 1,510.2 | 4.1 | 1,352.7 | 8.2 |
| W7b_syn100k | e4_signature | 1,944.3 | 5.0 | 1,708.6 | 10.4 |
| W7b_syn100k | e5_common_const | 1,910.9 | 2.5 | 1,794.2 | 5.3 |

## Thread scaling

| Workload | Config | Threads | Wall ms | CV % | Drift % | CPU ms | CPU/wall | Peak RSS MB | check ms | LLVM codegen ms | Instructions (G) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| W3_demo | C1_none_debug | 1 | 991.7 | 0.3 | 0.5 | 1,079 | 1.09 | 356 | 50.7 | 719.6 | 11.1 |
| W3_demo | C1_none_debug | 2 | 481.2 | 0.1 | 0.2 | 1,182 | 2.46 | 361 | 30.5 | 274.5 | 11.2 |
| W3_demo | C1_none_debug | 4 | 378.2 | 0.7 | -0.0 | 1,365 | 3.61 | 367 | 25.3 | 186.7 | 11.2 |
| W3_demo | C1_none_debug | 8 | 376.5 | 1.1 | 0.7 | 1,643 | 4.38 | 376 | 25.6 | 177.3 | 11.3 |
| W3_demo | C5_check | 1 | 89.2 | 0.3 | -0.4 | 131 | 1.46 | 152 | 49.2 | 0.0 | 1.4 |
| W3_demo | C5_check | 2 | 62.3 | 0.2 | 0.3 | 146 | 2.34 | 154 | 29.0 | 0.0 | 1.4 |
| W3_demo | C5_check | 4 | 53.0 | 1.3 | -0.1 | 179 | 3.36 | 156 | 24.1 | 0.0 | 1.4 |
| W3_demo | C5_check | 8 | 52.2 | 0.6 | 0.1 | 257 | 4.93 | 159 | 25.1 | 0.0 | 1.4 |
| W5_tests_core | C1_none_debug | 1 | 27,162.5 | 3.8 | 0.0 | 27,942 | 1.01 | 2,854 | 727.1 | 22,438.1 | 322.1 |
| W5_tests_core | C1_none_debug | 2 | 11,411.1 | 3.4 | 5.7 | 32,271 | 2.78 | 2,287 | 474.0 | 8,358.3 | 323.5 |
| W5_tests_core | C1_none_debug | 4 | 11,101.9 | 0.9 | 0.3 | 49,885 | 4.50 | 2,618 | 375.4 | 6,489.2 | 322.9 |
| W5_tests_core | C1_none_debug | 8 | 9,121.8 | 2.0 | -0.0 | 61,685 | 6.70 | 2,672 | 362.0 | 6,323.2 | 323.0 |
| W6a_ols | C1_none_debug | 1 | 3,799.4 | 0.1 | -0.2 | 3,966 | 1.04 | 690 | 149.0 | 3,017.2 | 44.0 |
| W6a_ols | C1_none_debug | 2 | 1,609.0 | 0.1 | 0.0 | 4,348 | 2.70 | 710 | 85.0 | 1,124.9 | 44.1 |
| W6a_ols | C1_none_debug | 4 | 1,215.2 | 3.4 | 5.6 | 5,160 | 4.21 | 721 | 66.7 | 764.1 | 44.2 |
| W6a_ols | C1_none_debug | 8 | 1,025.6 | 0.3 | 0.0 | 6,303 | 6.14 | 750 | 65.4 | 623.7 | 44.4 |
| W6a_ols | C5_check | 1 | 206.7 | 0.4 | -0.2 | 303 | 1.47 | 309 | 145.4 | 0.0 | 3.2 |
| W6a_ols | C5_check | 2 | 131.5 | 0.6 | 0.1 | 336 | 2.56 | 312 | 81.8 | 0.0 | 3.2 |
| W6a_ols | C5_check | 4 | 106.4 | 1.1 | 0.9 | 411 | 3.86 | 317 | 64.3 | 0.0 | 3.2 |
| W6a_ols | C5_check | 8 | 97.7 | 0.8 | -1.1 | 570 | 5.81 | 329 | 60.5 | 0.0 | 3.3 |
| W7b_syn100k | C1_none_debug | 1 | 4,778.0 | 0.1 | 0.1 | 4,961 | 1.04 | 812 | 128.7 | 3,968.7 | 57.5 |
| W7b_syn100k | C1_none_debug | 2 | 1,990.3 | 0.1 | 0.0 | 5,460 | 2.74 | 817 | 84.1 | 1,459.8 | 57.7 |
| W7b_syn100k | C1_none_debug | 4 | 1,481.5 | 0.5 | 0.7 | 6,371 | 4.29 | 821 | 68.5 | 1,010.9 | 57.8 |
| W7b_syn100k | C1_none_debug | 8 | 1,267.9 | 0.6 | 0.8 | 8,083 | 6.39 | 829 | 69.2 | 813.9 | 57.9 |
| W7b_syn100k | C5_check | 1 | 196.6 | 0.5 | 0.9 | 312 | 1.59 | 345 | 126.9 | 0.0 | 3.6 |
| W7b_syn100k | C5_check | 2 | 136.2 | 0.9 | -1.5 | 352 | 2.58 | 346 | 81.1 | 0.0 | 3.6 |
| W7b_syn100k | C5_check | 4 | 111.9 | 0.8 | 1.0 | 446 | 3.98 | 348 | 65.7 | 0.0 | 3.6 |
| W7b_syn100k | C5_check | 8 | 108.5 | 0.6 | 0.0 | 654 | 6.05 | 351 | 66.7 | 0.0 | 3.7 |

## Generated-code runtime baseline

| Item | Median s | CV % |
|---|---:|---:|
| tests_benchmark_bytes__C2_none | 3.611 | 0.1 |
| tests_benchmark_bytes__C4_speed | 0.835 | 0.2 |
| tests_benchmark_hash__C2_none | 5.495 | 0.1 |
| tests_benchmark_hash__C4_speed | 0.450 | 0.1 |
| tests_benchmark_strings__C2_none | 0.341 | 0.0 |
| tests_benchmark_strings__C4_speed | 0.042 | 0.1 |
| tests_benchmark_runtime__C2_none | 2.584 | 0.3 |
| tests_benchmark_runtime__C4_speed | 0.686 | 0.7 |

Synthetic workload validation:

- W7a_syn10k: checksums agree across C1–C4: **True**; checksum depends on runtime input: **True**; all 620 generated procedures present at -o:none: **True** (-o:speed keeps 221 as symbols after inlining).
- W7b_syn100k: checksums agree across C1–C4: **True**; checksum depends on runtime input: **True**; all 6500 generated procedures present at -o:none: **True** (-o:speed keeps 2393 as symbols after inlining).
