/* M6 paired kernel: hand-written quicksort (Lomuto partition, insertion sort below 16)
   of LCG-generated u64 values; no library code. */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

#define N 1000000
static uint64_t data[N];

static void insertion(uint64_t *a, int64_t n) {
	for (int64_t i = 1; i < n; i++) {
		uint64_t v = a[i];
		int64_t j = i;
		while (j > 0 && a[j - 1] > v) { a[j] = a[j - 1]; j -= 1; }
		a[j] = v;
	}
}

static void quick(uint64_t *a, int64_t n) {
	if (n < 16) { insertion(a, n); return; }
	int64_t m = n / 2;
	uint64_t t = a[m]; a[m] = a[n - 1]; a[n - 1] = t;
	uint64_t pivot = a[n - 1];
	int64_t k = 0;
	for (int64_t i = 0; i < n - 1; i++) {
		if (a[i] < pivot) { t = a[i]; a[i] = a[k]; a[k] = t; k += 1; }
	}
	t = a[k]; a[k] = a[n - 1]; a[n - 1] = t;
	quick(a, k);
	quick(a + k + 1, n - k - 1);
}

int main(void) {
	uint64_t x = seed_v * 12345;
	for (int i = 0; i < N; i++) {
		x = x * 6364136223846793005ULL + 1442695040888963407ULL;
		data[i] = x >> 16;
	}
	quick(data, N);
	uint64_t h = 0;
	for (int i = 0; i < N; i++) h = h * 31 + data[i];
	printf("%llu %llu %llu\n", (unsigned long long)data[0], (unsigned long long)data[N - 1], (unsigned long long)h);
	return 0;
}
