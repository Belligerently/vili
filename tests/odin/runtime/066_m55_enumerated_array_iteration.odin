package main

// M5.5: `for v, i in arr` over an enumerated array: `i` is the enum value `min + i`,
// sparse gaps included, also `#reverse`, by reference and through a pointer.
import "core:fmt"
C :: enum u8 { A = 3, B, C, D }
N :: enum i16 { Neg = -2, Zero = 0, Two = 2 }
main :: proc() {
	a := [C]int{.A = 10, .B = 20, .C = 30, .D = 40}
	for v, i in a { fmt.print(v, i, " ") }
	fmt.println()
	for &v in a { v += 1 }
	#reverse for v, i in a { fmt.print(v, i, " ") }
	fmt.println()
	s := #sparse[N]string{.Neg = "n", .Zero = "z", .Two = "t"}
	for v, i in s { fmt.print(v, i, int(i), "|") }
	fmt.println()
	p := &a
	for v in p { fmt.print(v, " ") }
	fmt.println()
}
