// Tests digit manipulation: digit sums, digital roots, palindromes, reversal, Armstrong numbers, base conversions.
package main

foreign import libc "system:System"
foreign libc {
	printf  :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	putchar :: proc "c" (c: i32) -> i32 ---
}

digit_sum :: proc(n: u64) -> u64 {
	s: u64 = 0
	v := n
	for v > 0 {
		s += v % 10
		v /= 10
	}
	return s
}

digital_root :: proc(n: u64) -> u64 {
	v := n
	for v >= 10 { v = digit_sum(v) }
	return v
}

reverse :: proc(n: u64) -> u64 {
	r: u64 = 0
	v := n
	for v > 0 {
		r = r * 10 + v % 10
		v /= 10
	}
	return r
}

ipow :: proc(b: u64, e: u32) -> u64 {
	r: u64 = 1
	for i: u32 = 0; i < e; i += 1 { r *= b }
	return r
}

num_digits :: proc(n: u64) -> u32 {
	if n == 0 { return 1 }
	d: u32 = 0
	v := n
	for v > 0 { d += 1; v /= 10 }
	return d
}

print_base :: proc(n: u64, base: u64) {
	// print most significant digit first using a divisor
	if n == 0 { putchar('0'); return }
	div: u64 = 1
	for n / div >= base { div *= base }
	v := n
	for div > 0 {
		d := v / div
		putchar(i32(d) + '0' if d < 10 else i32(d) - 10 + 'a')
		v %= div
		div /= base
	}
}

main :: proc() {
	printf("digit_sum: %llu %llu %llu\n", digit_sum(0), digit_sum(987654321), digit_sum(18446744073709551615))
	printf("digital_root: %llu %llu %llu\n", digital_root(65536), digital_root(999999999999), digital_root(18446744073709551615))
	printf("reverse: %llu %llu\n", reverse(1234567890), reverse(1000))
	pal := 0
	for n: u64 = 1; n < 100000; n += 1 {
		if reverse(n) == n { pal += 1 }
	}
	printf("palindromes below 100000: %lld\n", pal)
	printf("armstrong:")
	for n: u64 = 1; n < 100000; n += 1 {
		k := num_digits(n)
		s: u64 = 0
		v := n
		for v > 0 {
			s += ipow(v % 10, k)
			v /= 10
		}
		if s == n { printf(" %llu", n) }
	}
	printf("\n")
	bases: u64 = 2
	for bases <= 16 {
		printf("255 in base %llu: ", bases)
		print_base(255, bases)
		putchar('\n')
		bases += 7
	}
	print_base(18446744073709551615, 16)
	putchar('\n')
	print_base(18446744073709551615, 10)
	putchar('\n')
}
