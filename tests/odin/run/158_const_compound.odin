package main
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }
P :: struct { x, y: i32 }
A :: [3]i32{1, 2, 3}
Q :: P{4, 5}
main :: proc() {
	a := A
	q := Q
	printf("%d %d %d\n", a[2], q.y, A[1])
}
