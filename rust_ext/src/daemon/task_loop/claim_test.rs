//! 1C `claim.rs` 领域测试（cw-role-handoff-task-loop.md §8.1.4 / §3.4）。
//!
//! 覆盖：首次 binding 写入（binding_revision=1）、重绑追加（=2 + supersedes）、
//! 无 task binding 拒绝（E_TASK_BINDING_REQUIRED）、step 不属于 task 拒绝、
//! revision 悬空拒绝、跨 task lineage 拒绝、binding 链断链拒绝、
//! remediation 精确领取（E_REMEDIATION_STEP_REQUIRED / MISMATCH / 精确命中）、
//! fail-closed read projection（verified / UNVERIFIED）、幂等重放。

use rusqlite::Connection;

use super::claim::{
    check_prerequisites_gate, claim_step, claim_step_inner, read_current_binding, ClaimDomainError,
    ClaimStepInput, LedgerKey, ERR_PREREQUISITE_NOT_MET, ERR_REMEDIATION_STEP_MISMATCH,
    ERR_REMEDIATION_STEP_REQUIRED, ERR_STEP_BINDING_INVALID, ERR_TASK_BINDING_REQUIRED,
    ERR_TASK_DB_TRANSACTION,
};
use super::contract_set::{
    set_task_contract, ContractPayload, LedgerKey as ContractLedgerKey, SetContractInput,
};
use super::create::{
    create_task, CreateTaskInput, LedgerKey as CreateLedgerKey, WorkspaceCaptureInput,
};
use super::types::FrozenAuthorityInput;
use crate::sqlite_query::migrate_connection;

/// 开启内存 task-DB 并跑一遍 migration（v56：含 task_step_role_contract_bindings）。
fn fresh_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    migrate_connection(&conn).expect("migration to v56");
    conn.execute(
        "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (?1, ?2, ?3, 0.0)",
        rusqlite::params![1, "ws-1", "/tmp/ws-1"],
    )
    .unwrap();
    conn
}

fn frozen() -> FrozenAuthorityInput {
    FrozenAuthorityInput::default()
}

/// 复用 1A `create_task` 建立 task + 不可变 workspace binding（依赖链 1A → 1C）。
fn setup_task(conn: &mut Connection, task_id: &str) {
    let ws = WorkspaceCaptureInput {
        workspace_id: 1,
        daemon_workspace_id: 42,
        workspace_instance_id: "ws-inst-1".to_string(),
        client_view_root_hash: "client-view-hash".to_string(),
        host_real_root_hash: "host-root-hash".to_string(),
        workspace_manifest_payload_json: "{\"kind\":\"a\"}".to_string(),
        workspace_manifest_hash: "manifest-a".to_string(),
        created_by: "test-creator".to_string(),
    };
    let input = CreateTaskInput {
        task_id: task_id.to_string(),
        title: format!("task-{task_id}"),
        description: "desc".to_string(),
        creator: "test-creator".to_string(),
    };
    create_task(
        conn,
        &frozen(),
        &CreateLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.create".to_string(),
            request_id: format!("create-{task_id}"),
        },
        &input,
        &ws,
    )
    .expect("setup create_task 应成功");
}

