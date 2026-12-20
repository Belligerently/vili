| kernel | vili ms | odin_none ms | odin_speed ms | clang_O0 ms | clang_O2 ms | vili / odin_none |
|---|---|---|---|---|---|---|
| all | 297.7 | 356.6 | 50.9 | 227.1 | 55.9 | 0.83 |
| saxpy (f32x4 mul+add) | 31.6 | 111.4 | 10.3 | 28.0 | 7.9 | 0.28 |
| dot (f32x4, reduce_add_ordered) | 112.5 | 114.8 | 19.2 | 75.6 | 24.8 | 0.98 |
| clamp+select (i32x4 min/max/gt/select) | 35.7 | 52.3 | 8.0 | 43.2 | 9.8 | 0.68 |
| saturating_add (u16x8) | 11.6 | 14.2 | 4.9 | 11.5 | 4.9 | 0.82 |
| shr by vector + reduce_xor (i32x4) | 113.0 | 76.4 | 13.4 | 75.3 | 13.3 | 1.48 |
