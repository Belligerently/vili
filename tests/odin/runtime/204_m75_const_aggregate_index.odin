// M7.5: constant indexing of array, enumerated-array and struct literals (constagg).
package main
import "core:fmt"
A :: [4]int{1, 2, 0, 9}
B :: [4]int{0 = 5, 2 = 7}
E :: enum {X, Y, Z}
C :: #partial [E]int{.Y = 3}
S :: struct { a, b: int }
D :: S{b = 4}
main :: proc() {
	fmt.println(A[1], B[2], C[.Y], D.b, D.a)
}
