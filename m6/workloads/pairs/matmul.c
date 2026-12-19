/* M6 paired kernel: naive f64 matrix multiplication (i-k-j order), 2-D fixed arrays. */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

#define M 240
static double a[M][M], b[M][M], c[M][M];

int main(void) {
	double s = (double)seed_v;
	for (int i = 0; i < M; i++)
		for (int j = 0; j < M; j++) {
			a[i][j] = (double)((i * 7 + j * 3) % 17) * 0.25 + s;
			b[i][j] = (double)((i * 5 + j * 11) % 13) * 0.5 - s;
		}
	for (int r = 0; r < 3; r++) {
		for (int i = 0; i < M; i++) {
			for (int j = 0; j < M; j++) c[i][j] = 0;
			for (int k = 0; k < M; k++) {
				double aik = a[i][k];
				for (int j = 0; j < M; j++) c[i][j] += aik * b[k][j];
			}
		}
		a[r][r] += 1;
	}
	double t = 0;
	for (int i = 0; i < M; i++)
		for (int j = 0; j < M; j++) t += c[i][j] * (double)((i + j) % 3);
	printf("%.3f\n", t);
	return 0;
}
