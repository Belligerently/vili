// M6 paired kernel: an array of structs updated field by field (particles).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg a: ..any) -> i32 ---
}

// Exported, so no compiler can assume its value (no constant folding of the inputs).
@(export) seed_v: u64 = 1

Particle :: struct {
	px, py, pz: f64,
	vx, vy, vz: f64,
}

P :: 4096
STEPS :: 600

ps: [P]Particle

main :: proc() {
	s := f64(seed_v)
	for i in 0 ..< P {
		f := f64(i)
		ps[i] = Particle{f * 0.5, s - f * 0.25, f * 0.125, 1.0, -0.5 * s, 0.25}
	}
	for t in 0 ..< STEPS {
		dt := 0.001 * f64(t % 7 + 1)
		for i in 0 ..< P {
			p := &ps[i]
			p.vx -= p.px * dt
			p.vy -= p.py * dt
			p.vz -= p.pz * dt
			p.px += p.vx * dt
			p.py += p.vy * dt
			p.pz += p.vz * dt
		}
	}
	e: f64 = 0
	for i in 0 ..< P {
		e += ps[i].px * ps[i].px + ps[i].vy * ps[i].vy + ps[i].pz
	}
	printf("%.6f\n", e)
}
