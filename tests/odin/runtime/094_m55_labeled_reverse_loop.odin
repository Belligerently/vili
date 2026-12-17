// M5.5: a label before `#reverse for` (`core:os` on Windows uses `loop: #reverse for`).
package main

import "core:fmt"

main :: proc() {
	xs := []int{1, 2, 3, 4, 5}
	outer: #reverse for x, i in xs {
		for y in 0..<3 {
			if y == 1 && x == 3 {
				continue outer
			}
			if x == 2 {
				break outer
			}
			fmt.println(i, x, y)
		}
	}
}
