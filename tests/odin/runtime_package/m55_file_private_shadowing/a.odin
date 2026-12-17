// M5.5: a @(private="file") declaration may share its name with a package-level
// declaration of another file (markdown-preview, upstream tests/internal).
package main

import "core:fmt"

before :: proc(a, b: int) -> bool { return a < b }

main :: proc() {
	fmt.println(before(1, 2), from_b(), Packed{1, 2}, size_of(Packed))
}

Packed :: struct { a, b: int }
