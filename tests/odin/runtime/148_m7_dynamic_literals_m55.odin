#+feature dynamic-literals
package main

import "core:fmt"

// M5.5: literals of dynamic arrays and maps under `#+feature dynamic-literals` are valid Odin
// that Vili refused explicitly (it reported a type error).
// M7: implemented; moved from unsupported/m55_dynamic_literals.odin and extended to print
// the result, which is now compared with official.
main :: proc() {
	d := [dynamic]int{1, 2}
	fmt.println(d, len(d))
	delete(d)
}
