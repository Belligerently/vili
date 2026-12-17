// M5.5 final audit: this file has CRLF line ends on purpose. Raw strings must not keep
// the carriage returns (upstream strips them); the official compiler gives the same output.
package main

import "core:fmt"

main :: proc() {
	a := `one
two`
	fmt.println(len(a), transmute([]u8)a)
	b := `x`
	fmt.println(len(b), b)
	c := "tab\tend"
	fmt.println(len(c))
	d := ```
		indented
		block
		```
	fmt.println(len(d), transmute([]u8)d)
	fmt.printf("%q\n", a)
}