/// 复用 1B `set_task_contract` 建立 lineage + revision（依赖链 1B → 1C）。
/// 返回 revision id（如 rcr-t-1-coder-r1）。
fn setup_contract(conn: &mut Connection, task_id: &str, role: &str) -> String {
    let payload = ContractPayload {
        role: role.to_string(),
        skill_id: "skill-1".to_string(),
        skill_version: "1.0".to_string(),
        prompt_template_id: "pt-1".to_string(),
        prompt_hash: "ph-1".to_string(),
        allowed_paths: vec!["src/".to_string()],
        forbidden_paths: vec!["target/".to_string()],
        commands: vec!["echo".to_string()],
        acceptance_checks: vec!["pass".to_string()],
        required_evidence: vec!["log".to_string()],
        handoff_to: "human".to_string(),
        independence: serde_json::json!({"max_tokens": 100}),
    };
    let resp = set_task_contract(
        conn,
        &frozen(),
        &ContractLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.contract_set".to_string(),
            request_id: format!("contract-{task_id}-{role}"),
        },
        &SetContractInput {
            task_id: task_id.to_string(),
            contract: payload,
            created_by: "test-owner".to_string(),
        },
    )
    .expect("setup contract_set 应成功");
    resp["role_contract_revision_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// 追加 revision（同一 lineage 的 r2）供重绑测试。
fn setup_contract_v2(conn: &mut Connection, task_id: &str, role: &str) -> String {
    let mut payload = ContractPayload {
        role: role.to_string(),
        skill_id: "skill-1".to_string(),
        skill_version: "1.0".to_string(),
        prompt_template_id: "pt-1".to_string(),
        prompt_hash: "ph-1".to_string(),
        allowed_paths: vec!["src/".to_string()],
        forbidden_paths: vec!["target/".to_string()],
        commands: vec!["echo".to_string()],
        acceptance_checks: vec!["pass".to_string()],
        required_evidence: vec!["log".to_string()],
        handoff_to: "human".to_string(),
        independence: serde_json::json!({"max_tokens": 100}),
    };
    payload.commands = vec!["echo".to_string(), "fmt".to_string()];
    let resp = set_task_contract(
        conn,
        &frozen(),
        &ContractLedgerKey {
            workspace_instance_id: "ws-inst-1".to_string(),
            method: "task.contract_set".to_string(),
            request_id: format!("contract-{task_id}-{role}-v2"),
        },
        &SetContractInput {
            task_id: task_id.to_string(),
            contract: payload,
            created_by: "test-owner".to_string(),
        },
    )
    .expect("setup contract_set v2 应成功");
    resp["role_contract_revision_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// 插入一个属于 task 的步骤（id 用整数；claim 的 step_id 以字符串比对，SQLite 亲和转换匹配）。
fn setup_step(
    conn: &Connection,
    task_id: &str,
    step_id: i64,
    action: &str,
    status: &str,
    result: &str,
) {
    conn.execute(
        "INSERT INTO task_steps \
         (id, task_id, step_index, action, status, result, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0.0)",
        rusqlite::params![step_id, task_id, step_id, action, status, result],
    )
    .unwrap();
}

fn claim_input(task_id: &str, step_id: i64, revision_id: &str) -> ClaimStepInput {
    ClaimStepInput {
        task_id: task_id.to_string(),
        step_id: step_id.to_string(),
        role_contract_revision_id: revision_id.to_string(),
        remediation_step_id: String::new(),
        created_by: "test-claimer".to_string(),
    }
}

fn claim_key(request_id: &str) -> LedgerKey {
    LedgerKey {
        workspace_instance_id: "ws-inst-1".to_string(),
        method: "task.claim".to_string(),
        request_id: request_id.to_string(),
    }
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn from_params_rejects_missing_fields() {
    // 缺 task_id
    let err = ClaimStepInput::from_params(&serde_json::json!({})).unwrap_err();
    assert_eq!(err.code, "invalid_params");
    // 缺 step_id
    let err = ClaimStepInput::from_params(&serde_json::json!({"task_id": "t-1"})).unwrap_err();
    assert_eq!(err.code, "invalid_params");
    // 缺 role_contract_revision_id
    let err = ClaimStepInput::from_params(&serde_json::json!({
        "task_id": "t-1", "step_id": "1"
    }))
    .unwrap_err();
    assert_eq!(err.code, "invalid_params");
    // 可选字段缺省 → 空字符串
    let parsed = ClaimStepInput::from_params(&serde_json::json!({
        "task_id": "t-1", "step_id": "1", "role_contract_revision_id": "rcr-1"
    }))
    .unwrap();
    assert!(parsed.remediation_step_id.is_empty());
    assert!(parsed.created_by.is_empty());
}

#[test]
fn first_claim_writes_binding_revision_1() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let resp = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-1"),
        &claim_input("t-1", 1, &r1),
    )
    .expect("首次 claim 应成功");
    assert_eq!(resp["ok"].as_bool(), Some(true));
    assert_eq!(resp["binding_id"], "sb-t-1-1-r1");
    assert_eq!(resp["binding_revision"], 1);
    assert_eq!(resp["workspace_id"], 1);
    assert_eq!(resp["role_contract_revision_id"], r1);
    assert!(
        resp["supersedes_binding_id"].is_null(),
        "revision 1 的 supersedes 必须为 NULL"
    );

    // 表内只落一条不可变 binding，provenance 与 lineage 一致。
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
    let (lineage_id, lineage_task, lineage_ws): (String, String, i64) = conn
        .query_row(
            "SELECT role_contract_lineage_id, task_id, workspace_id \
             FROM task_step_role_contract_bindings WHERE binding_id = 'sb-t-1-1-r1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(lineage_task, "t-1");
    assert_eq!(lineage_ws, 1);
    assert_eq!(lineage_id, "rcl-t-1-coder");

    // fail-closed read projection：verified。
    let proj = read_current_binding(&conn, 1, "t-1", "1")
        .expect("读取失败")
        .expect("应 verified");
    assert_eq!(proj.binding_revision, 1);
    assert_eq!(proj.binding_id, "sb-t-1-1-r1");
    assert_eq!(proj.role_contract_revision_id, r1);
    assert!(proj.supersedes_binding_id.is_none());
}

#[test]
fn second_claim_appends_revision_2_superseding_1() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    let r2 = setup_contract_v2(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-1"),
        &claim_input("t-1", 1, &r1),
    )
    .expect("首次 claim ok");
    let resp2 = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-2"),
        &claim_input("t-1", 1, &r2),
    )
    .expect("重绑追加应成功");
    assert_eq!(resp2["binding_revision"], 2);
    assert_eq!(resp2["binding_id"], "sb-t-1-1-r2");
    assert_eq!(resp2["supersedes_binding_id"], "sb-t-1-1-r1");

    // 追加而非 UPDATE：两条 binding 都保留，链连续。
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 2);
    let (revision, supersedes): (i64, Option<String>) = conn
        .query_row(
            "SELECT binding_revision, supersedes_binding_id \
             FROM task_step_role_contract_bindings WHERE binding_id = 'sb-t-1-1-r2'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((revision, supersedes.as_deref()), (2, Some("sb-t-1-1-r1")));

    // current binding = r2。
    let proj = read_current_binding(&conn, 1, "t-1", "1")
        .expect("读取失败")
        .expect("应 verified");
    assert_eq!(proj.binding_revision, 2);
    assert_eq!(proj.role_contract_revision_id, r2);
}

#[test]
fn claim_rejects_task_without_binding() {
    let mut conn = fresh_db();
    // t-no 从未 create（无 task_workspace_bindings 行）。
    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-no"),
        &claim_input("t-no", 1, "rcr-t-1-coder-r1"),
    )
    .expect_err("无 binding 的 task 必须确定性拒绝");
    assert_eq!(err.code, ERR_TASK_BINDING_REQUIRED);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn claim_rejects_step_not_owned_by_task() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    // step 2 属于其他 task（t-other），不属于 t-1。
    setup_task(&mut conn, "t-other");
    setup_step(&conn, "t-other", 2, "inspect", "pending", "");

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-x"),
        &claim_input("t-1", 2, &r1),
    )
    .expect_err("step 不属于 task 必须拒绝");
    assert_eq!(err.code, ERR_STEP_BINDING_INVALID);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn claim_rejects_missing_revision() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-x"),
        &claim_input("t-1", 1, "rcr-does-not-exist"),
    )
    .expect_err("悬空 revision 必须拒绝");
    assert_eq!(err.code, ERR_STEP_BINDING_INVALID);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn claim_rejects_cross_task_lineage() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_task(&mut conn, "t-2");
    let r2 = setup_contract(&mut conn, "t-2", "coder"); // lineage 归属 t-2
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-x"),
        &claim_input("t-1", 1, &r2),
    )
    .expect_err("revision lineage 跨 task 必须拒绝");
    assert_eq!(err.code, ERR_STEP_BINDING_INVALID);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn claim_rejects_broken_binding_chain() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");
    claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-1"),
        &claim_input("t-1", 1, &r1),
    )
    .expect("首次 claim ok");

    // 人为制造断链：直接插入 binding_revision=3（链 1,3 → count=2 max=3）。
    conn.execute(
        "INSERT INTO task_step_role_contract_bindings \
         (binding_id, workspace_id, task_id, step_id, role_contract_lineage_id, \
          role_contract_revision_id, role_contract_revision, role_contract_hash, \
          canonicalization_version, canonicalization_rules_hash, binding_revision, \
          supersedes_binding_id, created_by, authoritative_created_at) \
         VALUES ('sb-t-1-1-r3', 1, 't-1', '1', 'rcl-t-1-coder', ?1, 1, 'sha256:0', \
                 'role-contract-c14n/v1', 'rules-hash', 3, NULL, 'test', 't')",
        [&r1],
    )
    .unwrap();

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-2"),
        &claim_input("t-1", 1, &r1),
    )
    .expect_err("断链必须拒绝追加（UNVERIFIED）");
    assert_eq!(err.code, ERR_STEP_BINDING_INVALID);
    assert_eq!(
        count(&conn, "task_step_role_contract_bindings"),
        2,
        "不得追加新 binding"
    );

    // fail-closed read projection：断链 → None。
    assert!(read_current_binding(&conn, 1, "t-1", "1")
        .expect("读取失败")
        .is_none());
}

