// M5.5: the index of an interval loop (`for x, i in 1..<4`, examples/demo) and `#unroll(N)`.
package main

import "core:fmt"

E :: enum u8 { A = 3, B, C, D }

main :: proc() {
	for x, i in 1..<4 {
		fmt.println(x, i)
	}
	for x, i in u8(250)..=255 {
		fmt.println(x, i, type_of(i) == int)
	}
	for e, i in E.B..=E.D {
		fmt.println(e, i)
	}
	#unroll for x, i in 5..<7 {
		fmt.println("unroll", x, i)
	}
	array := [4]int{1, 2, 3, 4}
	count := 0
	#unroll(2) for v in array {
		count += v
	}
	fmt.println(count)
	for _, i in -2..=0 {
		if i == 1 { continue }
		fmt.println("i", i)
	}
}
