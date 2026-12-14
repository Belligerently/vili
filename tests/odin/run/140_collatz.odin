// Tests collatz sequence lengths: longest chain under a bound, using u64 arithmetic and nested loops.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

collatz_len :: proc(start: u64) -> u32 {
	n := start
	steps: u32 = 1
	for n != 1 {
		n = n / 2 if n % 2 == 0 else 3 * n + 1
		steps += 1
	}
	return steps
}

peak :: proc(start: u64) -> u64 {
	n := start
	hi := n
	for n != 1 {
		if n & 1 == 0 { n >>= 1 } else { n = n * 3 + 1 }
		if n > hi { hi = n }
	}
	return hi
}

main :: proc() {
	for s: u64 = 1; s <= 10; s += 1 {
		printf("%u ", collatz_len(s))
	}
	printf("\n")
	best: u64 = 0
	best_len: u32 = 0
	for s: u64 = 1; s < 100000; s += 1 {
		l := collatz_len(s)
		if l > best_len {
			best_len = l
			best = s
		}
	}
	printf("longest under 100000: start=%llu len=%u peak=%llu\n", best, best_len, peak(best))
	printf("len(27)=%u peak(27)=%llu len(837799)=%u\n", collatz_len(27), peak(27), collatz_len(837799))
	total: u64 = 0
	for s: u64 = 1; s <= 1000; s += 1 {
		total += u64(collatz_len(s))
	}
	printf("sum of lengths 1..1000=%llu\n", total)
}