#[test]
fn read_projection_unverified_when_lineage_mismatch() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_task(&mut conn, "t-2");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    let r2 = setup_contract(&mut conn, "t-2", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");
    claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-1"),
        &claim_input("t-1", 1, &r1),
    )
    .expect("首次 claim ok");

    // 人为改写 binding 指向 t-2 的 revision/lineage（存在但跨 task）。
    conn.execute(
        "UPDATE task_step_role_contract_bindings \
         SET role_contract_lineage_id = 'rcl-t-2-coder', role_contract_revision_id = ?1 \
         WHERE binding_id = 'sb-t-1-1-r1'",
        [&r2],
    )
    .unwrap();

    // revision 存在、链连续，但 lineage task 与 binding task 不一致 → UNVERIFIED。
    assert!(read_current_binding(&conn, 1, "t-1", "1")
        .expect("读取失败")
        .is_none());
}

#[test]
fn remediation_requires_explicit_step() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    // step 1 失败未解析；step 2 是其 fix_defect 整改（pending）。
    setup_step(&conn, "t-1", 1, "inspect", "failed", "");
    setup_step(
        &conn,
        "t-1",
        2,
        "fix_defect",
        "pending",
        r#"{"remediation_of_step_id":"1"}"#,
    );

    let mut input = claim_input("t-1", 2, &r1);
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-1"), &input)
        .expect_err("存在 unresolved failed step 且未提供 remediation_step_id 必须 REQUIRED");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_REQUIRED);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);

    // 提供了但指向错误的步骤 → MISMATCH。
    input.remediation_step_id = "1".to_string();
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-2"), &input)
        .expect_err("不是当前 remediation 必须 MISMATCH");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);

    // 提供正确的 remediation_step_id 但 step_id 不是 remediation 步骤本身 → MISMATCH。
    let mut wrong_step = claim_input("t-1", 1, &r1);
    wrong_step.remediation_step_id = "2".to_string();
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-3"), &wrong_step)
        .expect_err("remediation 必须精确领取 remediation 步骤本身");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);
}

