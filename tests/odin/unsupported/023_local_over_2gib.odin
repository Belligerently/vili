// expect-unsupported
// A local larger than 2 GiB: OIR sizes are 32-bit, so Vili refuses the type instead
// of truncating it (M3B: before the fix it became an 8-byte stack slot).
package main

main :: proc() {
	x: [1 << 40]u8
	x[3] = 1
}
