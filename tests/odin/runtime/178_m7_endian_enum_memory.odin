// M7: enums with endian-specific base types through #soa, dynamic arrays, maps, statics and casts.
#+feature dynamic-literals
package main

import "core:fmt"
import "base:intrinsics"

Code :: enum u16be { A = 1, B = 0x0203, C = 0x7F00 }
Le :: enum u32le { X = 5, Y = 0x01020304 }

Rec :: struct { c: Code, n: u8 }

TABLE := []Code{.C, .A, .B}
CONST_ARR :: [3]Code{.B, .C, .A}

main :: proc() {
	s: #soa[3]Rec
	s[0] = {.B, 1}
	s[1].c = .C
	fmt.println(s[0].c, s[1].c, s[2].c, s.c[0])
	d: [dynamic]Code
	defer delete(d)
	append(&d, Code.A, Code.C)
	append(&d, Code.B)
	fmt.println(d[:], transmute([]u8)d[:][0:1])
	buf: [3]Code
	copy(buf[:], TABLE)
	fmt.println(buf, TABLE, CONST_ARR, CONST_ARR[1])
	m := map[Code]Le{.A = .X, .B = .Y}
	defer delete(m)
	keys := 0
	for k, v in m { keys += int(k) + int(v) }
	fmt.println(keys, m[.B])
	fmt.println(intrinsics.type_is_endian_big(Code), intrinsics.type_is_endian_little(Le), type_info_of(Code), type_info_of(Le))
	ptr := &buf[1]
	ptr^ = .B
	raw := transmute([6]u8)buf
	fmt.println(raw, (^u16be)(ptr)^, Code(u16be(0x7F00)))
	x := Code.C
	y := u16be(x)
	z := Code(y)
	fmt.println(y, z, u16(Code.B), Le.Y)
}