/// task-level remediation（reviewer_blocked 的 null step_id）必须可精确领取。
///
/// 回归目标：daemon 在 task-level `reviewer_blocked` 后追加的 fix_defect 其
/// `remediation_of_step_id` 为 null，旧实现强制要求该字段非空，导致该 step 结构性
/// 不可领取，任务永久停在 in_progress/claim_current_step 活锁。
#[test]
fn task_level_remediation_claim_succeeds() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    // 无 failed step：全部步骤已 done，仅 task-level fix_defect 待领取。
    setup_step(&conn, "t-1", 1, "verify", "done", "ok");
    setup_step(
        &conn,
        "t-1",
        2,
        "fix_defect",
        "pending",
        r#"{"remediation_of_step_id":null,"source_outcome":"reviewer_blocked",
            "source_verdict_id":"V-1","source_handoff_event_id":4279}"#,
    );

    let mut input = claim_input("t-1", 2, &r1);
    input.remediation_step_id = "2".to_string();
    let resp = claim_step(&mut conn, &frozen(), &claim_key("req-tl-1"), &input)
        .expect("task-level remediation 应可精确领取");
    assert_eq!(resp["ok"].as_bool(), Some(true));
    assert_eq!(resp["step_id"], "2");
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
}

/// task-level remediation 缺少可校验 provenance 时必须仍然拒绝（不得放宽为“无 provenance 也可领取”）。
#[test]
fn task_level_remediation_without_provenance_rejected() {
    // 情况 1：完全没有 provenance 字段。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "verify", "done", "ok");
    setup_step(&conn, "t-1", 2, "fix_defect", "pending", "{}");
    let mut input = claim_input("t-1", 2, &r1);
    input.remediation_step_id = "2".to_string();
    // required_remediation_step 不会选中无 source_outcome 的 step，因此此处按
    // “无待处理 remediation 却提供 remediation_step_id” 拒绝。
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-tl-2"), &input)
        .expect_err("无任何 provenance 必须拒绝");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);

    // 情况 2：声明了 reviewer_blocked 但缺 source_verdict_id / source_handoff_event_id。
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-2");
    let r1 = setup_contract(&mut conn, "t-2", "coder");
    setup_step(&conn, "t-2", 1, "verify", "done", "ok");
    setup_step(
        &conn,
        "t-2",
        2,
        "fix_defect",
        "pending",
        r#"{"remediation_of_step_id":null,"source_outcome":"reviewer_blocked"}"#,
    );
    let mut input = claim_input("t-2", 2, &r1);
    input.remediation_step_id = "2".to_string();
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-tl-3"), &input)
        .expect_err("缺 verdict/handoff provenance 必须拒绝");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

