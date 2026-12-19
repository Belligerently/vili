// M6 paired kernel: calls (recursive Fibonacci and a chain of small procedures).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

fib :: proc "c" (n: u64) -> u64 {
	if n < 2 { return n }
	return fib(n - 1) + fib(n - 2)
}

mix :: proc "c" (a, b: u64) -> u64 { return (a ~ b) * 31 + (a >> 3) }
step :: proc "c" (a: u64, i: u64) -> u64 { return mix(a, i) + mix(i, a >> 1) }

main :: proc() {
	f := fib(30 + seed_v)
	a := seed_v
	for i in u64(0) ..< 6_000_000 { a = step(a, i) }
	printf("%llu %llu\n", f, a)
}
