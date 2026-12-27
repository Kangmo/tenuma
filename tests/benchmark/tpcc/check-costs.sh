#!/usr/bin/env bash
# Run against the combined output of costs.sh.
set -euo pipefail
awk '
/^CASE / { mode = $2 }
/^COST / {
    delete field
    for (i = 2; i <= NF; ++i) {
        split($i, pair, "=")
        field[pair[1]] = pair[2]
    }
    phase = field["phase"]
    key = mode SUBSEP phase SUBSEP (mode == "rows" ? field["size"] : "batch")
    if (field["ns"] <= 0 || field["reps"] < 1) exit 1
    if (field["meter"] == "on") {
        if (phase == "control" && field["alloc"] == 2 && field["realloc"] == 1 &&
            field["free"] == 2 && field["bytes"] == 56) control++
        if ("alloc" in field && "realloc" in field && "free" in field && "bytes" in field)
            seen[key]++
    } else if (field["cpu_us"] > 0) timed[key]++
}
/^CALLS / {
    split($3, size, "=")
    calls[mode, $2, mode == "rows" ? size[2] : "batch"]++
}
function require_sample(mode, phase, size, key) {
    key = mode SUBSEP phase SUBSEP size
    if (seen[key] != 1 || !timed[key] || calls[key] != 1) {
        print "incomplete measurements for", mode, phase, size
        exit 1
    }
}
END {
    if (control != 1) { print "allocator control missing or incorrect"; exit 1 }
    split("parse bind execute", batch)
    for (i in batch) {
        require_sample("batch-1",batch[i],"batch")
        require_sample("batch-4",batch[i],"batch")
    }
    split("count project text single_text format prepared_project prepared_reuse materialize prepared_first prepared_points prepared_update prepared_dense prepared_groups prepared_replies update_none update_all update_one update_key", rows)
    for (i in rows)
        for (n=64; n<=1024; n*=4) require_sample("rows",rows[i],n)
}' "${1:?expected profile log}"

# A fixed-width one-column response must never allocate a buffer per row.
awk '
/^COST phase=format .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] != values["reps"] || values["realloc"] > values["reps"]) {
        print "excess result buffers", $0
        exit 1
    }
}' "${1:?expected profile log}"

# Updating payloads with an unchanged numeric key must not construct two
# extra key vectors per row. Allow fixed statement and lookup overhead.
awk '
/^COST phase=update_(all|key) .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    size = values["size"]
    requests = values["alloc"]/values["reps"]
    if (values["phase"] == "update_all") base[size] = requests
    else if (requests > base[size] + 8) {
        print "per-row key allocation", $0
        exit 1
    }
}' "${1:?expected profile log}"

# The two seeded traces have 100 ordered delivery filters and 200 typed
# assignments. The signed INSERT probe also completes binding before the
# execution marker. No executable pages may be published in either run.
awk '
/^CALLS (bind|execute|prepared_replies) / {
    published = 0
    for (i=3; i<=NF; ++i) {
        split($i, field, "=")
        if (field[1] == "publish") published = field[2]
    }
    if (($2 != "bind" && published != 0) || ($2 == "bind" && (published < 1 || published > 64))) {
        print "unexpected native publication", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# Prepared queries use borrowed slices. Allow the first worker
# scratch and normal statement bookkeeping, independent of matched rows.
awk '
/^COST phase=prepared_(project|reuse|first) .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] > 4 * values["reps"] || values["realloc"] > 2 * values["reps"]) {
        print "per-row allocation in prepared projection", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# Prepared numeric updates of a row containing unassigned text may grow
# a staging buffer and undo log geometrically. No allocation per row.
awk '
/^COST phase=prepared_update .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] > 4 * values["reps"] || values["realloc"] > 4 * values["reps"]) {
        print "per-row allocation in prepared update", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# Cold prepared point counts may allocate worker storage and bounded
# index buffers, never one allocation per distinct exact integer key.
awk '
/^COST phase=prepared_(dense|groups) .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] + values["realloc"] > 4 * values["reps"]) {
        print "per-key allocation in prepared lookup", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# Prepared write replies share a worker buffer. The initial worker
# allocations and geometric growth of row and undo buffers are separate.
awk '
/^COST phase=prepared_replies .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] > 32 || values["realloc"] > 32) {
        print "per-reply buffer growth", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# Once warmed, the same projection may allocate worker bookkeeping and
# selection scratch. It must request less than a fresh copy of its output.
awk '
/^COST phase=(prepared_reuse|materialize) .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    size = values["size"]
    if (values["phase"] == "prepared_reuse") warm[size] = values["bytes"]
    else copied[size] = values["bytes"]
}
END {
    for (size in warm) {
        if (warm[size] + 0 >= copied[size] + 0) {
            print "reused projection allocated a full payload", size, warm[size], copied[size]
            failed = 1
        }
    }
    if (failed) exit 1
}
' "${1:?expected profile log}"

# A prepared scalar should not release separate heap objects for its
# numeric scratch, bound column offsets and typed literals at each site.
# Include unavoidable owned strings, plan nodes, worker state and undo.
awk '
/^COST phase=(execute|prepared_replies) .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["free"] > 3 * values["size"] + 32) {
        print "excess prepared binding cleanup", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"

# The single-query native text writer should allocate by statement, not row.
awk '
/^COST phase=single_text .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    if (values["alloc"] >= values["size"] * values["reps"]) {
        print "per-row allocations in single text reply", $0
        exit 1
    }
}' "${1:?expected profile log}"

# Single-hit UPDATE batches have a known upper bound in this fixture.
# Neither the reply lane nor the undo buffer should grow after allocation.
awk '
/^COST phase=prepared_points .*meter=on/ {
    for (i=2; i<=NF; ++i) {
        split($i, field, "=")
        values[field[1]] = field[2]
    }
    # The fixed schemas and expression shapes must not free one SET
    # buffer per statement. Count destruction inside execute_into.
    if (values["free"] >= values["reps"]) {
        print "per-statement frees in prepared point updates", $0
        failed = 1
    }
    if (values["realloc"] != 0) {
        print "prepared point buffers grew during execution", $0
        failed = 1
    }
}
END { if (failed) exit 1 }
' "${1:?expected profile log}"
