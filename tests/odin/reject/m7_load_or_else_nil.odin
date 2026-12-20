// expect-error: invalid-op
// M7: `nil` is not a constant default for `#load(..) or_else`.
package main

main :: proc() {
	x: []u8 = #load("m7_no_such_file.bin") or_else nil
	_ = x
}
