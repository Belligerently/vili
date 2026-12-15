// A global initialized with a compound literal (moved from unsupported/022 in M4, when
// constant aggregate initializers became static data).
package main

table := [3]int{1, 2, 3}

main :: proc() {
	_ = table[0]
}
