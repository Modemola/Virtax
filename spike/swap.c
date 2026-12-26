// Spike: count, or replace in place, a same-length marker in every process's memory and in files or devices.
// usage: swap scan|swap OLD NEW [file-or-device...]
#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>
#define CHUNK (4u << 20)
static char *buf; static const char *old, *new_; static size_t n; static int swap;
static long walk(int fd, unsigned long long at, unsigned long long end) {
  long hits = 0;
  while (at < end) {
    size_t want = end - at < CHUNK ? end - at : CHUNK;
    ssize_t got = pread64(fd, buf, want, at);
    if (got <= 0) { at += 4096; if (got == 0) break; continue; }
    for (char *p = buf; (p = memmem(p, buf + got - p, old, n)); p += n) {
      if (swap && pwrite64(fd, new_, n, at + (p - buf)) != (ssize_t)n) continue;
      hits++;
    }
    if ((size_t)got < n || at + got >= end) break;
    at += got - (n - 1);
  }
  return hits;
}
static int each(void (*f)(int)) {
  DIR *d = opendir("/proc"); struct dirent *e; int c = 0;
  while ((e = readdir(d))) { int p = atoi(e->d_name); if (p > 1 && p != getpid() && p != getppid()) { f(p); c++; } }
  closedir(d); return c;
}
static long mem_hits;
static void stop(int p) { kill(p, SIGSTOP); }
static void cont(int p) { kill(p, SIGCONT); }
static void mem(int p) {
  char path[64], line[512]; snprintf(path, 64, "/proc/%d/maps", p); FILE *m = fopen(path, "r");
  snprintf(path, 64, "/proc/%d/mem", p); int fd = open(path, swap ? O_RDWR : O_RDONLY);
  if (!m || fd < 0) { if (m) fclose(m); if (fd >= 0) close(fd); return; }
  while (fgets(line, 512, m)) {
    unsigned long long a, b; char perm[5];
    if (sscanf(line, "%llx-%llx %4s", &a, &b, perm) == 3 && perm[0] == 'r' && (!swap || perm[1] == 'w')) mem_hits += walk(fd, a, b);
  }
  fclose(m); close(fd);
}
int main(int c, char **v) {
  struct timespec s, e; clock_gettime(CLOCK_MONOTONIC, &s);
  swap = !strcmp(v[1], "swap"); old = v[2]; new_ = v[3]; n = strlen(old); buf = malloc(CHUNK);
  if (strlen(new_) != n) return 2;
  if (swap) each(stop);
  each(mem);
  long files = 0;
  for (int i = 4; i < c; i++) { int fd = open(v[i], swap ? O_RDWR : O_RDONLY); if (fd < 0) { perror(v[i]); continue; }
    long h = walk(fd, 0, lseek64(fd, 0, SEEK_END)); files += h; if (swap) fsync(fd); close(fd); }
  if (swap) each(cont);
  clock_gettime(CLOCK_MONOTONIC, &e);
  printf("%s: process memory %ld, files/devices %ld, %.0f ms\n", v[1], mem_hits, files, (e.tv_sec - s.tv_sec) * 1e3 + (e.tv_nsec - s.tv_nsec) / 1e6);
}
