// M7: intrinsics.read_cycle_counter (mrs CNTVCT_EL0) and read_cycle_counter_frequency (CNTFRQ_EL0),
// and core:time's stopwatch and tsc frequency over them. Prints no machine-specific value.
package main

import "core:fmt"
import "core:time"
import "base:intrinsics"

main :: proc() {
	a := intrinsics.read_cycle_counter()
	s := 0
	for i in 0..<100000 { s += i ~ (s >> 3) }
	b := intrinsics.read_cycle_counter()
	f := intrinsics.read_cycle_counter_frequency()
	fmt.println(type_of(a) == i64, type_of(f) == i64, a > 0, b > a, b - a < f, f > 0, s != 0)
	tsc, ok := time.tsc_frequency()
	fmt.println(u64(f) == tsc, ok)
	sw: time.Stopwatch
	time.stopwatch_start(&sw)
	time.sleep(2 * time.Millisecond)
	time.stopwatch_stop(&sw)
	d := time.stopwatch_duration(sw)
	fmt.println(d >= 2 * time.Millisecond, d < time.Second, time.now()._nsec > 0)
}
