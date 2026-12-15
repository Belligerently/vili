// M3B minimal multi-file support: three files; the foreign block is in c.odin and its
// procedures are used from a.odin and b.odin; enums, unions and bit_sets cross files.
package main

main :: proc() {
	c := Color.Green
	report(c)
	v: Value = 2.5
	describe(v)
	v = 7
	describe(v)
	fs := Flags{.Bold, .Under}
	printf("%d %d\n", card(fs), .Bold in fs ? 1 : 0)
}
