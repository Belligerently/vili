// M6 paired kernel: f64 arithmetic (polynomial evaluation, division, Newton steps).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

N :: 8_000_000

main :: proc() {
	s := f64(seed_v)
	acc: f64 = 0
	for i in 0 ..< N {
		x := f64(i) * 1e-6 + s
		p := ((((0.5 * x - 1.25) * x + 2.0) * x - 0.75) * x + 3.0)
		// Two Newton steps towards sqrt(p).
		r := p * 0.5 + 0.5
		r = 0.5 * (r + p / r)
		r = 0.5 * (r + p / r)
		acc += r / (1.0 + x * x)
	}
	printf("%.6f\n", acc)
}
