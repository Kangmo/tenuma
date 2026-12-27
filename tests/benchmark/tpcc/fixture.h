// Fixed schema for the repository's single-warehouse, five-phase fixture.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum {
    DISTRICTS = 10, CUSTOMERS = 300, ITEMS = 1000, LINES = 5,
    ORDERS_PER_DISTRICT = 200, BASE_ORDERS = DISTRICTS * ORDERS_PER_DISTRICT,
    BASE_HISTORY = 1000, NEW_ORDERS = 200, PHASE_SIZE = 100,
    PAYMENT = NEW_ORDERS, STATUS = PAYMENT + PHASE_SIZE,
    DELIVERY = STATUS + PHASE_SIZE, LEVEL = DELIVERY + PHASE_SIZE,
    REQUESTS = LEVEL + PHASE_SIZE, MAX_WORKERS = 16, SCALE = 100,
    MIN_STOCK_THRESHOLD = 20, MAX_STOCK_THRESHOLD = 50
};
typedef struct { int64_t number; const char *text; } Cell;
typedef struct {
    int district, customer, amount, carrier, threshold;
    int item[LINES], quantity[LINES];
    const char *date;
} Request;
typedef struct {
    const char *name;
    int initial, width, extra;
    Cell *data;
} Table;

enum TableId { WAREHOUSE, DISTRICT, CUSTOMER, ITEM, STOCK, SUPPLIER, ORDERS, ORDER_LINE, HISTORY, TABLES };
extern Table tables[TABLES];
extern Request requests[REQUESTS];

static inline Cell *row(enum TableId id, int index) {
    return tables[id].data + index * tables[id].width;
}
static inline Cell integer(int value) { return (Cell){(int64_t)value * SCALE, NULL}; }
static inline Cell string(const char *value) { return (Cell){0, value}; }

void require(bool ok, const char *message);
int bounded(const char *token, int low, int high);
void load_fixture(void);
void write_results(void);
void project(int request, int rows, int fields, const Cell *values);
