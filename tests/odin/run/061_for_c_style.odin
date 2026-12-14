// Tests C-style for loops: init/cond/post variants, nested loops, continue/break, loop variable scoping.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	for i := 0; i < 5; i += 1 {
		printf("%lld ", i)
	}
	printf("\n")
	for i: i32 = 10; i > 0; i -= 3 {
		printf("%d ", i)
	}
	printf("\n")
	for i: u8 = 1; i != 0; i <<= 1 {
		printf("%u ", i)
	}
	printf("\n")
	// multiplication table triangle
	for i := 1; i <= 5; i += 1 {
		for j := 1; j <= i; j += 1 {
			printf("%3lld", i * j)
		}
		printf("\n")
	}
	// continue and break in C-style loops (post statement still runs on continue)
	sum := 0
	for i := 0; i < 100; i += 1 {
		if i % 3 == 0 { continue }
		if i > 20 { break }
		sum += i
	}
	printf("sum=%lld\n", sum)
	// loop with outer-declared variable and empty init/post
	k := 0
	for ; k < 1000; {
		k = k * 2 + 1
	}
	printf("k=%lld\n", k)
	// loop variable shadows outer
	i := 42
	for i := 0; i < 3; i += 1 {
		printf("inner i=%lld\n", i)
	}
	printf("outer i=%lld\n", i)
	// float loop
	for x: f64 = 0; x < 1; x += 0.25 {
		printf("x=%.2f ", x)
	}
	printf("\n")
	// loop body never executes
	for j := 10; j < 5; j += 1 {
		printf("never\n")
	}
	// decrementing unsigned with a guard
	for u: u32 = 5; u > 0; u -= 1 {
		printf("%u ", u)
	}
	printf("\n")
}
