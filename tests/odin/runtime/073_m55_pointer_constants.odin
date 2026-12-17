package main

// M5.5: constant conversions of pointer-like values (stdlib survey).
import "core:fmt"
import "core:c"
NULL2 :: rawptr(uintptr(0))
HI :: rawptr(uintptr(0x1000))
U :: uintptr(HI) + 8
main :: proc() {
	p: rawptr = c.NULL
	q := HI
	fmt.println(p == nil, p == c.NULL, q == HI, uintptr(q), U, NULL2 == nil, c.NULL)
	arr := [2]rawptr{NULL2, HI}
	fmt.println(arr[1] == HI, uintptr(arr[1]))
}
