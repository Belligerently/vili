// Tests for-in ranges a..<b and a..=b with constant and variable bounds, typed bounds, empty ranges, break/continue.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	for i in 0..<5 { printf("%lld ", i) }
	printf("\n")
	for i in 0..=5 { printf("%lld ", i) }
	printf("\n")
	for i in -3..=3 { printf("%lld ", i) }
	printf("\n")
	five := 5
	four := 4
	for i in five..<five { printf("never %lld", i) }
	for i in five..=four { printf("never %lld", i) }
	for i in 7..=7 { printf("single %lld\n", i) }
	// runtime bounds held in variables
	l: i32 = 2
	h: i32 = 6
	for i in l..<h { printf("%d ", i) }
	printf("\n")
	for i in l..=h { printf("%d ", i) }
	printf("\n")
	n := 4
	s := 0
	for i in 0..<n {
		for j in i..=n {
			s += i * j
		}
	}
	printf("s=%lld\n", s)
	// unsigned bounds reaching the type maximum
	c := 0
	for v in u8(250)..=255 {
		printf("%u ", v)
		c += 1
	}
	printf("count=%lld\n", c)
	for v in i8(-128)..<-124 { printf("%d ", v) }
	printf("\n")
	for v in i8(124)..=127 { printf("%d ", v) }
	printf("\n")
	// break and continue inside ranges
	for i in 0..<20 {
		if i % 4 == 1 { continue }
		if i > 12 { break }
		printf("%lld ", i)
	}
	printf("\n")
	// modifying a copy doesn't affect iteration
	total := 0
	for i in 1..=10 {
		k := i
		k *= 2
		total += k
	}
	printf("total=%lld\n", total)
	// rune range
	for r in 'a'..='e' { printf("%c", r) }
	printf("\n")
	// u64 range near the top
	for v in u64(0xFFFF_FFFF_FFFF_FFFD)..=0xFFFF_FFFF_FFFF_FFFF { printf("%llu ", v) }
	printf("\n")
}
