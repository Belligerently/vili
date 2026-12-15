// expect-unsupported
// A pointer to a type larger than 2 GiB, dereferenced. Refused (32-bit OIR sizes).
package main

T :: [1 << 40]u8

main :: proc() {
	x: ^T = nil
	if x != nil {
		x[3] = 1
	}
}