/// 存在 unresolved failed step 时不得用 task-level provenance 绕过 step-level 绑定。
#[test]
fn task_level_provenance_cannot_bypass_failed_step() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "failed", "");
    setup_step(
        &conn,
        "t-1",
        2,
        "fix_defect",
        "pending",
        r#"{"remediation_of_step_id":null,"source_outcome":"reviewer_blocked",
            "source_verdict_id":"V-1","source_handoff_event_id":4279}"#,
    );

    let mut input = claim_input("t-1", 2, &r1);
    input.remediation_step_id = "2".to_string();
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-tl-4"), &input)
        .expect_err("存在 unresolved failed step 时 task-level provenance 不得放行");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn remediation_exact_claim_succeeds() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "failed", "");
    setup_step(
        &conn,
        "t-1",
        2,
        "fix_defect",
        "pending",
        r#"{"remediation_of_step_id":"1"}"#,
    );

    let mut input = claim_input("t-1", 2, &r1);
    input.remediation_step_id = "2".to_string();
    let resp = claim_step(&mut conn, &frozen(), &claim_key("req-1"), &input)
        .expect("精确领取 remediation 应成功");
    assert_eq!(resp["ok"].as_bool(), Some(true));
    assert_eq!(resp["step_id"], "2");
    assert_eq!(resp["binding_id"], "sb-t-1-2-r1");
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);

    // 同一 (task, remediation_step, request_id) 幂等：同一 key 重放不重复写入。
    let replay =
        claim_step(&mut conn, &frozen(), &claim_key("req-1"), &input).expect("幂等重放应成功");
    assert_eq!(replay, resp);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
}

