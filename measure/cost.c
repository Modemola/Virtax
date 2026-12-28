/* What leaving a machine costs, and the first touch of a page after a point was taken.
   cost: the price of one cpuid, which always leaves the machine. cost touch: fills memory, waits for /go, then times it. */
#include <cpuid.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e6 + t.tv_nsec / 1e3; }
int main(int argc, char **argv) {
    unsigned a, b, c, d; double t = now();
    for (int i = 0; i < 20000; i++) __cpuid(0, a, b, c, d);
    printf("leaving the machine: %.2f us\n", (now() - t) / 20000);
    if (argc < 2) return 0;
    size_t pages = 25600, size = pages * 4096;
    volatile char *m = mmap(0, 2 * size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    memset((void *)m, 1, 2 * size);
    t = now(); for (size_t i = 0; i < pages; i++) m[i * 4096] = 2;
    printf("a write to a page, before a point: %.2f us\n", (now() - t) / pages); fflush(stdout);
    while (access("/go", F_OK)) usleep(20000);
    t = now(); for (size_t i = 0; i < pages; i++) m[i * 4096] = 3;
    printf("the first write to a page after it: %.2f us\n", (now() - t) / pages);
    t = now(); long s = 0; for (size_t i = pages; i < 2 * pages; i++) s += m[i * 4096];
    printf("the first read of a page after it: %.2f us (%ld)\n", (now() - t) / pages, s);
}
