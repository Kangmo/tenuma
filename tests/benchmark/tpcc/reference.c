// Direct C implementation of the five operations in src/bin/tpcc.rs.
// Threads share one database. No SQL, persistence or transaction manager.
#define _POSIX_C_SOURCE 200809L
#include "fixture.h"
#include <inttypes.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

enum { TOTAL_ORDERS = BASE_ORDERS + NEW_ORDERS, MAX_ORDER_ID = ORDERS_PER_DISTRICT + NEW_ORDERS };
static bool indexed;
static int workers;
static pthread_barrier_t gate;
// One writer per slot. The payment barrier publishes these subtotals.
static int64_t warehouse_payments[MAX_WORKERS];
static int latest[DISTRICTS][CUSTOMERS], pending[DISTRICTS][MAX_ORDER_ID];
static int head[DISTRICTS], tail[DISTRICTS];

static int whole(Cell value) {
    require(!value.text && value.number % SCALE == 0, "integer key required");
    return (int)(value.number / SCALE);
}

static void add_order(int position) {
    Cell *order = row(ORDERS, position);
    int district = whole(order[1]) - 1, customer = whole(order[3]) - 1;
    require(district >= 0 && district < DISTRICTS && customer >= 0 && customer < CUSTOMERS,
            "invalid order key");
    latest[district][customer] = position + 1;
    if (order[5].text && !strcmp(order[5].text, "x")) {
        require(tail[district] < MAX_ORDER_ID, "district order capacity");
        pending[district][tail[district]++] = position;
    }
}

static void validate_layout(void) {
    for (int d = 0; d < DISTRICTS; ++d) {
        require(whole(row(DISTRICT, d)[0]) == d + 1 &&
                whole(row(DISTRICT, d)[10]) == ORDERS_PER_DISTRICT + 1, "district layout");
        for (int c = 0; c < CUSTOMERS; ++c) {
            Cell *customer = row(CUSTOMER, d * CUSTOMERS + c);
            require(whole(customer[0]) == c + 1 && whole(customer[1]) == d + 1, "customer layout");
        }
    }
    for (int i = 0; i < ITEMS; ++i)
        require(whole(row(ITEM, i)[0]) == i + 1 && whole(row(STOCK, i)[0]) == i + 1 &&
                whole(row(STOCK, i)[1]) == 1, "item layout");
    for (int i = 0; i < BASE_ORDERS; ++i) {
        Cell *order = row(ORDERS, i);
        require(whole(order[0]) == i % ORDERS_PER_DISTRICT + 1 &&
                whole(order[1]) == i / ORDERS_PER_DISTRICT + 1 &&
                whole(order[3]) >= 1 && whole(order[3]) <= CUSTOMERS, "order layout");
        for (int j = 0; j < LINES; ++j) {
            Cell *line = row(ORDER_LINE, i * LINES + j);
            require(whole(line[0]) == whole(order[0]) && whole(line[1]) == whole(order[1]) &&
                    whole(line[3]) == j + 1, "order line layout");
        }
    }
}

static Cell *lookup(enum TableId id, int key, int district) {
    if (indexed) return row(id, (id == CUSTOMER ? (district - 1) * CUSTOMERS : 0) + key - 1);
    for (int i = 0; i < tables[id].initial; ++i) {
        Cell *candidate = row(id, i);
        if (candidate[0].number == integer(key).number &&
            (id != CUSTOMER || candidate[1].number == integer(district).number)) return candidate;
    }
    require(false, "missing point key");
    return NULL;
}

static void new_order(int i) {
    Request *r = &requests[i];
    Cell *district = lookup(DISTRICT, r->district, 0);
    Cell id = district[10], d = district[0], one = integer(1);
    Cell *stock[LINES], prices[LINES];
    for (int j = 0; j < LINES; ++j) {
        stock[j] = lookup(STOCK, r->item[j], 0);
        prices[j] = lookup(ITEM, r->item[j], 0)[3];
        project(i, 1, 1, &stock[j][2]);
        project(i, 1, 1, &prices[j]);
        require(whole(stock[j][2]) >= r->quantity[j], "short stock");
    }
    int position = BASE_ORDERS + i;
    Cell order[] = {id, d, one, integer(r->customer), string(r->date), string("x"),
                    integer(LINES), one, string("sO")};
    memcpy(row(ORDERS, position), order, sizeof(order));
    if (indexed) add_order(position);
    for (int j = 0; j < LINES; ++j) {
        Cell quantity = integer(r->quantity[j]);
        Cell amount = {prices[j].number * r->quantity[j], NULL};
        Cell line[] = {id, d, one, integer(j + 1), integer(r->item[j]), one, quantity,
                       amount, string("x"), string("snew order line")};
        memcpy(row(ORDER_LINE, position * LINES + j), line, sizeof(line));
        stock[j][2].number -= quantity.number;
        stock[j][13].number += quantity.number;
        stock[j][14].number += SCALE;
    }
    district[10].number += SCALE;
}

