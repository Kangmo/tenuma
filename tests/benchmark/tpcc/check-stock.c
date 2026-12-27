// Count post-write STOCK visits without instrumenting the timed binary.
// Include the real worker so this checks the entire execution interval.
#define _POSIX_C_SOURCE 200809L
#include "fixture.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>

static _Thread_local int barriers_crossed;
static atomic_size_t visits;

static int tracked_wait(pthread_barrier_t *gate) {
    int status = pthread_barrier_wait(gate);
    ++barriers_crossed;
    return status;
}

static Cell *tracked_row(enum TableId id, int index) {
    // Workers cross the start and New Order barriers before Payment.
    if (barriers_crossed >= 2 && id == STOCK)
        atomic_fetch_add_explicit(&visits, 1, memory_order_relaxed);
    return row(id, index);
}

#define row tracked_row
#define pthread_barrier_wait tracked_wait
#define main run_reference
#include "reference.c"
#undef main
#undef pthread_barrier_wait
#undef row

int main(int argc, char **argv) {
    int status = run_reference(argc, argv);
    size_t actual = atomic_load(&visits);
    fprintf(stderr, "post-order stock visits %zu\n", actual);
    require(actual == ITEMS, "indexed stock counts require one post-order pass");
    return status;
}
