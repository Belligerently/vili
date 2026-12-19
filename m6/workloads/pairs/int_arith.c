/* M6 paired kernel: 64-bit integer arithmetic (xorshift, multiply, wrapping add). */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

#define N 40000000ULL

int main(void) {
	uint64_t x = seed_v * 88172645463325252ULL;
	uint64_t acc = 0;
	for (uint64_t i = 0; i < N; i++) {
		x ^= x << 13;
		x ^= x >> 7;
		x ^= x << 17;
		acc += ((x * 0x9E3779B97F4A7C15ULL) ^ (acc >> 29)) + i;
	}
	printf("%llu\n", (unsigned long long)acc);
	return 0;
}