static void payment(int i) {
    Request *r = &requests[i];
    Cell *customer = lookup(CUSTOMER, r->customer, r->district);
    customer[16].number -= r->amount;
    customer[17].number += r->amount;
    customer[18].number += SCALE;
    lookup(DISTRICT, r->district, 0)[9].number += r->amount;
    Cell d = integer(r->district), one = integer(1);
    Cell history[] = {integer(r->customer), d, one, d, one, string(r->date),
                      {r->amount, NULL}, string("sPayment received")};
    memcpy(row(HISTORY, BASE_HISTORY + i - PAYMENT), history, sizeof(history));
}

// Initial and appended orders are ascending within each district. Inspect
// the immutable district key before reading any mutable carrier field.
static int find_order(Request *r, bool delivery) {
    int d = r->district - 1;
    if (indexed) {
        if (!delivery) return latest[d][r->customer - 1] - 1;
        return head[d] < tail[d] ? pending[d][head[d]++] : -1;
    }
    for (int i = 0; i < TOTAL_ORDERS; ++i) {
        int position = delivery ? i : TOTAL_ORDERS - 1 - i;
        Cell *order = row(ORDERS, position);
        if (whole(order[1]) != r->district) continue;
        if (delivery ? (order[5].text && !strcmp(order[5].text, "x"))
                     : whole(order[3]) == r->customer) return position;
    }
    return -1;
}

static Cell *first_line(int position) {
    if (indexed) return row(ORDER_LINE, position * LINES);
    Cell *order = row(ORDERS, position);
    for (int i = 0; i < TOTAL_ORDERS * LINES; ++i) {
        Cell *line = row(ORDER_LINE, i);
        if (line[0].number == order[0].number && line[1].number == order[1].number) return line;
    }
    require(false, "no order lines");
    return NULL;
}

static void order_status(int i) {
    Request *r = &requests[i];
    Cell *c = lookup(CUSTOMER, r->customer, r->district);
    project(i, 1, 3, (Cell[]){c[3], c[5], c[16]});
    int position = find_order(r, false);
    if (position < 0) {
        project(i, 0, 0, NULL);
        return;
    }
    Cell *order = row(ORDERS, position);
    project(i, 1, 4, (Cell[]){order[0], order[4], order[5], order[6]});
    Cell *lines = first_line(position);
    enum { FIELDS = 5 };
    Cell projected[LINES * FIELDS];
    for (int j = 0; j < LINES; ++j)
        memcpy(projected + j * FIELDS, lines + j * tables[ORDER_LINE].width + 3, FIELDS * sizeof(Cell));
    project(i, LINES, LINES * FIELDS, projected);
}

static void delivery(int i) {
    Request *r = &requests[i];
    int position = find_order(r, true);
    require(position >= 0, "empty delivery queue");
    Cell *order = row(ORDERS, position);
    project(i, 1, 2, (Cell[]){order[0], order[3]});
    order[5] = integer(r->carrier);
    order[8] = string("sD");
    Cell *lines = first_line(position);
    for (int j = 0; j < LINES; ++j) lines[j * tables[ORDER_LINE].width + 8] = string(r->date);
    lookup(CUSTOMER, whole(order[3]), r->district)[19].number += SCALE;
}

// Each quantity first contributes at the smallest allowed threshold
// strictly above it. Keep fractional cells in hundredths until bounded.
static int stock_below[MAX_STOCK_THRESHOLD + 1];

static void index_stock_quantities(void) {
    for (int item = 0; item < ITEMS; ++item) {
        int64_t quantity = row(STOCK, item)[2].number;
        if (quantity >= integer(MAX_STOCK_THRESHOLD).number) continue;
        int first = quantity < integer(MIN_STOCK_THRESHOLD).number
                        ? MIN_STOCK_THRESHOLD
                        : (int)(quantity / SCALE) + 1;
        ++stock_below[first];
    }
    for (int limit = MIN_STOCK_THRESHOLD + 1; limit <= MAX_STOCK_THRESHOLD; ++limit)
        stock_below[limit] += stock_below[limit - 1];
}

static void stock_level(int i) {
    Request *r = &requests[i];
    project(i, 1, 1, lookup(DISTRICT, r->district, 0));
    int low;
    if (indexed) {
        low = stock_below[r->threshold];
    } else {
        low = 0;
        for (int j = 0; j < ITEMS; ++j)
            low += row(STOCK, j)[2].number < integer(r->threshold).number;
    }
    project(i, 1, 1, (Cell[]){integer(low)});
}

