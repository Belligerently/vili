package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

show :: proc(name: cstring, x: u128) {
	printf("%s %016llx%016llx\n", name, u64(x >> 64), u64(x))
}
shows :: proc(name: cstring, x: i128) {
	printf("%s %016llx%016llx\n", name, u64(u128(x) >> 64), u64(x))
}

Pair :: struct { a: u8, w: u128, b: i32 }

twice :: proc(x: u128) -> u128 { return x + x }
mix :: proc(a: i128, b: u64, c: u128) -> (i128, u128) { return a * i128(b), c ~ u128(b) }

main :: proc() {
	a: u128 = 0xffff_ffff_ffff_ffff
	b := a + 1
	show("carry", b)
	show("borrow", b - 1)
	zero: u128
	show("sub0", zero - 1)
	m := u128(0x94d049bb133111eb) * u128(0xdeadbeefcafebabe)
	show("mul", m)
	show("mulhi", m >> 64)
	n: u128 = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210
	for s in ([]uint{0, 1, 31, 63, 64, 65, 100, 127, 128, 200}) {
		printf("shift %d\n", i32(s))
		show(" shl", n << s)
		show(" shr", n >> s)
		shows(" ashr", i128(n | (1 << 127)) >> s)
	}
	x: i128 = -5
	y: i128 = 3
	shows("neg", -x)
	shows("mul", x * y)
	shows("not", ~x)
	printf("cmp %d %d %d %d %d %d\n", i32(x < y), i32(x > y), i32(x <= x), i32(x >= y), i32(x == -5), i32(x != y))
	ux, uy := u128(x), u128(y)
	printf("ucmp %d %d %d\n", i32(ux < uy), i32(ux > uy), i32(ux == u128(x)))
	big: u128 = 1 << 100
	printf("cmp2 %d %d\n", i32(big > u128(max(u64))), i32(u128(max(u64)) < big))
	printf("trunc %llu %d %d\n", u64(big + 7), i32(i128(-2)), u8(n))
	z := i64(-9)
	shows("sext", i128(z))
	show("zext-of-i64", u128(z))
	show("from-u32", u128(u32(0xffffffff)))
	c := n
	c += 1
	c *= 3
	c <<= 4
	c |= 0xf
	c &~= 0x3
	c ~= 1 << 90
	show("compound", c)
	p := Pair{1, n, -1}
	p.w >>= 8
	show("field", p.w)
	show("twice", twice(n))
	r1, r2 := mix(-7, 1 << 40, n)
	shows("mix1", r1)
	show("mix2", r2)
	arr := [3]u128{1, 2, n}
	show("arr", arr[2] + arr[1])
	printf("sizes %d %d %d\n", i32(size_of(u128)), i32(align_of(i128)), i32(size_of(Pair)))
	k := uint(70)
	show("var-shift", u128(1) << k)
	printf("minmax %d\n", i32(max(i128) > 0))
	shows("min", min(i128))
	show("max", max(u128))
}
