# Task Contract read path: findings

Scope: read-only investigation for task T-1795947803585-13de2d74 (contract TC-T-1795947803585-13de2d74, revision 1, hash sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82). No files were edited, no task or lease commands were run.

## Short answer

1. The Task Contract body is stored as a JSON string in `task_contract_revisions.envelope_payload`. Each revision is one row.
2. No CLI subcommand and no daemon RPC returns that body. `task.contract_get` returns only `role_contracts`. `task.governance_projection.get` returns only the contract id, revision, hash and normalization fields. The only daemon method that returns envelope fields is `role_view.get` (MCP tool `get_role_view`). It returns an allowlisted subset per role and has no CLI command.
3. `allowed_edit_scope` lives inside the envelope JSON. It has no separate column. Its value was copied from step `target_file` values when the task was created (`task_create_contract_envelope`, `task_collab.rs:675`, field at `:708`). It is not read live from steps.
4. Recommended fix: a new read-only daemon RPC `task.contract_body.get` plus a CLI subcommand `cw task contract-show <task_id>`. Details in "Recommended change".
5. A new callwarden task is required before the change (AGENTS.md rule 3). Do not attach it to the closed Req 15 parent.

## Evidence

| Value | Source | Command or file:line |
|---|---|---|
| Body column is `envelope_payload TEXT NOT NULL` in `task_contract_revisions`, with `UNIQUE(contract_id, revision)` | `db/schema.py` | `db/schema.py:1191`, column at `:1201` |
| Same table also created by base migration | `db/db_base.py` | `db/db_base.py:2608`, column at `:2616` |
| Daemon writes the body on bootstrap | `rust_ext/src/daemon/task_loop/task_contract_bootstrap.rs` | `:251-256` (INSERT) |
| Daemon writes the body on revise (n+1) | `rust_ext/src/daemon/task_loop/task_contract_revise.rs` | `:143-144` (INSERT); required keys check at `:129` |
| r1 built at task.create from step `target_file` | `rust_ext/src/daemon/task_collab.rs` | fn `task_create_contract_envelope` at `:675`; `allowed_edit_scope` at `:708` (`generated_from: "task steps"`) |
| Stored r1 `allowed_edit_scope` | read-only SQLite `mode=ro` on `C:\Users\wanpi\.callwarden\callwarden.db` | `files: ["server/daemon_autostart.py", "tests/test_daemon_autostart_windows.py"]`, `symbols: []` |
| `tests/test_host_process_registry.py` is not in r1 | same stored row | not present in `allowed_edit_scope` |
| r1 top-level keys | same stored row | `acceptance_clauses, allowed_edit_scope, contract_id, dependencies, handoff, identity_policy, interfaces, objective, profile, revision, risks, rollback, source` |
| `identity_policy` is read from the envelope | `rust_ext/src/daemon/task_collab.rs` | `:1264-1273` (`policy_from_envelope_payload`); revise must keep the key |
| Governance projection exposes only contract summary | `rust_ext/src/daemon/task_collab_contract.rs` | `handle_task_governance_projection_get` at `:1395`; Task Contract query selects id, revision, hash, normalization only |
| Live projection output matches | `python cw.py task governance-projection T-1795947803585-13de2d74 --json` | `task_contract: {id, revision 1, hash}`; `allowed_paths: ["task-card scoped paths only"]` (placeholder, not the scope) |
| `task.contract_get` reads `role_contracts` only | `rust_ext/src/daemon/task_collab_contract.rs` | `handle_task_contract_get` at `:1341`; SQL on `role_contracts` |
| `task.contract_get` RPC wiring | `rust_ext/src/daemon/dispatch.rs` | wrapper `:1603-1613`; match arm `:3746` |
| `task.governance_projection.get` RPC wiring | `rust_ext/src/daemon/dispatch.rs` | wrapper `:1640-1650`; match arm `:3752` |
| `role_view.get` / `get_role_view` RPC wiring | `rust_ext/src/daemon/dispatch.rs` | `:2247`; also `:3788-3789` |
| Role view reads envelope and filters by role | `rust_ext/src/daemon/task_collab_governance.rs` | `handle_get_role_view` at `:7`; envelope query at about `:24-35`; per-role allowlists at `:53-108` (implementer/default and reviewer include `allowed_edit_scope`; no `adjudicator` arm, so it uses the default) |
| MCP-only exposure of role view | `server/tools/tools_collab.py`; `rust_ext/src/daemon/route_matrix.rs` | `tools_collab.py:120-135`; `route_matrix.rs:94` |
| No CLI command reads envelope | `db/db_task_contracts.py`; `cli/main.py` | `get_current_envelope` `:754` and `get_current_envelope_for_task` `:1077` have no CLI caller (grep `get_current_envelope` in cli/server) |
| Python CLI `task contract-*` subcommands present | `python cw.py task --help` | `contract-bootstrap`, `contract-revise` only; no `contract show` or `contract get` |
| `task show` / `task prompt` do not print the body | `python cw.py task show <id> --flat`; `python cw.py task prompt <id> --format json` | show prints status and governance summary; prompt JSON has a `contract` block with ids and hashes |
| Any `task.*` method is owner-scoped | `rust_ext/src/daemon/dispatch.rs` | `is_task_owner_scoped_method` at `:2542` |
| Read methods must not be in mutation list | `rust_ext/src/daemon/dispatch.rs` | `PROTECTED_MUTATION_METHODS` at `:2595`; a read RPC is not added there |
| CLI pattern to copy | `cli/main.py` | parser `:4487-4494` (`governance-projection`); dispatch `:6487-6512` via `route_task_read` with a daemon-only fallback that raises `DaemonUnavailableError` |
| Doc and test sync for CLI subcommands | `docs/cli_reference.md`; `tests/test_cli_reference_sections.py`; `tests/convergence/fixtures/cli_full_params.json` | `cli_reference.md:3292`; test list `:117`; fixture `:5008` |
| Existing Rust test pattern for projection | `rust_ext/src/daemon/task_collab_tests_governance.rs` | `test_governance_projection_returns_diagnosis_without_lease_token` at `:411` |
| Rust crate names | `rust_ext/Cargo.toml` | `callwarden-core`, `callwarden_core`, `cw-daemon`, `cw`, `cw-client` |
| Target task state | `python cw.py task show` / governance projection | lifecycle `review`; workflow `remediation_pending`; verdict `V-613470bb03c74dc39f44227d` blocked with 2 findings; next role `executor` |

