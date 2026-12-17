package main

// M5.5: procedure group selection: an `any` parameter accepts any value with the lowest
// score (stdlib survey).
import "core:fmt"
ca :: proc(text: any, codes: string, allocator := context.temp_allocator) -> string { return "alloc" }
cb :: proc(buf: []byte, text: any, codes: string) -> string { return "buf" }
color :: proc { ca, cb }
main :: proc() {
	s := "x"
	fmt.println(color(s, "y"), color([]byte{}, s, "z"))
}
