// expect-unsupported
// M5.5: `A, B :: 1, 2` (this test's original subject) is now supported; see
// runtime/100_m55_multiple_constant_declaration. The test now covers `bit_field` types,
// which the official compiler accepts and Vili does not support yet.
package main

Flags :: bit_field u8 {
	a: u8 | 3,
	b: bool | 1,
}

main :: proc() {
	f: Flags
	f.a = 5
	_ = f
}
