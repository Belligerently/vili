// Calls the Odin procedures through the C ABI and prints what it receives.
#include <stdint.h>
#include <stdio.h>

uint8_t add_u8(uint8_t a, uint8_t b);
uint16_t add_u16(uint16_t a, uint16_t b);
int8_t neg_i8(int8_t a);

// noinline + volatile operands: the results are used as 32-bit values, as C allows.
__attribute__((noinline)) static uint32_t widen_u8(uint8_t a, uint8_t b) { return add_u8(a, b); }
__attribute__((noinline)) static uint32_t widen_u16(uint16_t a, uint16_t b) { return add_u16(a, b); }
__attribute__((noinline)) static int32_t widen_i8(int8_t a) { return neg_i8(a); }

int32_t run_checks(void) {
	volatile uint8_t x = 200, y = 100;
	volatile uint16_t p = 60000, q = 10000;
	volatile int8_t m = -128;
	uint32_t r1 = widen_u8(x, y);
	uint32_t r2 = widen_u16(p, q);
	int32_t r3 = widen_i8(m);
	printf("add_u8(200, 100)     = %u (expected 44)\n", r1);
	printf("add_u16(60000, 10000) = %u (expected 4464)\n", r2);
	printf("neg_i8(-128)          = %d (expected -128)\n", r3);
	return 0;
}
