/* M6 paired kernel: f64 arithmetic (polynomial evaluation, division, Newton steps). */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

#define N 8000000

int main(void) {
	double s = (double)seed_v;
	double acc = 0;
	for (int64_t i = 0; i < N; i++) {
		double x = (double)i * 1e-6 + s;
		double p = ((((0.5 * x - 1.25) * x + 2.0) * x - 0.75) * x + 3.0);
		double r = p * 0.5 + 0.5;
		r = 0.5 * (r + p / r);
		r = 0.5 * (r + p / r);
		acc += r / (1.0 + x * x);
	}
	printf("%.6f\n", acc);
	return 0;
}
