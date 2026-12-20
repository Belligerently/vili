| kernel | vili ms | odin_none ms | odin_speed ms | clang_O0 ms | clang_O2 ms | vili / odin_none |
|---|---|---|---|---|---|---|
| all | 376.1 | 480.4 | 65.6 | 281.1 | 69.4 | 0.78 |
| saxpy (f32x4 mul+add) | 43.3 | 147.2 | 14.1 | 37.4 | 10.8 | 0.29 |
| dot (f32x4, reduce_add_ordered) | 130.2 | 149.5 | 24.7 | 90.4 | 28.6 | 0.87 |
| clamp+select (i32x4 min/max/gt/select) | 42.3 | 67.4 | 10.9 | 55.6 | 12.7 | 0.63 |
| saturating_add (u16x8) | 14.2 | 17.2 | 6.3 | 14.7 | 6.1 | 0.82 |
| shr by vector + reduce_xor (i32x4) | 130.4 | 96.8 | 16.2 | 86.8 | 15.4 | 1.35 |
