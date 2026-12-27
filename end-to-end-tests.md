# Resident engine user paths

The CLI has usage and startup, a local SQL session (line input, results/errors, EOF), the existing TNS listener, and two benchmark programs.

- [x] TC-01 Usage, conflicting options, missing values, invalid node and policy.
- [x] TC-02 Default and explicit memory SQL, write/read, no database files, fresh process.
- [x] TC-03 Explicit data directory, restart and read.
- [x] TC-04 Begin, rollback, commit, named savepoints and metadata.
- [x] TC-05 Default, disabled, interleaved and bound placement, restricted CPUs, multi-node Linux.
- [x] TC-06 Server construction, users and client-first CONNECT.
- [ ] TC-07 Batch insert, returning, uniqueness, sparse update and statement atomicity.
- [ ] TC-08 Filter, ROWNUM, empty input, duplicates, NULLs, outer and compound joins.
- [ ] TC-09 Adapted TPC-H and TPC-C workloads, verified counts and results.
