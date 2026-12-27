#define _POSIX_C_SOURCE 200809L
#include "fixture.h"
#include <errno.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

Table tables[TABLES] = {
    {"WAREHOUSE", 1, 9, 0, NULL}, {"DISTRICT", DISTRICTS, 11, 0, NULL},
    {"CUSTOMER", DISTRICTS * CUSTOMERS, 21, 0, NULL}, {"ITEM", ITEMS, 5, 0, NULL},
    {"STOCK", ITEMS, 17, 0, NULL}, {"SUPPLIER", 200, 7, 0, NULL},
    {"ORDERS", BASE_ORDERS, 9, NEW_ORDERS, NULL},
    {"ORDER_LINE", BASE_ORDERS * LINES, 10, NEW_ORDERS * LINES, NULL},
    {"HISTORY", BASE_HISTORY, 8, PHASE_SIZE, NULL}
};
Request requests[REQUESTS];

void require(bool ok, const char *message) {
    if (!ok) {
        fprintf(stderr, "reference: %s\n", message);
        exit(EXIT_FAILURE);
    }
}

static FILE *open_file(const char *name, const char *mode) {
    FILE *file = fopen(name, mode);
    require(file != NULL, name);
    return file;
}

// All fixture values, including scaled balances, fit this bound. Reject
// out-of-range values before doing arithmetic or calculating an address.
int bounded(const char *token, int low, int high) {
    require(token && *token, "missing integer");
    char *end;
    errno = 0;
    long number = strtol(token, &end, 10);
    require(!errno && !*end && number >= low && number <= high, "integer outside fixture bounds");
    return (int)number;
}

static char *next(char **cursor, const char *separator) {
    char *token = strtok_r(NULL, separator, cursor);
    require(token != NULL, "truncated fixture record");
    return token;
}

// Keep the input buffers alive even when an update replaces a text field.
static char **source_rows[TABLES];
static void load_tables(FILE *file) {
    for (int id = 0; id < TABLES; ++id) {
        Table *table = &tables[id];
        char *header = NULL, *cursor = NULL;
        size_t capacity = 0;
        require(getline(&header, &capacity, file) > 0, "missing header");
        char *name = strtok_r(header, "\t\n", &cursor);
        require(name && !strcmp(name, table->name), "table order changed");
        bounded(next(&cursor, "\t\n"), table->initial, table->initial);
        bounded(next(&cursor, "\t\n"), table->width, table->width);
        require(!strtok_r(NULL, "\t\n", &cursor), "extra header data");
        free(header);
        table->data = calloc((table->initial + table->extra) * table->width, sizeof(Cell));
        require(table->data != NULL, "table allocation");
        source_rows[id] = calloc(table->initial, sizeof(char *));
        require(source_rows[id] != NULL, "row allocation");
        for (int i = 0; i < table->initial; ++i) {
            char *line = NULL;
            capacity = 0;
            require(getline(&line, &capacity, file) > 0, "missing row");
            char *token = strtok_r(line, "\t\n", &cursor);
            for (int col = 0; col < table->width; ++col) {
                require(token != NULL, "missing cell");
                Cell *cell = &row(id, i)[col];
                if (*token == 's' || !strcmp(token, "x")) {
                    cell->text = token;
                } else {
                    cell->number = bounded(token, -1000000000, 1000000000);
                }
                token = strtok_r(NULL, "\t\n", &cursor);
            }
            require(!token, "extra cell");
            source_rows[id][i] = line;
        }
    }
}

static const char *date_field(char **cursor) {
    char *token = next(cursor, " \n");
    require(strlen(token) == 11 && *token == 's', "date format");
    char *copy = strdup(token);
    require(copy != NULL, "date allocation");
    return copy;
}

