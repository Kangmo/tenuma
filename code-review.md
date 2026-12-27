# Commit review ledger
- 844b762 M24 resident storage and placement — reviewed in oracle-rust-review.md. No new defect reproduced.
- 04570e8 M25a equality joins — reviewed. Rechecked Index::build, matches, equality and all three build_base callers. No outstanding defect in the tested paths.
- 5949d6c M25b resident scans and writes — reviewed before commit. Follow-up M26 for growth of the existing SQL JIT cache.
- 2f48ffe M26 shared executable cache — reviewed. Fixed the 4096-statement SQL and PL/SQL growth cases with bounded ownership and eviction.
- M27 Docker harness reviewed. The loader exit status is now checked before container startup.
- bb49026 M27 Docker verification reviewed after commit. Prior loader defect resolved and both guest nodes checked.
- M28 HA service and recovery tests reviewed before commit, see oracle-rust-review.md.
- e37a137 M28 reviewed after commit. Traced locking, session isolation, publication and recovery. Details in oracle-rust-review.md.
- M29 Docker HA probe reviewed. Verified the release executable, target IDs, real kill status, generation barrier, transaction output, rejoin and cold restart on two separate guest nodes.