## What the adjudicator can read today

- `python cw.py task governance-projection <id> --json`: contract id, revision, hash only.
- MCP `get_role_view(task_id, role)` (MCP must be active): returns allowlisted fields. For the default role it includes `allowed_edit_scope`, `clauses`, `blocking_clauses`, `target_file`, `title`, `description`, `requirements`. It omits `objective.source`, `interfaces`, `risks`, `rollback`, `dependencies`, `handoff`, `identity_policy` and `acceptance_clauses`. It is not a full body.
- Full body: only by reading `envelope_payload` from SQLite. That is outside the daemon authority, so it should not be the normal path.

Read-only command the adjudicator can run to print the full r1 body (does not write):

```
$env:PYTHONIOENCODING='utf-8'; python -c "import sqlite3,json,sys; c=sqlite3.connect('file:'+sys.argv[1].replace(chr(92),'/')+'?mode=ro',uri=True,timeout=3); r=c.execute('SELECT envelope_payload FROM task_contract_revisions WHERE task_id=? AND revision=1',('T-1795947803585-13de2d74',)).fetchone(); print(json.dumps(json.loads(r[0]),ensure_ascii=False,indent=2,sort_keys=True))" "$env:USERPROFILE\.callwarden\callwarden.db"
```

This is an interim workaround. It bypasses the daemon, so use it only for reading.

## Recommended change

Option A (recommended): new read-only RPC plus CLI subcommand.

