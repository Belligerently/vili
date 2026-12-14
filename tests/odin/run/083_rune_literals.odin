// Tests rune literals and escape sequences (\n \t \\ \' \x \u \U octal), non-ASCII runes, and rune arithmetic.
package main

foreign import libc "system:System"
foreign libc {
	printf  :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	putchar :: proc "c" (c: i32) -> i32 ---
}

main :: proc() {
	printf("simple: %d %d %d %d\n", 'a', 'Z', '0', ' ')
	printf("escapes: %d %d %d %d %d %d\n", '\n', '\t', '\\', '\'', '\r', '\000')
	printf("more: %d %d %d %d %d\n", '\a', '\b', '\f', '\v', '"')
	printf("hex/oct: %d %d %d\n", '\x41', '\x7f', '\101')
	printf("unicode: %d %d %d %d\n", '\u00e9', '\u4e16', '\U0001F600', 'é')
	printf("cjk: %d\n", '世')
	r: rune = 'a'
	for i := 0; i < 26; i += 1 {
		putchar(i32(r))
		r += 1
	}
	putchar('\n')
	// upper-casing by arithmetic
	s: rune = 'h'
	putchar(i32(s - 'a' + 'A'))
	putchar('i' - 32)
	putchar('\n')
	// rune comparisons and conversions
	c: rune = '7'
	digit := c - '0'
	printf("digit=%d is_digit=%d\n", digit, c >= '0' && c <= '9')
	b := u8('x')
	printf("u8('x')=%u i8(rune 200)=%d\n", b, i8(rune(200) + r - r))
	// string-literal escapes reach C intact
	printf("tab[\t] quote[\"] backslash[\\] percent[%%] hex[\x41\x42]\n")
	// rune constant arithmetic
	OFFSET :: 'a' - 'A'
	printf("OFFSET=%d\n", OFFSET)
	big: rune = 0x10FFFF
	printf("big=%d big+1=%d\n", big, big + 1)
}
