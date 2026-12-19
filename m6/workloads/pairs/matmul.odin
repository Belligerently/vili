// M6 paired kernel: naive f64 matrix multiplication (i-k-j order), 2-D fixed arrays.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

M :: 240

a, b, c: [M][M]f64

main :: proc() {
	s := f64(seed_v)
	for i in 0 ..< M {
		for j in 0 ..< M {
			a[i][j] = f64((i * 7 + j * 3) % 17) * 0.25 + s
			b[i][j] = f64((i * 5 + j * 11) % 13) * 0.5 - s
		}
	}
	for r in 0 ..< 3 {
		for i in 0 ..< M {
			for j in 0 ..< M { c[i][j] = 0 }
			for k in 0 ..< M {
				aik := a[i][k]
				for j in 0 ..< M {
					c[i][j] += aik * b[k][j]
				}
			}
		}
		a[r][r] += 1
	}
	t: f64 = 0
	for i in 0 ..< M {
		for j in 0 ..< M { t += c[i][j] * f64((i + j) % 3) }
	}
	printf("%.3f\n", t)
}
