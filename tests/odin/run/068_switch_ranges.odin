// Tests switch range cases a..<b and a..=b, mixing ranges with single values, on signed, unsigned and rune tags.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

kind :: proc(c: rune) -> i32 {
	switch c {
	case '0'..='9': return 1
	case 'a'..='z', 'A'..='Z', '_': return 2
	case ' ', '\t', '\n': return 3
	}
	return 0
}

band :: proc(x: i32) -> i32 {
	switch x {
	case -100..<0: return -1
	case 0: return 0
	case 1..<10: return 1
	case 10..=99: return 2
	case 100..<1000: return 3
	case: return 9
	}
}

ubucket :: proc(x: u8) -> i32 {
	switch x {
	case 0..<64: return 0
	case 64..<128: return 1
	case 128..<192: return 2
	case 192..=255: return 3
	}
	return -1
}

main :: proc() {
	s: rune = 'a'
	printf("kinds:")
	for c in '0'..='~' {
		k := kind(c)
		if c % 8 == 0 { printf(" ") }
		printf("%d", k)
	}
	printf(" | %d %d %d\n", kind(' '), kind('\t'), kind(s))
	printf("bands:")
	for x: i32 = -150; x <= 1100; x += 50 {
		printf(" %d", band(x))
	}
	printf(" | %d %d %d %d %d %d\n", band(-100), band(-1), band(9), band(10), band(99), band(100))
	printf("ubuckets:")
	for x: u32 = 0; x < 256; x += 21 {
		printf(" %d", ubucket(u8(x)))
	}
	printf(" | %d %d %d\n", ubucket(63), ubucket(64), ubucket(255))
	// i64 ranges with large values
	big: i64 = 5000000000
	switch big {
	case -9223372036854775808..<0: printf("neg\n")
	case 0..<4294967296: printf("u32 range\n")
	case 4294967296..=9223372036854775807: printf("beyond u32\n")
	}
}
