// Tests bitwise & | ~ &~, unary ~ on signed/unsigned of each width, and logical ! on bools.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	a: u8 = 0b1100_1010
	b: u8 = 0b1010_0110
	printf("u8: & %x | %x ~ %x &~ %x ~a %x\n", a & b, a | b, a ~ b, a &~ b, ~a)
	c: i8 = 0x35
	d: i8 = -0x10
	printf("i8: & %d | %d ~ %d &~ %d ~c %d ~d %d\n", c & d, c | d, c ~ d, c &~ d, ~c, ~d)
	e: u16 = 0xBEEF
	f: u16 = 0x0FF0
	printf("u16: & %x | %x ~ %x &~ %x ~e %x\n", e & f, e | f, e ~ f, e &~ f, ~e)
	g: i16 = -2
	printf("i16: ~g %d g&7 %d\n", ~g, g & 7)
	h: u32 = 0xDEADBEEF
	k: u32 = 0x12345678
	printf("u32: & %x | %x ~ %x &~ %x ~h %x\n", h & k, h | k, h ~ k, h &~ k, ~h)
	m: i32 = 0
	printf("i32: ~0 %d ~(-1) %d\n", ~m, ~(m - 1))
	n: u64 = 0xFFFF_0000_FFFF_0000
	o: u64 = 0x0F0F_0F0F_0F0F_0F0F
	printf("u64: & %llx | %llx ~ %llx &~ %llx ~n %llx\n", n & o, n | o, n ~ o, n &~ o, ~n)
	p: i64 = -1
	printf("i64: ~p %lld p&~1 %lld\n", ~p, p &~ 1)
	q: int = 12345
	r: uint = 54321
	printf("int: %lld uint: %llu\n", ~q, ~r)

	t := true
	ff := false
	printf("bool: !t=%d !ff=%d t&&ff=%d t||ff=%d !!t=%d\n", !t, !ff, t && ff, t || ff, !!t)
	printf("bool eq: %d %d\n", t == ff, t != ff)
	// clear lowest set bit repeatedly
	x: u32 = 0xA5A5_0F00
	for x != 0 {
		printf("%x ", x)
		x &= x - 1
	}
	printf("\n")
	// isolate lowest set bit
	y: i32 = 0x0F00
	printf("low=%x\n", y & -y)
}
