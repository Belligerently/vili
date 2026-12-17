package main

// M5.5: endian-specific integers as indices (stdlib survey).
import "core:fmt"
main :: proc() {
	buf := []u8{10, 20, 30, 40, 50}
	n: u32be = 3
	m: u16le = 1
	k := i64be(4)
	arr := [5]int{1, 2, 3, 4, 5}
	fmt.println(buf[:n], buf[m:n], buf[n], arr[m], arr[k], buf[m:][:n-1])
}
