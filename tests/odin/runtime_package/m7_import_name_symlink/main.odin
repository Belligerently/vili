// M7: an import's name is the last element of its path as written (upstream
// `path_spelled`), so `alias`, a symbolic link to `pkg`, declares `alias`, and both names
// refer to the same package (Vili named it after the link's target and reported a
// redeclaration; upstream tests/issues/test_paths_identity).
package main

import "core:fmt"
import "pkg"
import "alias"

main :: proc() {
	v: pkg.T = alias.T{x = alias.X}
	fmt.println(v.x, pkg.X == alias.X)
}
