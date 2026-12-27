# Commit review ledger
- 844b762 M24 resident storage and placement — reviewed in oracle-rust-review.md. No new defect reproduced.
- 04570e8 M25a equality joins — reviewed. Rechecked Index::build, matches, equality and all three build_base callers. No outstanding defect in the tested paths.
- 5949d6c M25b resident scans and writes — reviewed before commit. Follow-up M26 for growth of the existing SQL JIT cache.
- M26 shared executable cache — pre-commit reviewed, fixes M25b growth finding. Post-commit trace pending.
