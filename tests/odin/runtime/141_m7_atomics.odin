// M7: every atomic intrinsic on every lock-free scalar kind (8- to 64-bit integers, endian integers, bool, enum, bit_set, f32/f64 compared by bits, pointers) with each ordering form; the explicit orderings select ldar/stlr and the LSE acquire/release variants.
package main

import "core:fmt"
import "base:intrinsics"

E :: enum u16 { A = 1, B = 2, C = 40000 }
BS :: bit_set[0..<12; u16]
Node :: struct { pad: u8, n: i32, next: ^Node }

ops :: proc($T: typeid, a, b: T) {
	x := a
	fmt.println("load", intrinsics.atomic_load(&x), intrinsics.atomic_load_explicit(&x, .Relaxed), intrinsics.atomic_load_explicit(&x, .Acquire))
	intrinsics.atomic_store(&x, b)
	intrinsics.atomic_store_explicit(&x, a, .Release)
	intrinsics.atomic_store_explicit(&x, a, .Relaxed)
	fmt.println("add", intrinsics.atomic_add(&x, b), x, intrinsics.atomic_add_explicit(&x, b, .Acq_Rel), x)
	fmt.println("sub", intrinsics.atomic_sub(&x, b), x, intrinsics.atomic_sub_explicit(&x, a, .Relaxed), x)
	x = a
	fmt.println("and", intrinsics.atomic_and(&x, b), x, intrinsics.atomic_and_explicit(&x, 0, .Release), x)
	x = a
	fmt.println("nand", intrinsics.atomic_nand(&x, b), x, intrinsics.atomic_nand_explicit(&x, a, .Acquire), x)
	x = a
	fmt.println("or", intrinsics.atomic_or(&x, b), x, intrinsics.atomic_or_explicit(&x, a, .Seq_Cst), x)
	x = a
	fmt.println("xor", intrinsics.atomic_xor(&x, b), x, intrinsics.atomic_xor_explicit(&x, b, .Consume), x)
	x = a
	fmt.println("xchg", intrinsics.atomic_exchange(&x, b), x, intrinsics.atomic_exchange_explicit(&x, a, .Relaxed), x)
	x = a
	v, ok := intrinsics.atomic_compare_exchange_strong(&x, b, a)
	fmt.println("cas1", v, ok, x)
	v, ok = intrinsics.atomic_compare_exchange_strong(&x, a, b)
	fmt.println("cas2", v, ok, x)
	v, ok = intrinsics.atomic_compare_exchange_weak_explicit(&x, b, a, .Acquire, .Relaxed)
	fmt.println("cas3", v, ok, x)
	w := intrinsics.atomic_compare_exchange_strong_explicit(&x, b, b, .Seq_Cst, .Seq_Cst)
	fmt.println("cas4", w, x)
}

main :: proc() {
	ops(u8, 200, 77)
	ops(i8, -100, 99)
	ops(u16, 65000, 1234)
	ops(i16, -32000, 31000)
	ops(u32, 4000000000, 123456789)
	ops(i32, -2000000000, 1999999999)
	ops(u64, 0xffff_ffff_0000_0001, 0x1234_5678_9abc_def0)
	ops(i64, min(i64) + 5, max(i64) - 7)
	ops(int, -1, 3)
	ops(uintptr, 16, 8)
	ops(u32le, 0xdead_beef, 0x1)

	b := true
	fmt.println(intrinsics.atomic_exchange(&b, false), b, intrinsics.atomic_or(&b, true), b)
	e := E.B
	fmt.println(intrinsics.atomic_add(&e, E.A), e, intrinsics.atomic_exchange(&e, E.C), e)
	bs := BS{1, 3}
	fmt.println(intrinsics.atomic_or(&bs, BS{5}), bs, intrinsics.atomic_and(&bs, BS{3, 5}), bs)

	f := f32(1.5)
	fmt.println(intrinsics.atomic_load(&f), intrinsics.atomic_exchange(&f, 2.25), f)
	fv, fok := intrinsics.atomic_compare_exchange_strong(&f, 2.25, -0.0)
	fmt.println(fv, fok, f)
	fv, fok = intrinsics.atomic_compare_exchange_strong(&f, 0.0, 1)
	fmt.println(fv, fok, f)
	d := f64(1e300)
	intrinsics.atomic_store(&d, 3.5)
	fmt.println(intrinsics.atomic_load(&d), intrinsics.atomic_exchange_explicit(&d, 7, .Acq_Rel), d)

	n1 := Node{n = 1}
	n2 := Node{n = 2}
	head: ^Node
	intrinsics.atomic_store(&head, &n1)
	old := intrinsics.atomic_exchange(&head, &n2)
	fmt.println(old.n, head.n)
	pv, pok := intrinsics.atomic_compare_exchange_strong(&head, &n1, nil)
	fmt.println(pv.n, pok)
	pv, pok = intrinsics.atomic_compare_exchange_strong(&head, &n2, nil)
	fmt.println(pv.n, pok, head == nil)
	fmt.println(intrinsics.atomic_add(&n1.n, 41), intrinsics.atomic_load(&n1.n))

	arr: [4]u64
	for i in 0..<4 { intrinsics.atomic_add(&arr[i], u64(i) * 3) }
	intrinsics.atomic_thread_fence(.Seq_Cst)
	intrinsics.atomic_thread_fence(.Acquire)
	intrinsics.atomic_thread_fence(.Release)
	intrinsics.atomic_thread_fence(.Acq_Rel)
	intrinsics.atomic_signal_fence(.Seq_Cst)
	fmt.println(arr)
	hp := new(i64)
	defer free(hp)
	for _ in 0..<1000 { intrinsics.atomic_add_explicit(hp, 3, .Relaxed) }
	fmt.println(hp^)
}
