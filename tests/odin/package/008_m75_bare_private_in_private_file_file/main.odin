// M7.5 final audit: in a file tagged `#+private file`, a bare `@(private)` makes a
// declaration package-private (visible to the package's other files), as
// `@(private="package")` does. Vili treated it as file-private.
package main

import "pkg"

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	printf("%lld\n", i64(pkg.peek()))
}