// The numbered append positions preserve table order. An acquire waits for
// the immediately preceding writer on each key, always an earlier request.
static int predecessor[NEW_ORDERS][LINES + 1];
static atomic_bool completed[NEW_ORDERS + 1];

static void schedule(void) {
    int district[DISTRICTS + 1] = {0}, stock[ITEMS + 1] = {0};
    for (int i = 0; i < NEW_ORDERS; ++i) {
        Request *r = &requests[i];
        predecessor[i][0] = district[r->district];
        district[r->district] = i + 1;
        for (int j = 0; j < LINES; ++j) {
            int item = r->item[j];
            predecessor[i][j + 1] = stock[item];
            stock[item] = i + 1;
        }
    }
    atomic_store(&completed[0], true);
}

static void *execute(void *argument) {
    int worker = *(int *)argument;
    pthread_barrier_wait(&gate);
    for (int i = worker; i < PAYMENT; i += workers) {
        for (int j = 0; j <= LINES; ++j)
            while (!atomic_load_explicit(&completed[predecessor[i][j]], memory_order_acquire))
                sched_yield();
        new_order(i);
        atomic_store_explicit(&completed[i + 1], true, memory_order_release);
    }
    pthread_barrier_wait(&gate);
    // New Order was the last stock writer. Build once inside the timed
    // execution interval. The Payment barrier publishes the counts.
    if (indexed && worker == 0) index_stock_quantities();
    int64_t subtotal = 0;
    for (int i = PAYMENT; i < STATUS; ++i) {
        if (requests[i].district % workers != worker) continue;
        payment(i);
        subtotal += requests[i].amount;
    }
    warehouse_payments[worker] = subtotal;
    pthread_barrier_wait(&gate);
    // No subsequent request reads W_YTD. Finish the reduction before
    // the status barrier, inside both execution intervals.
    if (worker == 0) {
        for (int i = 0; i < workers; ++i)
            row(WAREHOUSE, 0)[8].number += warehouse_payments[i];
    }
    for (int i = STATUS + worker; i < DELIVERY; i += workers) order_status(i);
    pthread_barrier_wait(&gate);
    for (int i = DELIVERY; i < LEVEL; ++i)
        if (requests[i].district % workers == worker) delivery(i);
    pthread_barrier_wait(&gate);
    for (int i = LEVEL + worker; i < REQUESTS; i += workers) stock_level(i);
    pthread_barrier_wait(&gate);
    return NULL;
}

static int64_t now_ns(void) {
    struct timespec now;
    require(!clock_gettime(CLOCK_MONOTONIC, &now), "clock");
    return now.tv_sec * INT64_C(1000000000) + now.tv_nsec;
}

int main(int argc, char **argv) {
    require(argc == 3, "usage: reference scan|indexed workers");
    indexed = !strcmp(argv[1], "indexed");
    require(indexed || !strcmp(argv[1], "scan"), "invalid method");
    workers = bounded(argv[2], 1, MAX_WORKERS);
    load_fixture();
    validate_layout();
    int64_t start = now_ns();
    schedule();
    if (indexed)
        for (int i = 0; i < BASE_ORDERS; ++i) add_order(i);
    int64_t prepare = now_ns() - start;
    pthread_t threads[MAX_WORKERS];
    int ids[MAX_WORKERS];
    // Match Batch::execute from worker launch through join. Retain
    // the original barrier-to-barrier interval as a separate diagnostic.
    int64_t launch = now_ns();
    require(!pthread_barrier_init(&gate, NULL, workers + 1), "barrier");
    for (int i = 0; i < workers; ++i) {
        ids[i] = i;
        require(!pthread_create(&threads[i], NULL, execute, &ids[i]), "pthread_create");
    }
    start = now_ns();
    pthread_barrier_wait(&gate); // start
    for (int phase = 0; phase < 5; ++phase) pthread_barrier_wait(&gate);
    int64_t loop = now_ns() - start;
    for (int i = 0; i < workers; ++i) require(!pthread_join(threads[i], NULL), "pthread_join");
    pthread_barrier_destroy(&gate);
    int64_t elapsed = now_ns() - launch;
    write_results();
    printf("c-%s-%d prepare_ns=%" PRId64 " elapsed_ns=%" PRId64 " ops_s=%.2f loop_ns=%" PRId64 "\n",
           argv[1], workers, prepare, elapsed, REQUESTS * 1e9 / elapsed, loop);
    return 0;
}
