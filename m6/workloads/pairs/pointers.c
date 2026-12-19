/* M6 paired kernel: pointer chasing through a linked list laid out in a shuffled order. */
#include <stdio.h>
#include <stdint.h>

/* Exported, so no compiler can assume its value (no constant folding of the inputs). */
uint64_t seed_v = 1;

typedef struct Node { struct Node *next; uint64_t value; } Node;
#define N 200000
#define ROUNDS 40
static Node nodes[N];
static int64_t order[N];

int main(void) {
	for (int64_t i = 0; i < N; i++) order[i] = i;
	uint64_t x = seed_v * 7;
	for (int64_t i = N - 1; i > 0; i--) {
		x = x * 6364136223846793005ULL + 1442695040888963407ULL;
		int64_t j = (int64_t)((x >> 33) % (uint64_t)(i + 1));
		int64_t t = order[i]; order[i] = order[j]; order[j] = t;
	}
	for (int64_t i = 0; i < N - 1; i++) {
		nodes[order[i]].next = &nodes[order[i + 1]];
		nodes[order[i]].value = (uint64_t)i * 3 + 1;
	}
	nodes[order[N - 1]].next = 0;
	nodes[order[N - 1]].value = 5;
	uint64_t sum = 0;
	for (int r = 0; r < ROUNDS; r++)
		for (Node *p = &nodes[order[0]]; p; p = p->next) sum += p->value ^ (uint64_t)r;
	printf("%llu\n", (unsigned long long)sum);
	return 0;
}