#[test]
fn no_remediation_but_provided_remediation_id_rejected() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let mut input = claim_input("t-1", 1, &r1);
    input.remediation_step_id = "1".to_string();
    let err = claim_step(&mut conn, &frozen(), &claim_key("req-1"), &input)
        .expect_err("无待处理 remediation 却提供 remediation_step_id 必须 MISMATCH");
    assert_eq!(err.code, ERR_REMEDIATION_STEP_MISMATCH);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
}

#[test]
fn replay_of_committed_key_does_not_dup() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    let r1 = setup_contract(&mut conn, "t-1", "coder");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let k = claim_key("req-replay");
    let first =
        claim_step(&mut conn, &frozen(), &k, &claim_input("t-1", 1, &r1)).expect("first ok");
    let second =
        claim_step(&mut conn, &frozen(), &k, &claim_input("t-1", 1, &r1)).expect("replay ok");
    assert_eq!(first, second, "幂等重放必须原样返回已保存的结果");
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
}

#[test]
fn deterministic_reject_persists_replayable_ledger_error() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-1");
    setup_step(&conn, "t-1", 1, "inspect", "pending", "");

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-bad"),
        &claim_input("t-1", 1, "rcr-missing"),
    )
    .expect_err("悬空 revision 必须拒绝");
    assert_eq!(err.code, ERR_STEP_BINDING_INVALID);
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);

    // 拒绝也落可重放 ledger error（savepoint 选择性回滚 + 提交 error）。
    let stored: String = conn
        .query_row(
            "SELECT response_or_error_json FROM task_operation_ledger WHERE request_id = 'req-bad'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let stored_json: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored_json["ok"].as_bool(), Some(false));
    assert_eq!(stored_json["code"], ERR_STEP_BINDING_INVALID);
}

// ============================================================================
// T4 / REQ-PREQ-02：claim 前置条件硬依赖门禁（E_PREREQUISITE_NOT_MET）
// AC-07 失败分支+无副作用 / AC-08 通过分支 / AC-09 警告不阻断 /
// AC-10 enabled=false 兼容 / 异常矩阵 #5 引擎 DB 失败回滚。
// ============================================================================

/// 插入一个 provider task 行（仅 tasks.status 参与前置判定，不需 workspace binding/contract）。
fn insert_provider(conn: &Connection, task_id: &str, status: &str) {
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES (?1, ?2, ?3, 0.0, 0.0)",
        rusqlite::params![task_id, format!("provider-{task_id}"), status],
    )
    .unwrap();
}

/// 插入一条依赖声明（consumer → provider）。is_informational=true → is_hard=0（信息性边）。
fn insert_decl(
    conn: &Connection,
    consumer: &str,
    dep_type: &str,
    target_ref: &str,
    target_task_id: &str,
    is_informational: bool,
) {
    conn.execute(
        "INSERT INTO task_dependencies \
             (workspace_id, task_id, contract_id, contract_revision, \
              dependency_type, target_ref, target_task_id, is_informational, declared_at) \
         VALUES (1, ?1, 'c-prereq', 1, ?2, ?3, ?4, ?5, 0.0)",
        rusqlite::params![
            consumer,
            dep_type,
            target_ref,
            target_task_id,
            if is_informational { 1 } else { 0 }
        ],
    )
    .unwrap();
}

