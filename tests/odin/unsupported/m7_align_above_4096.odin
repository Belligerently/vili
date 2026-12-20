// expect-unsupported
// M7: Vili supports `#align(N)` up to 4096 (upstream has no limit); stack slots above 16
// are over-allocated, so larger alignments are refused.
package main

Page :: struct #align(8192) {
	x: u8,
}

main :: proc() {
	p: Page
	_ = p
}
