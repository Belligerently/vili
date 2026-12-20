// M7: untyped string constants as u8, u16 and rune arrays of their length (core:odin/doc-format).
package main

import "core:fmt"

Magic :: "odindoc\x00"
Hdr :: struct { magic: [8]byte, n: int }

G: [8]byte = Magic
GR: [3]rune = "héy"
GU: [2]u16 = "€x"

check :: proc(h: ^Hdr) -> bool { return h.magic == Magic }

main :: proc() {
	h := Hdr{magic = Magic, n = 1}
	fmt.println(h, check(&h), h.magic != Magic, G, GR, GU)
	h.magic[0] = 'O'
	fmt.println(check(&h), h.magic != "Odindoc\x00")
	r: [3]rune = "日本語"
	u: [4]u16 = "a€bc"
	b: [0]u8 = ""
	fmt.println(r, u, len(b))
	arr := [2][3]u8{"abc", "xyz"}
	fmt.println(arr)
}
