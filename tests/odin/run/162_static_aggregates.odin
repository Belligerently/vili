package main

foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

Pair :: struct { name: string, value: i32, scale: f64 }
Op :: proc(a, b: i32) -> i32

add :: proc(a, b: i32) -> i32 { return a + b }
mul :: proc(a, b: i32) -> i32 { return a * b }

TABLE :: [3]Pair{{"one", 1, 0.5}, {"two", 2, 1.5}, {name = "three", value = 3}}

pairs := TABLE
primes := [6]u16{2, 3, 5, 7, 11, 13}
ops := [2]Op{add, mul}
labels := [3]cstring{"a", "bb", "ccc"}
grid := [2][3]i8{{1, -2, 3}, {-4, 5, -6}}
sparse := [8]i32{1 = 10, 5 = 50, 7 = -70}

counter :: proc() -> int {
	@(static) calls := [4]int{100, 200, 300, 400}
	calls[0] += 1
	return calls[0] + calls[3]
}

main :: proc() {
	for p in pairs {
		printf("%.*s %d %.2f\n", i32(len(p.name)), raw_data(p.name), p.value, p.scale)
	}
	sum := 0
	for v in primes { sum += int(v) }
	printf("%d\n", i32(sum))
	printf("%d %d\n", ops[0](6, 7), ops[1](6, 7))
	for l in labels { printf("%s ", l) }
	printf("\n%d %d %d\n", i32(grid[0][1]), i32(grid[1][2]), i32(grid[1][0]))
	for v, i in sparse { printf("%d:%d ", i32(i), v) }
	printf("\n")
	counter()
	printf("%d\n", i32(counter()))
	pairs[1].value = 22
	printf("%d %d\n", pairs[1].value, TABLE[1].value)
}
