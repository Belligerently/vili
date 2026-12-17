package main

// M5.5 (audit A-02): aggregate assignment through two pointers into one object may overlap
// partially; the result must be as if the whole source were read first (memmove). Every copy
// size class of the native backend (windows up to 32 bytes, unrolled chunks up to 128, the
// loop beyond) is shifted forward and backward by small and chunk-sized distances.

import "core:fmt"

BUF :: 1024
BASE :: 400

check :: proc($N: int, buf: ^[BUF]u8, shift: int) -> u64 {
	for i in 0 ..< BUF { buf[i] = u8((i * 7 + 3) & 0xff) }
	p := (^[N]u8)(&buf[BASE + shift])
	q := (^[N]u8)(&buf[BASE])
	p^ = q^
	h: u64 = 1469598103934665603
	for i in 0 ..< BUF { h = (h ~ u64(buf[i])) * 1099511628211 }
	return h
}

Pair :: struct { a: i64, b: [3]i32 }

main :: proc() {
	buf: [BUF]u8
	shifts := [?]int{-33, -31, -17, -16, -15, -9, -8, -7, -4, -3, -2, -1, 0, 1, 2, 3, 4, 7, 8, 9, 15, 16, 17, 31, 33}
	total: u64 = 0

	for s in shifts { h := check(1, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 1, s, h) }
	for s in shifts { h := check(2, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 2, s, h) }
	for s in shifts { h := check(3, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 3, s, h) }
	for s in shifts { h := check(4, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 4, s, h) }
	for s in shifts { h := check(5, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 5, s, h) }
	for s in shifts { h := check(6, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 6, s, h) }
	for s in shifts { h := check(7, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 7, s, h) }
	for s in shifts { h := check(8, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 8, s, h) }
	for s in shifts { h := check(9, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 9, s, h) }
	for s in shifts { h := check(10, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 10, s, h) }
	for s in shifts { h := check(11, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 11, s, h) }
	for s in shifts { h := check(12, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 12, s, h) }
	for s in shifts { h := check(13, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 13, s, h) }
	for s in shifts { h := check(14, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 14, s, h) }
	for s in shifts { h := check(15, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 15, s, h) }
	for s in shifts { h := check(16, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 16, s, h) }
	for s in shifts { h := check(17, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 17, s, h) }
	for s in shifts { h := check(18, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 18, s, h) }
	for s in shifts { h := check(19, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 19, s, h) }
	for s in shifts { h := check(20, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 20, s, h) }
	for s in shifts { h := check(21, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 21, s, h) }
	for s in shifts { h := check(22, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 22, s, h) }
	for s in shifts { h := check(23, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 23, s, h) }
	for s in shifts { h := check(24, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 24, s, h) }
	for s in shifts { h := check(25, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 25, s, h) }
	for s in shifts { h := check(26, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 26, s, h) }
	for s in shifts { h := check(27, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 27, s, h) }
	for s in shifts { h := check(28, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 28, s, h) }
	for s in shifts { h := check(29, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 29, s, h) }
	for s in shifts { h := check(30, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 30, s, h) }
	for s in shifts { h := check(31, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 31, s, h) }
	for s in shifts { h := check(32, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 32, s, h) }
	for s in shifts { h := check(33, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 33, s, h) }
	for s in shifts { h := check(34, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 34, s, h) }
	for s in shifts { h := check(35, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 35, s, h) }
	for s in shifts { h := check(36, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 36, s, h) }
	for s in shifts { h := check(37, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 37, s, h) }
	for s in shifts { h := check(38, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 38, s, h) }
	for s in shifts { h := check(39, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 39, s, h) }
	for s in shifts { h := check(40, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 40, s, h) }
	for s in shifts { h := check(47, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 47, s, h) }
	for s in shifts { h := check(48, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 48, s, h) }
	for s in shifts { h := check(49, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 49, s, h) }
	for s in shifts { h := check(63, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 63, s, h) }
	for s in shifts { h := check(64, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 64, s, h) }
	for s in shifts { h := check(65, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 65, s, h) }
	for s in shifts { h := check(100, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 100, s, h) }
	for s in shifts { h := check(127, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 127, s, h) }
	for s in shifts { h := check(128, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 128, s, h) }
	for s in shifts { h := check(129, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 129, s, h) }
	for s in shifts { h := check(130, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 130, s, h) }
	for s in shifts { h := check(143, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 143, s, h) }
	for s in shifts { h := check(144, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 144, s, h) }
	for s in shifts { h := check(145, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 145, s, h) }
	for s in shifts { h := check(200, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 200, s, h) }
	for s in shifts { h := check(255, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 255, s, h) }
	for s in shifts { h := check(256, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 256, s, h) }
	for s in shifts { h := check(300, &buf, s); total = total * 31 + h; fmt.printf("%d %d %x\n", 300, s, h) }
	fmt.println("total", total)

	// Struct elements of an array shifted by one through pointers (overlap by most of a struct).
	ps: [6]Pair
	for i in 0 ..< 6 { ps[i] = Pair{i64(i), {i32(i), i32(i * 2), i32(i * 3)}} }
	src := (^[4]Pair)(&ps[0])
	dst := (^[4]Pair)(&ps[1])
	dst^ = src^
	fmt.println(ps)
	ps2 := ps
	src2 := (^[4]Pair)(&ps2[2])
	dst2 := (^[4]Pair)(&ps2[1])
	dst2^ = src2^
	fmt.println(ps2)
}