- Daemon: add `handle_task_contract_body_get` in `rust_ext/src/daemon/task_collab_contract.rs` next to `handle_task_contract_get` (`:1341`). Query `SELECT contract_id, revision, contract_hash, envelope_payload FROM task_contract_revisions WHERE task_id=?1 AND revision=?2` (or latest when revision is omitted). Copy the owner check from `handle_task_governance_projection_get` (`:1395-1410`: `read_task_bound_workspace` then `verify_registry_owner_for_workspace_id`). Return `{task_id, contract_id, revision, contract_hash, envelope: <parsed JSON>}`. Do not return lease tokens.
- Dispatch: add a wrapper next to `:1603` and a match arm next to `:3746` for `"task.contract_body.get"`. It is owner-scoped automatically by the `task.` prefix rule (`:2542`). Do not add it to `PROTECTED_MUTATION_METHODS` (`:2595`).
- CLI: in `cli/main.py`, add a subparser `contract-show <task_id> [--revision N] [--json]` next to `governance-projection` (`:4487`), and a dispatch branch next to `:6487`. Use `route_task_read("task.contract_body.get", ...)` with a fallback that raises `DaemonUnavailableError`, as the projection does. Do not read SQLite from Python.
- Tests:
  - Rust: `test_contract_body_get_returns_envelope_and_enforces_owner` in `rust_ext/src/daemon/task_collab_tests_governance.rs`, modeled on `:411`.
  - Python: a CLI test that mocks `route_task_read` and checks the subcommand prints the envelope and `--json` output.
- Docs and sync tests: section in `docs/cli_reference.md` near `:3292`; add `task contract-show` to the list at `tests/test_cli_reference_sections.py:117`; add an entry in `tests/convergence/fixtures/cli_full_params.json` near `:5008`.

Option B (rejected for now): add the envelope to the governance projection response. It works without a new RPC, but it widens a Reviewer-facing projection that is meant to be a summary.

Option C (rejected): read SQLite from the CLI. That bypasses daemon authority, which AGENTS.md forbids for daemon mode.

Note on r2: `contract-revise` requires the revision envelope to include `interfaces`, `allowed_edit_scope`, `acceptance_clauses`, `risks`, `rollback`, `dependencies` (`task_contract_revise.rs:129`) and to keep `identity_policy`. Build r2 from the full r1 body, not from `get_role_view`.

### Executor step boundaries (for the Option A implementation)

Allowed paths:
- `rust_ext/src/daemon/task_collab_contract.rs` (new handler only)
- `rust_ext/src/daemon/dispatch.rs` (new wrapper and match arm only)
- `rust_ext/src/daemon/task_collab_tests_governance.rs` (new test only)
- `cli/main.py` (new parser and dispatch branch only)
- `docs/cli_reference.md`
- `tests/test_cli_reference_sections.py`
- `tests/convergence/fixtures/cli_full_params.json`
- new Python test file, e.g. `tests/test_cli_task_contract_show.py`

Excluded paths: `rust_ext/src/daemon/task_loop/*`, `task_collab_verdict.rs`, `task_collab_lifecycle_apply.rs`, `db/schema.py`, `db/db_base.py`, any migration, `server/tools/*`, `rust_ext/src/daemon/route_matrix.rs` (MCP not needed), `archive/`, and any existing `role_contracts` logic.

Acceptance (names to confirm when the executor runs them; the exact Rust filter and build command were not verified in this investigation):
- `python -m pytest tests/test_cli_reference_sections.py tests/test_cli_task_contract_show.py -q` passes.
- `python -m pytest tests/test_route_matrix_generation.py tests/test_category_source.py -q` still passes (guards against accidental route-matrix drift).
- `cargo test -p callwarden-core test_contract_body_get` passes, plus the existing `test_governance_projection_returns_diagnosis_without_lease_token`.
- Runtime: a Rust change needs a daemon rebuild and restart before the CLI can call the new method. Check `docs/agent-lessons.md` §6.3 and §6.5 before doing this. Not checked here.

## Task creation (AGENTS.md rule 3)

Yes, create a new task first. This is a code change to the daemon and CLI, so it needs a record. Use `python cw.py task create --title ... --steps ...`. Do not attach it to:
- T-1786983366974-8811ccec (Req 15 parent): closed. Attaching a child to a closed parent reopens the parent when all siblings are closed (AGENTS.md reopen rules).
- T-1795947803585-13de2d74: that task is the blocked daemon-liveness remediation. The read-path change has a different owner and scope.

Create it as a top-level task unless the user names a parent.

## Open decisions for the user

1. Approve Option A (new RPC and CLI subcommand) over Option B.
2. Approve a daemon rebuild and restart after the Rust change. The restart is a runtime action, so it needs explicit approval.
3. Confirm the new task is top-level, not under the closed Req 15 parent.
4. Until the feature exists, decide whether the adjudicator may use the read-only SQLite command above to read r1. This bypasses daemon authority, so it needs approval.
5. Confirm that r2 should keep `identity_policy: legacy_identity_v1` unchanged.
