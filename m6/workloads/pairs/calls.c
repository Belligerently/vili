/* M6 paired kernel: calls (recursive Fibonacci and a chain of small procedures). */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

uint64_t fib(uint64_t n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }
uint64_t mix(uint64_t a, uint64_t b) { return (a ^ b) * 31 + (a >> 3); }
uint64_t step(uint64_t a, uint64_t i) { return mix(a, i) + mix(i, a >> 1); }

int main(void) {
	uint64_t f = fib(30 + seed_v);
	uint64_t a = seed_v;
	for (uint64_t i = 0; i < 6000000; i++) a = step(a, i);
	printf("%llu %llu\n", (unsigned long long)f, (unsigned long long)a);
	return 0;
}
