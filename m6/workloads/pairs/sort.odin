// M6 paired kernel: hand-written quicksort (Lomuto partition, insertion sort below 16)
// of LCG-generated u64 values; no library code.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

N :: 1_000_000

data: [N]u64

insertion :: proc(a: []u64) {
	for i in 1 ..< len(a) {
		v := a[i]
		j := i
		for j > 0 && a[j - 1] > v {
			a[j] = a[j - 1]
			j -= 1
		}
		a[j] = v
	}
}

quick :: proc(a: []u64) {
	if len(a) < 16 {
		insertion(a)
		return
	}
	m := len(a) / 2
	a[m], a[len(a) - 1] = a[len(a) - 1], a[m]
	pivot := a[len(a) - 1]
	k := 0
	for i in 0 ..< len(a) - 1 {
		if a[i] < pivot {
			a[i], a[k] = a[k], a[i]
			k += 1
		}
	}
	a[k], a[len(a) - 1] = a[len(a) - 1], a[k]
	quick(a[:k])
	quick(a[k + 1:])
}

main :: proc() {
	x := seed_v * 12345
	for i in 0 ..< N {
		x = x * 6364136223846793005 + 1442695040888963407
		data[i] = x >> 16
	}
	quick(data[:])
	h: u64 = 0
	for i in 0 ..< N {
		h = h * 31 + data[i]
	}
	printf("%llu %llu %llu\n", data[0], data[N - 1], h)
}
