// The runtime's card and bit_set[$E; $U] generic patterns (range and enum element types; $U is
// never bound upstream), and intrinsics.type_bit_set_underlying_type.
package main

import "base:runtime"
import "base:intrinsics"

Color :: enum u8 { Red, Green, Blue }

f :: proc(s: $S/bit_set[$E; $U]) -> int {
	return size_of(E) * 10 + size_of(S)
}
g :: proc(s: $S/bit_set[$E]) -> int {
	return size_of(E) * 10 + size_of(S)
}

h :: proc(s: $S/bit_set[$E]) -> E { return E{} }

main :: proc() {
	a: bit_set[Color] = {.Red, .Blue}
	b: bit_set[Color; u16] = {.Green}
	c: bit_set[0..<40] = {1, 2, 39}
	d: bit_set['a'..='z'; u32] = {'a', 'q'}
	runtime.print_int(f(b)); runtime.print_string("\n")
	runtime.print_int(g(a)); runtime.print_string("\n")
	runtime.print_int(g(c)); runtime.print_string("\n")
	runtime.print_int(f(c)); runtime.print_string("\n")
	runtime.print_int(f(d)); runtime.print_string("\n")
	runtime.print_typeid(typeid_of(type_of(h(c)))); runtime.print_string("\n")
	runtime.print_int(card(a)); runtime.print_string(" ")
	runtime.print_int(card(b)); runtime.print_string(" ")
	runtime.print_int(card(c)); runtime.print_string(" ")
	runtime.print_int(card(d)); runtime.print_string("\n")
}
