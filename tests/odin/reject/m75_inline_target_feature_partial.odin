// expect-error: invalid-op
// M7.5: the caller enables "neon" but not "crc", which the inlined procedure also enables.
package main

@(enable_target_feature="neon,crc")
both :: #force_inline proc "contextless" (x: u32) -> u32 {
	return x + 1
}

@(enable_target_feature="neon")
caller :: proc "contextless" (x: u32) -> u32 {
	return both(x)
}

main :: proc() {
	_ = caller(3)
}
