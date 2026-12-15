// Thread-local storage (M4): globals and locals, per-thread instances across real
// pthreads, and a local with a constant initializer (Mach-O TLV descriptors).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	pthread_create :: proc "c" (t: ^rawptr, attr: rawptr, start: proc "c" (arg: rawptr) -> rawptr, arg: rawptr) -> i32 ---
	pthread_join :: proc "c" (t: rawptr, ret: ^rawptr) -> i32 ---
}

Pair :: struct { a, b: int }

@(thread_local) counter: int
@(thread_local) name: string
@(thread_local) pair: Pair
@(thread_local) zeroed: [8]int
results: [4]int
names: [4]string
sums: [4]int

bump :: proc "c" (n: int) {
	for _ in 0..<n {
		counter += 1
		zeroed[3] += 2
	}
}

work :: proc "c" (arg: rawptr) -> rawptr {
	k := int(uintptr(arg))
	bump(1000 * (k + 1))
	results[k] = counter
	name = "worker"
	names[k] = name
	pair.b = 2
	pair.a += k
	sums[k] = pair.a + pair.b + zeroed[3]
	return nil
}

main :: proc() {
	counter = 100
	name = "main"
	pair = {1, 2}
	threads: [4]rawptr
	for i in 0..<4 {
		pthread_create(&threads[i], nil, work, rawptr(uintptr(i)))
	}
	for i in 0..<4 {
		pthread_join(threads[i], nil)
	}
	for r, i in results {
		printf("%lld %.*s %lld\n", r, i32(len(names[i])), raw_data(names[i]), sums[i])
	}
	printf("%lld %.*s %lld %lld\n", counter, i32(len(name)), raw_data(name), pair.a, zeroed[3])
	p := &counter
	p^ += 1
	printf("%lld\n", counter)
	@(thread_local) local_tls: int = 7
	local_tls += 5
	printf("%lld\n", local_tls)
	cnt := 0
	for i in 0..<4 {
		pthread_create(&threads[i], nil, proc "c" (arg: rawptr) -> rawptr {
			@(thread_local) per: int = 40
			per += 2
			(^int)(arg)^ += per
			return nil
		}, &cnt)
		pthread_join(threads[i], nil)
	}
	printf("%lld\n", cnt)
}
