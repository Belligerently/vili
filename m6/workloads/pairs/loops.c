/* M6 paired kernel: nested loops and data-dependent branches (Collatz lengths). */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

#define N 1500000ULL

int main(void) {
	uint64_t best = 0, total = 0;
	for (uint64_t n = 1; n < N; n++) {
		uint64_t x = n + seed_v - 1;
		uint64_t steps = 0;
		while (x != 1) {
			if ((x & 1) == 0) x >>= 1; else x = 3 * x + 1;
			steps += 1;
		}
		total += steps;
		if (steps > best) best = steps;
	}
	printf("%llu %llu\n", (unsigned long long)best, (unsigned long long)total);
	return 0;
}
