/* M6 paired kernel: aggregate-heavy code: small structs passed and returned by value
   (24-byte vectors, a 72-byte matrix), copied and composed in a loop. */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

typedef struct { double x, y, z; } Vec3;
typedef struct { Vec3 r0, r1, r2; } Mat3;

Vec3 add(Vec3 a, Vec3 b) { return (Vec3){a.x + b.x, a.y + b.y, a.z + b.z}; }
Vec3 scale(Vec3 a, double s) { return (Vec3){a.x * s, a.y * s, a.z * s}; }
double dot(Vec3 a, Vec3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
Vec3 mul(Mat3 m, Vec3 v) { return (Vec3){dot(m.r0, v), dot(m.r1, v), dot(m.r2, v)}; }
Mat3 rot(Mat3 m) { return (Mat3){m.r1, m.r2, scale(m.r0, 0.999)}; }

#define N 2000000

int main(void) {
	double s = (double)seed_v;
	Mat3 m = {{0.3, 0.1, 0.0}, {-0.1, 0.3, 0.1}, {0.0, -0.1, 0.3}};
	Vec3 v = {s, 2 * s, 0.5};
	Vec3 acc = {0, 0, 0};
	for (int64_t i = 0; i < N; i++) {
		Vec3 w = mul(m, v);
		v = add(add(w, scale(v, 0.3)), (Vec3){1, 0.5, 0.25});
		acc = add(acc, v);
		if (i % 1024 == 0) m = rot(m);
	}
	printf("%.6f %.6f %.6f\n", acc.x, acc.y, acc.z);
	return 0;
}
