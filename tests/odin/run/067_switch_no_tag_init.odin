// Tests tagless switch (case conditions evaluated in order) and switch with init statements.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

check :: proc(tag: i32, b: bool) -> bool {
	printf("c%d ", tag)
	return b
}

bucket :: proc(x: f64) -> i32 {
	switch {
	case x < 0: return -1
	case x < 1: return 0
	case x < 10: return 1
	case x < 100: return 2
	}
	return 3
}

compute :: proc(x: i32) -> i32 { return x * 3 - 1 }

main :: proc() {
	printf("%d %d %d %d %d\n", bucket(-5), bucket(0.5), bucket(9.99), bucket(50), bucket(1e9))
	// conditions are evaluated in order and stop at the first true case
	switch {
	case check(1, false): printf("one\n")
	case check(2, true): printf("two\n")
	case check(3, true): printf("three\n")
	}
	switch {
	case check(4, false), check(5, true), check(6, true):
		printf("multi\n")
	case:
		printf("default\n")
	}
	switch {
	case check(7, false): printf("no\n")
	case: printf("default only\n")
	}
	// switch with init and tag
	for i: i32 = 0; i < 5; i += 1 {
		switch y := compute(i); y {
		case -1: printf("y=-1 ")
		case 2, 5: printf("y=%d small ", y)
		case: printf("y=%d big ", y)
		}
	}
	printf("\n")
	// switch with init but no tag
	for i: i32 = 0; i < 4; i += 1 {
		switch z := compute(i) * 2; {
		case z < 0: printf("neg%d ", z)
		case z < 10: printf("lt10:%d ", z)
		case: printf("ge10:%d ", z)
		}
	}
	printf("\n")
	// init variable shadows outer
	z: i32 = 1000
	switch z := z + 1; z {
	case 1001: printf("inner z=%d\n", z)
	}
	printf("outer z=%d\n", z)
}