/// AC-07：enabled + 硬依赖未满足 → E_PREREQUISITE_NOT_MET，message 含每个 provider_task_id
/// 与 unmet_reason，且零副作用（无 binding 写入、无 ledger success）。
#[test]
fn prereq_hard_unmet_blocks_claim_with_zero_side_effect() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-c");
    let r1 = setup_contract(&mut conn, "t-c", "coder");
    setup_step(&conn, "t-c", 1, "inspect", "pending", "");
    // 两个未满足硬依赖：provider 状态 open（provider_not_completed）+ 悬空 provider。
    insert_provider(&conn, "t-p-open", "open");
    insert_decl(
        &conn,
        "t-c",
        "requires_existing",
        "sym.a",
        "t-p-open",
        false,
    );
    insert_decl(
        &conn,
        "t-c",
        "requires_existing",
        "sym.b",
        "t-p-gone",
        false,
    );

    // 契约层（contract 卡5 出参契约）：gate 直接返回的领域错误 message 必须逐条指路
    // 每个 provider_task_id + unmet_reason。
    //
    // 注：公开 claim_step 经 TaskMutationExecutor wrapper 后，Deterministic 领域错误会被
    // into_outcome() 收敛为 StableDomainError::DeterministicReject{code}，其对外 message
    // 由 foundation 独占的 executor.rs::stable_error_message 统一生成（"确定性领域拒绝：{code}"），
    // 领域 message 不穿透到 RPC 出口——这是 foundation 既有设计，所有 claim 领域错误一致。
    // 故「message 含 provider」在 gate 契约层验证（这里是 message 的产生点），RPC 出口层
    // 只验稳定 code + 零副作用。此断言可再红：删掉 prerequisite_not_met 的 provider 内容即失败。
    match check_prerequisites_gate(&conn, 1, "t-c", "1", true) {
        Err(ClaimDomainError::Deterministic { code, message }) => {
            assert_eq!(code, ERR_PREREQUISITE_NOT_MET);
            assert!(
                message.contains("t-p-open"),
                "gate message 应含 provider t-p-open，实际: {message}"
            );
            assert!(
                message.contains("t-p-gone"),
                "gate message 应含 provider t-p-gone，实际: {message}"
            );
            assert!(
                message.contains("provider_not_completed"),
                "gate message 应含 unmet_reason，实际: {message}"
            );
        }
        other => panic!("gate 应返回 Deterministic 拒绝，实际: {other:?}"),
    }

    // transport 层：公开 claim_step 出口 code 精确 + 零副作用。
    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-prereq-block"),
        &claim_input("t-c", 1, &r1),
    )
    .expect_err("硬依赖未满足必须确定性拒绝");
    assert_eq!(err.code, ERR_PREREQUISITE_NOT_MET);
    // 零副作用：gate 在 INSERT 之前拒绝，binding 表无任何写入。
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
    // 拒绝仍落可重放 ledger error（与既有 deterministic 语义一致）。
    let stored: String = conn
        .query_row(
            "SELECT response_or_error_json FROM task_operation_ledger \
             WHERE request_id = 'req-prereq-block'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let stored_json: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored_json["code"], ERR_PREREQUISITE_NOT_MET);
}

/// AC-08：provider=closed（硬依赖满足）→ 正常放行，binding 落一条。
#[test]
fn prereq_hard_satisfied_allows_claim() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-c");
    let r1 = setup_contract(&mut conn, "t-c", "coder");
    setup_step(&conn, "t-c", 1, "inspect", "pending", "");
    insert_provider(&conn, "t-p", "closed");
    insert_decl(
        &conn,
        "t-c",
        "requires_existing",
        "sym.a",
        "t-p",
        false,
    );

    let resp = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-prereq-ok"),
        &claim_input("t-c", 1, &r1),
    )
    .expect("硬依赖满足应放行");
    assert_eq!(resp["ok"].as_bool(), Some(true));
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
    // 全部满足 → 不附加 prerequisite_warnings 键。
    assert!(resp.get("prerequisite_warnings").is_none());
}

/// AC-09：仅信息性边（is_hard=0）未满足 → 放行，响应附 prerequisite_warnings。
#[test]
fn prereq_informational_unmet_warns_but_allows() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-c");
    let r1 = setup_contract(&mut conn, "t-c", "coder");
    setup_step(&conn, "t-c", 1, "inspect", "pending", "");
    insert_provider(&conn, "t-p-info", "open");
    insert_decl(
        &conn,
        "t-c",
        "requires_existing",
        "sym.info",
        "t-p-info",
        true,
    );

    let resp = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-prereq-warn"),
        &claim_input("t-c", 1, &r1),
    )
    .expect("信息性依赖未满足不应阻断");
    assert_eq!(resp["ok"].as_bool(), Some(true));
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 1);
    let warnings = resp["prerequisite_warnings"]
        .as_array()
        .expect("应附 prerequisite_warnings 数组");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["provider_task_id"], "t-p-info");
    assert_eq!(warnings[0]["unmet_reason"], "provider_not_completed");
    assert_eq!(warnings[0]["dep_type"], "requires_existing");
}

