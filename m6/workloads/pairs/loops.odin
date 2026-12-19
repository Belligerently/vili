// M6 paired kernel: nested loops and data-dependent branches (Collatz lengths).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

N :: 1_500_000

main :: proc() {
	best: u64 = 0
	total: u64 = 0
	for n in u64(1) ..< u64(N) {
		x := n + seed_v - 1
		steps: u64 = 0
		for x != 1 {
			if x & 1 == 0 {
				x >>= 1
			} else {
				x = 3 * x + 1
			}
			steps += 1
		}
		total += steps
		if steps > best { best = steps }
	}
	printf("%llu %llu\n", best, total)
}
