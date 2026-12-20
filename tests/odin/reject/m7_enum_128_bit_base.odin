// expect-error: type-mismatch
// M7: a 128-bit enum base is invalid (upstream check_enum_type); Vili refused it as unsupported.
package main

E :: enum u128 { A = 1 }

main :: proc() {
	_ = E.A
}
