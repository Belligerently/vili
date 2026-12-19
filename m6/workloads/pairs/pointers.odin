// M6 paired kernel: pointer chasing through a linked list laid out in a shuffled order.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

Node :: struct {
	next:  ^Node,
	value: u64,
}

N :: 200_000
ROUNDS :: 40

nodes: [N]Node
order: [N]int

main :: proc() {
	for i in 0 ..< N { order[i] = i }
	x := seed_v * 7
	for i := N - 1; i > 0; i -= 1 {
		x = x * 6364136223846793005 + 1442695040888963407
		j := int((x >> 33) % u64(i + 1))
		order[i], order[j] = order[j], order[i]
	}
	for i in 0 ..< N - 1 {
		nodes[order[i]].next = &nodes[order[i + 1]]
		nodes[order[i]].value = u64(i) * 3 + 1
	}
	nodes[order[N - 1]].next = nil
	nodes[order[N - 1]].value = 5
	sum: u64 = 0
	for r in 0 ..< ROUNDS {
		p := &nodes[order[0]]
		for p != nil {
			sum += p.value ~ u64(r)
			p = p.next
		}
	}
	printf("%llu\n", sum)
}
