# Identity / session mismatch investigation: T-1795947803585-13de2d74

Scope: read-only. No code edited, no commit, no task next/report/apply/close, no registration.

## Short answer

1. The daemon recorded session `sess_3417aa15-520f-4825-8c36-f42d51f033b3` for the claim of step
   `S-1795947803596-14898908`. This equals the registered session in the brief. The recorded
   `agent_instance_id` is not stored on the assignment record at all.
2. The claim did not mismatch. The registered session and the recorded session agree. The
   `sess_1995cee2` (workflow notification) and `sess_91403d8c` (`KIRO_SESSION_ID`, orchestrator) values
   never reached the claim: the CLI does not read `KIRO_SESSION_ID`.
3. Root cause for the reported symptom: undetermined from the evidence alone, but no mismatch was
   recorded. Separately, the daemon has a real design gap: the claim path does not check the
   registered session, while the recovery path does. Classify that gap as a design flaw.
4. The task is safe to continue. Next action is `READY/CLAIM` for step `S-1795947803597-148b3528`
   (step #1, test). A new executor claim is needed. Reviewer cannot proceed yet.

## Evidence

| Value | Source | Command / location |
|---|---|---|
| Task status `in_progress`; step #0 `[done] fix` (S-...596), step #1 `[pending] test` (S-...597) | task show | `python cw.py task show T-1795947803585-13de2d74` |
| Claim holder `holder_session_id = sess_3417aa15-520f-4825-8c36-f42d51f033b3` | assignment A-5a9d035933a43ebca405d91b, status `completed`, step S-...596, role `implementer` | `python cw.py task assignment-status T-1795947803585-13de2d74 --json` |
| Claim holder `holder_model_id = claude-haiku-5.5` | same assignment | same |
| Claim holder `holder_agent_id = S-1-5-21-1583625257-826939952-3615027596-1001` (Windows SID, not `callwarden-alm-executor`) | same assignment | same |
| `agent_instance_id` | not present on the assignment record | same |
| Claim `source_request_id = req-b775ab2e9000`, `claimed_at = 1796029292.547745` | same assignment | same |
| Queued executor assignment for S-...596 (`source_request_id = task.create:...`), queued reviewer assignment A-d06b3bd94f31b5eb749b7bdc (`req-4ebd72c712dc`) | assignment queue | same |
| Governance: `workflow_status = execution_in_progress`, `next_role = executor`, `next_action = claim_current_step`, `review = not_in_review` | governance projection | `python cw.py task governance-projection T-1795947803585-13de2d74` |
| `decision = READY`, `action = CLAIM`, `step_id = S-1795947803597-148b3528`, `assignment = null`, `identity_policy = legacy_identity_v1`, `blocking_reasons = []` | next-action | `python cw.py task next-action T-1795947803585-13de2d74 --json` |
| `CW_AGENT_SESSION_ID` empty in this shell; `KIRO_SESSION_ID = sess_91403d8c-...` | this shell's environment | `$env:CW_AGENT_SESSION_ID`, `$env:KIRO_SESSION_ID` |
| Registered identity (`callwarden-alm-executor`, `-inst`, `sess_3417aa15...`, `claude-haiku-5.5`, `implementer`) | the brief only; I did not query the registry | not verified by me |

Note: `assignment-status` lists a queued reviewer assignment on S-...596 as `current`, while
`next-action` reports `assignment: null`, `assignment_status: unassigned`. The two projections
disagree. `next-action` is the one that governs the claim.

## Code citations

- CLI session resolution: `cli/main.py:15825-15840` `_resolve_action_session`. Order: env
  `CW_AGENT_SESSION_ID` first, then `identity.session_id`, then empty (daemon falls back to owner key).
  The env var silently overrides `--session-id`.
- CLI claim: `cli/main.py:5008-5020` passes `agent_session_id` and `identity` to `task.claim`.
- Daemon claim session source: `rust_ext/src/daemon/task_collab_lease.rs:69-73`. `agent_session_id`
  comes from params, else `owner_key`.
- Daemon claim holder: `task_collab_lease.rs:101` sets `assignment_holder_agent_id = owner_key`. Only the
  role_worker path (`:146`) replaces it. So the assignment records the OS peer SID, not `identity.agent_id`.
- Daemon claim checks (legacy path, `task_collab_lease.rs:176-226`):
  1. registration exists and is active (`:176-208`);
  2. registered `agent_instance_id` equals identity instance when registered instance is non-empty (`:210-218`);
  3. `identity.session_id == agent_session_id` (`:220-226`).
  The registered `session_id` (column read at `:179`) is never compared. `reg.1` has no other use.
- Recovery path (`task_collab_lease.rs:775-790`) does compare registered `session` to `identity.session_id`,
  and rejects with `E_IDENTITY_NOT_ACTIVE`. The claim path and the recovery path disagree.
- G2 rule: `C:\git_work\cw-alm\kernel\cw-gates.md:38` says `agent_session_id` must equal
  `identity.session_id`. Line 41 says identity is not borrowed across sessions. Line 39 says give a non-empty
  instance. Nothing in the claim code enforces line 41 against the registration.
- Role protocol: `.agents\skills\cw-task-loop\references\role-protocol.md:224-228` (handoff identity block
  uses "当前独立 session") and `:309-311` (reviewer identity must be the registered five-field identity;
  defers to G2).
- `KIRO_SESSION_ID`: no hits in `cli`, `server`, `db`, `rust_ext/src`. The CLI never reads it.

## Root-cause classification

- Reported symptom (identity or session mismatch on the claim): usage error or no fault. The recorded session
  equals the registered session. A mismatch would have failed closed with `E_IDENTITY_SESSION_MISMATCH`
  (`task_collab_lease.rs:220-226`). The `sess_1995cee2` and `sess_91403d8c` values are not inputs to the claim.
- Design gaps found, separate from the symptom:
  1. Claim path does not check the identity session against the registration (`task_collab_lease.rs:176-226`),
     while recovery does (`:775-790`). A session string that equals `identity.session_id` passes the claim even
     if it differs from the registered session. G2 line 41 is therefore enforced only by convention.
  2. `CW_AGENT_SESSION_ID` overrides `--session-id` silently in the CLI (`cli/main.py:15837`). An operator who
     exports the orchestrator session into that variable gets a fail-closed rejection, but the `--session-id`
     flag appears to be ignored with no warning.
  3. The assignment holder is the OS SID (`task_collab_lease.rs:101`), so the queue cannot attribute a claim to
     `agent_id` or `agent_instance_id`.

## Recommended next action

Continue the task with a fresh executor claim. This is a recommendation only; it is not run here.

```powershell
$env:PYTHONIOENCODING='utf-8'
Remove-Item Env:CW_AGENT_SESSION_ID -ErrorAction SilentlyContinue
python cw.py task next T-1795947803585-13de2d74 `
  --agent-id callwarden-alm-executor `
  --agent-instance-id callwarden-alm-executor-inst `
  --session-id sess_3417aa15-520f-4825-8c36-f42d51f033b3 `
  --model-id claude-haiku-5.5 `
  --role implementer
```

Before running, confirm the registration still holds. If `E_IDENTITY_UNREGISTERED`, `E_IDENTITY_INSTANCE_MISMATCH`
or `E_IDENTITY_SESSION_MISMATCH` comes back, stop and report it. Do not re-register without the operator.

Reviewer: do not proceed. `review = not_in_review` and the next action is an executor claim. The reviewer entry on
S-...596 is queued but not actionable per next-action. Treat it as stale until the daemon projection changes.

Design fixes to schedule (not implemented here):
- Make the claim path compare `identity.session_id` with the registered session and reject mismatches fail-closed,
  matching `task_collab_lease.rs:775-790`.
- Have the CLI warn when `CW_AGENT_SESSION_ID` and `--session-id` disagree, or reject the conflict.
- Record `identity.agent_id` and `agent_instance_id` on the assignment holder, not only the OS SID.
- Reconcile `assignment-status` (queued reviewer) with `next-action` (`assignment: null`).

Limits: I did not query the registry, so the registration values are taken from the brief. The executor's own shell
environment is unknown, so I cannot say whether `CW_AGENT_SESSION_ID` was set. The recorded session shows it was
either unset or equal to the registered session.
