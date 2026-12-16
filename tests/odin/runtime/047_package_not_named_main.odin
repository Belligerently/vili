package any_name_at_all

// M5: the initial package may have any name (Vili required `package main` since M1);
// ODIN_BUILD_PROJECT_NAME is the name of its directory.

import "core:fmt"

Point :: struct { x, y: int }

main :: proc() {
	fmt.println("hello from", #procedure, ODIN_BUILD_PROJECT_NAME)
	fmt.println(Point{1, 2}, typeid_of(Point))
}