/// AC-10：enabled=false → gate 跳过，claim 行为与存量逐字节一致。
/// 用 claim_step_inner 注入 false：同一 DB 中未满足硬依赖被忽略，且不附加 warnings 键；
/// 与"无任何声明"的 baseline 响应逐字段一致（除 request 无关的 ledger 内容）。
#[test]
fn prereq_disabled_bypasses_gate_and_matches_baseline() {
    // A：带未满足硬依赖，但 enabled=false → 放行，响应无 warnings。
    let mut conn_a = fresh_db();
    setup_task(&mut conn_a, "t-c");
    let r1a = setup_contract(&mut conn_a, "t-c", "coder");
    setup_step(&conn_a, "t-c", 1, "inspect", "pending", "");
    insert_provider(&conn_a, "t-p-open", "open");
    insert_decl(
        &conn_a,
        "t-c",
        "requires_existing",
        "sym.a",
        "t-p-open",
        false,
    );
    let resp_disabled = claim_step_inner(
        &mut conn_a,
        &frozen(),
        &claim_key("req-disabled"),
        &claim_input("t-c", 1, &r1a),
        false,
    )
    .expect("enabled=false 必须跳过 gate 并放行");
    assert_eq!(resp_disabled["ok"].as_bool(), Some(true));
    assert!(resp_disabled.get("prerequisite_warnings").is_none());
    assert_eq!(count(&conn_a, "task_step_role_contract_bindings"), 1);

    // B：无依赖 baseline（同样的 task/contract/step，无声明）→ 存量响应。
    let mut conn_b = fresh_db();
    setup_task(&mut conn_b, "t-c");
    let r1b = setup_contract(&mut conn_b, "t-c", "coder");
    setup_step(&conn_b, "t-c", 1, "inspect", "pending", "");
    let resp_baseline = claim_step(
        &mut conn_b,
        &frozen(),
        &claim_key("req-disabled"),
        &claim_input("t-c", 1, &r1b),
    )
    .expect("baseline 应成功");
    // 响应逐字段一致（binding_id/revision/lineage 等全部相同，revision id 由同一工厂生成）。
    assert_eq!(resp_disabled, resp_baseline, "enabled=false 响应须与存量逐字节一致");
}

/// 异常矩阵 #5：引擎 DB 读取失败 → Infrastructure（E_TASK_DB_TRANSACTION），
/// 外层事务回滚、无部分写入。用 DROP TABLE 精确令引擎的 task_dependencies 查询失败，
/// 而 claim 自身的 binding 写入尚未执行。
#[test]
fn prereq_engine_db_error_rolls_back_without_partial_write() {
    let mut conn = fresh_db();
    setup_task(&mut conn, "t-c");
    let r1 = setup_contract(&mut conn, "t-c", "coder");
    setup_step(&conn, "t-c", 1, "inspect", "pending", "");
    // 制造基础设施失败：删掉引擎要读的表（gate 在 step6 之后、INSERT 之前执行）。
    conn.execute("DROP TABLE task_dependencies", []).unwrap();

    let err = claim_step(
        &mut conn,
        &frozen(),
        &claim_key("req-prereq-dberr"),
        &claim_input("t-c", 1, &r1),
    )
    .expect_err("引擎 DB 失败必须向上抛 Infrastructure");
    assert_eq!(err.code, ERR_TASK_DB_TRANSACTION);
    // 回滚：binding 与 ledger result 均无写入。
    assert_eq!(count(&conn, "task_step_role_contract_bindings"), 0);
    let ledger_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_operation_ledger WHERE request_id = 'req-prereq-dberr'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(ledger_rows, 0, "基础设施失败须回滚 ledger result");
}
