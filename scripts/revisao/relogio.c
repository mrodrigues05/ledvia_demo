/* Adianta o relógio de UM processo (LD_PRELOAD), para pedir meses de 2027 já fechados.
   A máquina e os outros processos não mudam. Compilado por comparar_presumido.py quando há HOJE. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <sys/time.h>
#include <time.h>

static long salto(void) {
    static long s = -1;
    if (s < 0) s = atol(getenv("RELOGIO_SALTO") ? getenv("RELOGIO_SALTO") : "0");
    return s;
}
int clock_gettime(clockid_t c, struct timespec *t) {
    static int (*real)(clockid_t, struct timespec *);
    if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
    int r = real(c, t);
    if (!r && c == CLOCK_REALTIME) t->tv_sec += salto();
    return r;
}
int gettimeofday(struct timeval *restrict t, void *restrict z) {
    struct timespec x;
    (void)z;
    clock_gettime(CLOCK_REALTIME, &x);
    t->tv_sec = x.tv_sec;
    t->tv_usec = x.tv_nsec / 1000;
    return 0;
}
time_t time(time_t *t) {
    struct timespec x;
    clock_gettime(CLOCK_REALTIME, &x);
    if (t) *t = x.tv_sec;
    return x.tv_sec;
}
