// M7 (odin-http handlers.odin, map[net.Address]int): maps with struct, union and fixed-array keys, hashed field by field, by held variant and element by element as upstream's lb_hasher_proc_for_type does (bytewise when simple-compare). Iteration order depends on the map's address, which differs run to run in both compilers, so only order-independent results are printed.
package main

import "core:fmt"

IP4 :: distinct [4]u8
IP6 :: distinct [8]u16be
Address :: union { IP4, IP6 }

Key :: struct {
	name: string,
	id:   i32,
	f:    f64,
}

Pt :: struct { x, y: i32 }

Nested :: struct {
	k:    Key,
	tags: [2]string,
	addr: Address,
}

main :: proc() {
	hits: map[Address]int
	defer delete(hits)
	for i in 0..<20 {
		a: Address = IP4{10, 0, 0, u8(i % 7)}
		hits[a] += 1
		if i % 3 == 0 {
			b: Address = IP6{0xfe80, 0, 0, 0, 0, 0, 0, u16be(i)}
			hits[b] = hits[b] + 2
		}
	}
	total := 0
	for k, v in hits { total += v }
	// A nil union key hashes to the map's seed itself (upstream lb_hasher_proc_for_type);
	// iteration skips it when the seed has the tombstone bit set, in both compilers, so it
	// is added after iterating.
	n: Address
	hits[n] = 99
	fmt.println(len(hits), total, hits[n], hits[IP4{10, 0, 0, 3}], hits[IP6{0xfe80, 0, 0, 0, 0, 0, 0, 9}], IP4{1, 2, 3, 4} in hits, IP6{0xfe80, 0, 0, 0, 0, 0, 0, 1} in hits)

	m: map[Key]string
	defer delete(m)
	names := []string{"alpha", "beta", "gamma", "delta", "eps"}
	for s, i in names {
		m[Key{s, i32(i), f64(i) * 0.5}] = s
	}
	m[Key{"beta", 1, 0.5}] = "BETA"
	m[Key{"z", 0, -0.0}] = "negzero"
	// -0.0 and +0.0 hash and compare equal (upstream hashes floats as f64 values).
	fmt.println(m[Key{"z", 0, 0.0}], m[Key{"beta", 1, 0.5}], Key{"beta", 2, 0.5} in m)
	delete_key(&m, Key{"gamma", 2, 1.0})
	fmt.println(len(m), Key{"gamma", 2, 1.0} in m, m[Key{"eps", 4, 2}])
	// A key whose string has the same bytes but another address.
	buf := [5]u8{'d', 'e', 'l', 't', 'a'}
	fmt.println(m[Key{string(buf[:]), 3, 1.5}])

	pm: map[Pt]int
	defer delete(pm)
	for i in 0..<100 { pm[Pt{i32(i), i32(i * i)}] = i }
	s := 0
	for k, v in pm { s += int(k.x) * v }
	fmt.println(len(pm), s, pm[Pt{7, 49}], Pt{7, 48} in pm)

	am: map[[2]string]int
	defer delete(am)
	am[{"a", "b"}] = 1
	am[{"b", "a"}] = 2
	am[{"a", "b"}] += 10
	fmt.println(len(am), am[{"a", "b"}], am[{"b", "a"}], [2]string{"a", "a"} in am)

	nm: map[Nested]int
	defer delete(nm)
	for i in 0..<30 {
		nm[Nested{Key{names[i % 5], i32(i % 4), 0}, {names[i % 3], "x"}, IP4{u8(i % 2), 0, 0, 0}}] += i
	}
	t := 0
	for _, v in nm { t += v }
	fmt.println(len(nm), t, nm[Nested{Key{"alpha", 0, 0}, {"alpha", "x"}, IP4{0, 0, 0, 0}}])
}
