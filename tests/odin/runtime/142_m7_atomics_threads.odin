// M7: atomics under contention: 8 threads incrementing shared counters (64-bit seq_cst and 8-bit relaxed), a compare-exchange spinlock guarding a plain counter, a compare-exchange max loop, release/acquire message passing, and core:sync's Mutex and Wait_Group. A non-atomic increment loses updates here, so the totals detect missing atomicity.
package main

import "core:fmt"
import "core:sync"
import "core:thread"
import "base:intrinsics"

THREADS :: 8
ITERS :: 200_000

Shared :: struct {
	counter:  i64,
	counter8: u8,
	lock:     i32,
	plain:    int,
	bits:     u64,
	maxv:     i64,
	nand:     u32,
}

shared: Shared

// A spinlock from compare-exchange: `plain` is only touched under it.
lock :: proc() {
	for {
		if _, ok := intrinsics.atomic_compare_exchange_weak_explicit(&shared.lock, 0, 1, .Acquire, .Relaxed); ok {
			return
		}
		for intrinsics.atomic_load_explicit(&shared.lock, .Relaxed) != 0 {
			intrinsics.cpu_relax()
		}
	}
}
unlock :: proc() { intrinsics.atomic_store_explicit(&shared.lock, 0, .Release) }

worker :: proc(t: ^thread.Thread) {
	id := t.user_index
	for i in 0..<ITERS {
		intrinsics.atomic_add(&shared.counter, 1)
		intrinsics.atomic_add_explicit(&shared.counter8, 1, .Relaxed)
		if i % 4 == 0 {
			lock()
			shared.plain += 1
			unlock()
		}
		if i == id {
			intrinsics.atomic_or(&shared.bits, u64(1) << uint(id))
		}
		// max via a compare-exchange loop
		v := i64(id * ITERS + i)
		cur := intrinsics.atomic_load(&shared.maxv)
		for cur < v {
			old, ok := intrinsics.atomic_compare_exchange_strong(&shared.maxv, cur, v)
			if ok { break }
			cur = old
		}
		intrinsics.atomic_nand(&shared.nand, 0xffff_ffff)
	}
}

// Message passing: data written before a release store is visible after an acquire load.
Msg :: struct { payload: [16]int, ready: bool }
msgs: [64]Msg
received: int

producer :: proc(t: ^thread.Thread) {
	for k in 0..<len(msgs) {
		for j in 0..<16 { msgs[k].payload[j] = k * 100 + j }
		intrinsics.atomic_store_explicit(&msgs[k].ready, true, .Release)
	}
}
consumer :: proc(t: ^thread.Thread) {
	sum := 0
	for k in 0..<len(msgs) {
		for !intrinsics.atomic_load_explicit(&msgs[k].ready, .Acquire) {
			intrinsics.cpu_relax()
		}
		for j in 0..<16 {
			if msgs[k].payload[j] != k * 100 + j { fmt.println("BAD", k, j) }
			sum += msgs[k].payload[j]
		}
	}
	intrinsics.atomic_store(&received, sum)
}

main :: proc() {
	ts: [THREADS]^thread.Thread
	for i in 0..<THREADS {
		ts[i] = thread.create(worker)
		ts[i].user_index = i
		thread.start(ts[i])
	}
	for t in ts { thread.join(t); thread.destroy(t) }
	fmt.println(shared.counter, shared.counter8, shared.plain, shared.bits, shared.maxv, shared.nand)

	c := thread.create(consumer)
	p := thread.create(producer)
	thread.start(c)
	thread.start(p)
	thread.join(p); thread.join(c)
	thread.destroy(p); thread.destroy(c)
	fmt.println(intrinsics.atomic_load(&received))

	// core:sync on top of the intrinsics
	m: sync.Mutex
	wg: sync.Wait_Group
	total := 0
	sync.wait_group_add(&wg, 4)
	Ctx :: struct { m: ^sync.Mutex, wg: ^sync.Wait_Group, total: ^int }
	ctx := Ctx{&m, &wg, &total}
	for _ in 0..<4 {
		thread.create_and_start_with_data(&ctx, proc(d: rawptr) {
			c := (^Ctx)(d)
			for _ in 0..<10000 {
				sync.mutex_lock(c.m)
				c.total^ += 1
				sync.mutex_unlock(c.m)
			}
			sync.wait_group_done(c.wg)
		}, self_cleanup = true)
	}
	sync.wait_group_wait(&wg)
	fmt.println(total)
}
