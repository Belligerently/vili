// M7: bit_sets with endian-specific underlying types (native in registers, the type's byte order
// in memory). Iterating a big-endian bit_set does not terminate in the official build (dev-2026-12),
// so it is left out here.
package main

import "core:fmt"
import "base:intrinsics"

Flag :: enum u16 { A, B, C = 9, D = 15 }
Le :: bit_set[Flag; u16le]
Be :: bit_set[Flag; u16be]
Wide :: bit_set[0..<32; u32be]

Hdr :: struct { tag: u8, le: Le, be: Be, w: Wide }

G_BE := Be{.A, .C}
G_HDR := Hdr{tag = 1, le = {.B, .D}, be = {.A, .D}, w = {0, 31, 8}}
G_PTR: Be

main :: proc() {
	h := Hdr{tag = 2, le = {.A, .C}, be = {.B, .C}, w = {1, 2, 24}}
	fmt.println(h, transmute([2]u8)h.le, transmute([2]u8)h.be, transmute([4]u8)h.w)
	fmt.println(G_BE, G_HDR, transmute([2]u8)G_BE, transmute([2]u8)G_HDR.be)
	p := &G_PTR
	p^ += {.D}
	p^ |= {.A}
	fmt.println(G_PTR, .D in G_PTR, .B in G_PTR, transmute(u16)G_PTR, transmute(u16be)G_PTR)
	h.be -= {.B}
	h.be += {.A}
	h.w ~= {31}
	fmt.println(h.be, h.w, h.be == Be{.A, .C}, transmute([2]u8)h.be, h.w <= Wide{1, 2, 24, 31})
	arr := [2]Be{{.A}, {.D, .C}}
	for x in arr { fmt.print(x, transmute(u16)x, "") }
	fmt.println()
	fmt.println()
	fmt.println(type_info_of(Be), intrinsics.type_is_endian_big(Be), intrinsics.type_bit_set_underlying_type(Le) == u16le, size_of(Wide))
	m := map[Be]int{}
	defer delete(m)
	m[{.A}] = 1
	m[{.C, .D}] = 2
	fmt.println(m[{.A}], m[{.D, .C}], len(m))
	raw := u16be(0x0201)
	be2 := transmute(Be)raw
	fmt.println(be2, transmute(u16be)be2, transmute(u16)Le{.B})
}
