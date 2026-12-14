// Tests switch with a tag: single and multi-value cases, default case placement, no implicit fallthrough, various tag types.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

name_digit :: proc(d: i32) {
	switch d {
	case 0: printf("zero ")
	case 1, 3, 5, 7, 9: printf("odd ")
	case 2, 4, 6, 8: printf("even ")
	case: printf("other ")
	}
}

default_first :: proc(x: u8) -> i32 {
	switch x {
	case:
		return -1
	case 'a':
		return 1
	case 'b', 'c':
		return 2
	}
	return 0
}

no_default :: proc(x: i64) -> i64 {
	r: i64 = 0
	switch x {
	case -1: r = 100
	case 1 << 40: r = 200
	case -9223372036854775808: r = 300
	}
	return r
}

bool_switch :: proc(b: bool) {
	switch b {
	case true: printf("T")
	case false: printf("F")
	}
}

main :: proc() {
	for i: i32 = -1; i <= 10; i += 1 {
		name_digit(i)
	}
	printf("\n")
	printf("%d %d %d %d\n", default_first('a'), default_first('b'), default_first('c'), default_first('z'))
	printf("%lld %lld %lld %lld\n", no_default(-1), no_default(1 << 40), no_default(-9223372036854775808), no_default(5))
	bool_switch(true); bool_switch(false)
	printf("\n")
	// rune tag
	r: rune = 'x'
	switch r {
	case 'a', 'e', 'i', 'o', 'u': printf("vowel\n")
	case 'x': printf("ex\n")
	case: printf("consonant\n")
	}
	// empty case bodies and break inside case
	hits := 0
	for i in 0..<6 {
		switch i {
		case 0:
		case 1:
			hits += 1
			if hits > 0 { break }
			hits += 100
		case 2, 3:
			hits += 10
		case:
			hits += 1000
		}
	}
	printf("hits=%lld\n", hits)
	// tag expression is a computation, cases are constant expressions
	v := 17
	switch v * 2 + 1 {
	case 7 * 5: printf("35\n")
	case 0x23 - 1: printf("34\n")
	case: printf("no\n")
	}
	// unsigned tag with big values
	u: u32 = 0xFFFF_FFFF
	switch u {
	case 0xFFFF_FFFF: printf("max\n")
	case 0: printf("zero\n")
	}
}
