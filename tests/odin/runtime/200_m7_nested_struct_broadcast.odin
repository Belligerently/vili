// M7: a struct value broadcasts across nested array levels (upstream test
// const_array_broadcast). An M7 change to broadcast checking had refused `[4][8]Item = Item{..}`.
package main

import "core:fmt"

Item :: struct {
	stage: int,
	size:  int,
}

nested_global: [2][3]Item = Item{stage = 1, size = 64}

main :: proc() {
	fmt.println(nested_global)
	it := Item{stage = 2, size = 7}
	local: [2][2]Item = it
	fmt.println(local)
	local = Item{3, 4}
	fmt.println(local)
	deep: [2][1][2]f32 = 1.5
	fmt.println(deep)
}
