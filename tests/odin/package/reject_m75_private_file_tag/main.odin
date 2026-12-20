package main
import "core:fmt"
import "lib"
main :: proc() {
	fmt.println(lib.visible(), lib.pkg_only())
}
