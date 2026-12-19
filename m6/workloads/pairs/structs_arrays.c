/* M6 paired kernel: an array of structs updated field by field (particles). */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

typedef struct { double px, py, pz, vx, vy, vz; } Particle;
#define P 4096
#define STEPS 600
static Particle ps[P];

int main(void) {
	double s = (double)seed_v;
	for (int i = 0; i < P; i++) {
		double f = (double)i;
		ps[i] = (Particle){f * 0.5, s - f * 0.25, f * 0.125, 1.0, -0.5 * s, 0.25};
	}
	for (int t = 0; t < STEPS; t++) {
		double dt = 0.001 * (double)(t % 7 + 1);
		for (int i = 0; i < P; i++) {
			Particle *p = &ps[i];
			p->vx -= p->px * dt;
			p->vy -= p->py * dt;
			p->vz -= p->pz * dt;
			p->px += p->vx * dt;
			p->py += p->vy * dt;
			p->pz += p->vz * dt;
		}
	}
	double e = 0;
	for (int i = 0; i < P; i++) e += ps[i].px * ps[i].px + ps[i].vy * ps[i].vy + ps[i].pz;
	printf("%.6f\n", e);
	return 0;
}