static void load_requests(FILE *file) {
    char *line = NULL, *cursor = NULL;
    size_t capacity = 0;
    for (int i = 0; i < REQUESTS; ++i) {
        Request *r = &requests[i];
        require(getline(&line, &capacity, file) > 0, "missing request");
        char *kind = strtok_r(line, " \n", &cursor);
        const char *expected = i < PAYMENT ? "N" : i < STATUS ? "P" :
                               i < DELIVERY ? "S" : i < LEVEL ? "D" : "L";
        require(kind && !strcmp(kind, expected), "unexpected phase");
        r->district = bounded(next(&cursor, " \n"), 1, DISTRICTS);
        if (i < DELIVERY) r->customer = bounded(next(&cursor, " \n"), 1, CUSTOMERS);
        if (i < PAYMENT) {
            r->date = date_field(&cursor);
            for (int j = 0; j < LINES; ++j) {
                r->item[j] = bounded(next(&cursor, " \n"), 1, ITEMS);
                r->quantity[j] = bounded(next(&cursor, " \n"), 1, 10);
                for (int k = 0; k < j; ++k)
                    require(r->item[k] != r->item[j], "duplicate stock key");
            }
        } else if (i < STATUS) {
            r->amount = bounded(next(&cursor, " \n"), 100, 500000);
            r->date = date_field(&cursor);
        } else if (i >= LEVEL) {
            r->threshold = bounded(next(&cursor, " \n"), MIN_STOCK_THRESHOLD, MAX_STOCK_THRESHOLD);
        } else if (i >= DELIVERY) {
            r->carrier = bounded(next(&cursor, " \n"), 1, 10);
            r->date = date_field(&cursor);
        }
        require(!strtok_r(NULL, " \n", &cursor), "extra request field");
    }
    free(line);
}

void load_fixture(void) {
    FILE *data = open_file("initial.tsv", "r");
    FILE *input = open_file("requests", "r");
    load_tables(data);
    load_requests(input);
    require(fgetc(data) == EOF && feof(data) && fgetc(input) == EOF && feof(input), "trailing data");
    fclose(data);
    fclose(input);
}

// Retain typed projected cells until all workers have left the timed region.
enum { MAX_READS = 2 * LINES, MAX_CELLS = 3 + 4 + LINES * 5 };
typedef struct {
    int count, used, rows[MAX_READS], fields[MAX_READS];
    Cell values[MAX_CELLS];
} Results;
static Results results[REQUESTS];

void project(int request, int rows, int fields, const Cell *values) {
    Results *out = &results[request];
    require(out->count < MAX_READS && out->used + fields <= MAX_CELLS, "result overflow");
    out->rows[out->count] = rows;
    out->fields[out->count++] = fields;
    if (fields) memcpy(out->values + out->used, values, fields * sizeof(Cell));
    out->used += fields;
}

static void print_cells(FILE *file, const Cell *cells, int count, bool prepend_tab) {
    for (int i = 0; i < count; ++i) {
        if (i || prepend_tab) fputc('\t', file);
        if (cells[i].text) fputs(cells[i].text, file);
        else fprintf(file, "%" PRId64, cells[i].number);
    }
    fputc('\n', file);
}

void write_results(void) {
    FILE *reads = open_file("reads.actual", "w");
    for (int i = 0; i < REQUESTS; ++i) {
        Results *out = &results[i];
        int offset = 0;
        for (int j = 0; j < out->count; ++j) {
            fprintf(reads, "%d", out->rows[j]);
            print_cells(reads, out->values + offset, out->fields[j], true);
            offset += out->fields[j];
        }
    }
    require(!ferror(reads) && !fclose(reads), "read output");
    FILE *state = open_file("final.actual", "w");
    for (int id = 0; id < TABLES; ++id) {
        Table *table = &tables[id];
        int count = table->initial + table->extra;
        fprintf(state, "%s\t%d\t%d\n", table->name, count, table->width);
        for (int i = 0; i < count; ++i) print_cells(state, row(id, i), table->width, false);
    }
    require(!ferror(state) && !fclose(state), "table output");
}
