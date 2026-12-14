// Tests every compound assignment operator (+= -= *= /= %= %%= &= |= ~= &~= <<= >>=) at several widths.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	a: i32 = 100
	a += 23;  printf("+= %d\n", a)
	a -= 200; printf("-= %d\n", a)
	a *= 3;   printf("*= %d\n", a)
	a /= 4;   printf("/= %d\n", a)
	a %= 7;   printf("%%= %d\n", a)
	a = -23
	a %%= 7;  printf("%%%%= %d\n", a)
	a = 0x5A5A
	a &= 0x0FF0; printf("&= %x\n", a)
	a |= 0x7001; printf("|= %x\n", a)
	a ~= 0x1234; printf("~= %x\n", a)
	a &~= 0x00F0; printf("&~= %x\n", a)
	a <<= 4;  printf("<<= %x\n", a)
	a >>= 2;  printf(">>= %x\n", a)
	a = -1024
	a >>= 3;  printf("signed >>= %d\n", a)

	b: u8 = 200
	b += 100; printf("u8 += %u\n", b)
	b -= 50;  printf("u8 -= %u\n", b)
	b *= 9;   printf("u8 *= %u\n", b)
	b <<= 3;  printf("u8 <<= %u\n", b)
	b |= 0x81; printf("u8 |= %u\n", b)
	b >>= 1;  printf("u8 >>= %u\n", b)
	b ~= 0xFF; printf("u8 ~= %u\n", b)
	b &~= 0x0F; printf("u8 &~= %u\n", b)
	b %%= 7;  printf("u8 %%%%= %u\n", b)

	c: i16 = -30000
	c -= 5000; printf("i16 -= %d\n", c)
	c *= 2;    printf("i16 *= %d\n", c)
	c <<= 5;   printf("i16 <<= %d\n", c)
	c >>= 2;   printf("i16 >>= %d\n", c)

	d: u64 = 1
	d <<= 63; printf("u64 <<= %llu\n", d)
	d >>= 13; printf("u64 >>= %llu\n", d)
	d -= 1;   printf("u64 -= %llu\n", d)
	d %= 1000003; printf("u64 %%= %llu\n", d)

	e: i64 = -9
	e %%= 4; printf("i64 %%%%= %lld\n", e)
	e = 9
	e %%= -4; printf("i64 %%%%= neg %lld\n", e)

	f: f64 = 10
	f += 0.5; f -= 3; f *= 2; f /= 4
	printf("f64 compound %f\n", f)
	g: f32 = 7
	g /= 2; g *= g; g -= 0.25
	printf("f32 compound %f\n", g)
}
