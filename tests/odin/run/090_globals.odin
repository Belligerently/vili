// Tests package-level globals with and without initializers, of every scalar type, mutated from several procedures.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

g_count: int
g_total: i64 = 1000
g_flag: bool
g_byte: u8 = 0xF0
g_small: i8 = -1
g_half: u16 = 32768
g_word: i32 = -123
g_uword: u32 = 0xDEAD_BEEF
g_big: u64 = 1 << 63
g_ratio: f64 = 0.5
g_scale: f32 = 1.5
g_uninit_f: f64
g_uninit_i16: i16
g_rune: rune = 'g'
LIMIT :: 5
g_limit: int = LIMIT * 2

increment :: proc() {
	g_count += 1
	g_total += i64(g_count) * 10
}

toggle :: proc() -> bool {
	g_flag = !g_flag
	return g_flag
}

scale_all :: proc(k: f64) {
	g_ratio *= k
	g_scale *= f32(k)
	g_uninit_f += k
}

wrap_small :: proc() {
	g_small -= 1
	g_byte += 0x11
	g_half += 0x8000
	g_uninit_i16 -= 1
}

print_state :: proc(stage: i32) {
	printf("stage %d: count=%lld total=%lld flag=%d byte=%u small=%d half=%u word=%d uword=%x big=%llu ratio=%f scale=%f f=%f i16=%d rune=%c limit=%lld\n",
		stage, g_count, g_total, g_flag, g_byte, g_small, g_half, g_word, g_uword, g_big, g_ratio, g_scale, g_uninit_f, g_uninit_i16, g_rune, g_limit)
}

main :: proc() {
	print_state(0)
	for i := 0; i < g_limit; i += 1 {
		increment()
	}
	t1 := toggle()
	t2 := toggle()
	t3 := toggle()
	printf("toggles: %d %d %d\n", t1, t2, t3)
	scale_all(2)
	scale_all(-0.25)
	for i := 0; i < 3; i += 1 { wrap_small() }
	g_word = g_word * g_word
	g_uword >>= 4
	g_big += g_big
	g_rune += 1
	print_state(1)
	// locals shadow globals
	g_count := 99
	printf("shadow local=%lld\n", g_count)
	increment()
	print_state(2)
}
