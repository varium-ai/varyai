# Bounded retained Claude usage repair

This report covers the requested retained-history patch integrated after the
Claude reader and incremental-import commits. The batch's complete per-Agent
matrix remains authoritative: only Claude Code session-log import gains repair;
other native adapters, gateway forwarding and shared history UI are unchanged.
Windows-specific execution is excluded; portable filesystem/SQLite logic remains.

## Repair boundary

Before the normal incremental scan, a file with a persisted byte cursor and tail
fingerprint is eligible for a single bounded inspection: at most 32 MiB and fewer
than 50,000 lines, complete newline-terminated JSON only. Legacy cursors, rewritten
tails, oversized files, malformed records and conflicting message identities are
skipped. Input files are read-only and unchanged. A hashed-path version marker
prevents repeated repair; the marker and data updates commit atomically.

Repair never inserts or deletes usage rows. A row must already exist with the
exact request ID, Claude app, session-log source, session provider, model, session,
timestamp and four counters witnessed in the retained prefix. Only later
componentwise nondecreasing snapshots can update that row. Gateway-owned rows
and candidates with a matching completed gateway ledger entry are left intact.
All original identity/counter predicates are repeated in the UPDATE condition.
Component costs use the existing pricing calculator. Metadata, all sync cursor
fields and daily rollups remain untouched; pruned rows are never recreated.

The supplied patch originally reused the normal importer upsert helper, which
can delete a session mirror when a completed gateway row matches. Integration
replaces this call with an UPDATE-only path and explicit gateway-preservation
regressions, satisfying the narrower retained-repair contract.

## Verification

Tests use in-memory SQLite and synthetic temporary JSONL files. Planned checks:
idempotence, exact witness rejection, pruned/provider/source/identity mismatch,
UPDATE-only triggers, preserved gateway rows, cost recalculation, complete cursor
and rollup preservation, oversized/changed cursors, legacy/rewritten files, and
transaction rollback plus successful retry. Original source bytes are compared.
Foreign provider/app/request identities and retained rollups with already-pruned
details have independent regressions. No usage INSERT or DELETE is permitted by
the guarded repair path, even when a completed gateway row shadows its candidate.
No real database repair, native session acceptance or remote CI is claimed.

Final synthetic results on the integrated repair source: all 13 safety tests
pass, including the isolated public sync entry with sanitized repair failure,
continued appended-row import and successful idempotent retry. The supplied
unhardened helper reproduced forbidden INSERT and DELETE attempts before the
UPDATE-only implementation. Rustfmt, Cargo check and strict Clippy pass.
Full Cargo integration reports 8,579 library tests passed / 54 ignored / the
existing installed Qoder codec failure; all integration targets except the three
documented Qwen profile-bundle cases pass. A separate full-library run also had
one transient native-subscription callback failure; isolated retry passed and
the subsequent complete Cargo run did not reproduce it.
Typecheck, renderer build/format, production audit and the 670 focused renderer
cases pass. The concurrent scrollbar worker's two test-first CSS cases fail in
the current 341-file renderer run (6,226 passed); they are not part of this repair
and remain pending that worker's implementation before final combined acceptance.
