// expect-error: redeclared
// M5: package names must be unique in a program (they prefix link names); the initial
// package named like an imported one is refused at the imported package's clause.
package fmt

import real "core:fmt"

main :: proc() {
	real.println("x")
}
