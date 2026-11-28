//! REQ-PREQ-01 / T6（T-1795663571791-34b69f20）：前置条件告知端到端集成测试。
//!
//! 对齐 task_collab_tests_projection.rs 模式（TaskCollabStore + handle_* 投影），
//! 并以 task_loop 公开 API（create_task / set_task_contract / claim_step）建完整
//! claim 链路，覆盖 daemon check items 四要素：
//! 1. is_hard=1 + provider=open → next_action / task.status / status_tree 三处
//!    投影均含 prerequisites 且同构，claim 返回 E_PREREQUISITE_NOT_MET（阻断）；
//! 2. provider=closed → claim 成功、投影 prerequisites==[]（通过分支）；
//! 3. capability 关闭态（gate_enabled=false 直测）→ claim 行与存量一致（兼容分支）；
//! 4. capability 投影暴露 prerequisite_gate_v1 三键。

use super::*;
use super::support::*;
use crate::daemon::task_loop::claim::{
    claim_step, claim_step_inner, ClaimStepInput, LedgerKey, ERR_PREREQUISITE_NOT_MET,
};
use crate::daemon::task_loop::contract_set::{
    set_task_contract, ContractPayload, LedgerKey as ContractLedgerKey, SetContractInput,
};
use crate::daemon::task_loop::create::{
    create_task, CreateTaskInput, LedgerKey as CreateLedgerKey, WorkspaceCaptureInput,
};
use crate::daemon::task_loop::next_action::evaluate_next_action;
use crate::daemon::task_loop::prerequisites::{
    capability_projection, CAPABILITY_NAME, CAPABILITY_SCHEMA_VERSION,
};
use crate::daemon::task_loop::types::FrozenAuthorityInput;
use rusqlite::Connection;

// ---- fixture（对齐 task_loop::claim_test 模式，重建于本模块；两侧共用同一 DB）----

fn frozen() -> FrozenAuthorityInput {
    FrozenAuthorityInput::default()
}

/// 1A `create_task`：task + 不可变 workspace binding（同时满足 claim 与投影两侧）。
///
/// capture 字段必须与 seed_task_binding（support）为 workspace 1 写入的既有
/// capture 链逐字节一致：create_task 校验同 workspace/instance 的
/// registry_identity_hash 才允许追加（BR-01），否则 E_WORKSPACE_AUTHORITY_MISMATCH。
fn loop_create_task(conn: &mut Connection, task_id: &str) {
    let root_hash = crate::canonicalize::sha256_hex("/tmp/test-ws".as_bytes());
    let manifest_payload = serde_json::json!({
        "workspace_id": 1,
        "workspace_name": "test-ws",
        "root_path_hash": root_hash,
        "manifest_format_version": "workspace-manifest-c14n/v1",
    });
    let manifest_payload_json = manifest_payload.to_string();
    let manifest_hash = crate::canonicalize::sha256_hex(manifest_payload_json.as_bytes());
    let ws = WorkspaceCaptureInput {
        workspace_id: 1,
        daemon_workspace_id: 0,
        workspace_instance_id: "ws-inst-test".to_string(),
        client_view_root_hash: root_hash.clone(),
        host_real_root_hash: root_hash,
        workspace_manifest_payload_json: manifest_payload_json,
        workspace_manifest_hash: manifest_hash,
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
            workspace_instance_id: "ws-inst-test".to_string(),
            method: "task.create".to_string(),
            request_id: format!("create-{task_id}"),
        },
        &input,
        &ws,
    )
    .expect("setup create_task 应成功");
}

/// 1B `set_task_contract`：lineage + revision，返回 revision id（依赖链 1B → 1C）。
fn loop_setup_contract(conn: &mut Connection, task_id: &str, role: &str) -> String {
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
            workspace_instance_id: "ws-inst-test".to_string(),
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

fn insert_provider(conn: &Connection, task_id: &str, status: &str) {
    conn.execute(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) \
         VALUES (?1, ?2, ?3, 0.0, 0.0)",
        rusqlite::params![task_id, format!("provider-{task_id}"), status],
    )
    .unwrap();
}

/// 插入一条依赖声明（consumer → provider）。is_hard=true → is_informational=0（硬边）。
fn insert_decl(
    conn: &Connection,
    consumer: &str,
    dep_type: &str,
    target_ref: &str,
    target_task_id: &str,
    is_hard: bool,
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
            if is_hard { 0 } else { 1 }
        ],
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
        workspace_instance_id: "ws-inst-test".to_string(),
        method: "task.claim".to_string(),
        request_id: request_id.to_string(),
    }
}

// ---- 端到端测试 ----

#[test]
fn prerequisite_unmet_blocks_claim_and_three_projections_agree() {
    // Check 1：is_hard=1 + provider=open → claim 返回 E_PREREQUISITE_NOT_MET（阻断 +
    // 零副作用）；next_action / task.status / status_tree 三处投影均含 prerequisites
    // 且同构（同一引擎同一 shape）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_workspace(&store);
    {
        let mut conn = store.conn.lock().unwrap();
        loop_create_task(&mut conn, "T6-PREQ-BLOCK");
        let r1 = loop_setup_contract(&mut conn, "T6-PREQ-BLOCK", "executor");
        setup_step(&conn, "T6-PREQ-BLOCK", 1, "inspect", "pending", "");
        insert_provider(&conn, "t6-p-open", "open");
        insert_decl(
            &conn,
            "T6-PREQ-BLOCK",
            "requires_existing",
            "ref-t6-p-open",
            "t6-p-open",
            true,
        );

        // claim 阻断：硬依赖未满足 → 确定性拒绝。
        let err = claim_step(
            &mut conn,
            &frozen(),
            &claim_key("req-t6-block"),
            &claim_input("T6-PREQ-BLOCK", 1, &r1),
        )
        .expect_err("硬依赖未满足必须确定性拒绝");
        assert_eq!(err.code, ERR_PREREQUISITE_NOT_MET);
        // 零副作用：gate 在 INSERT 之前拒绝，binding 表无任何写入。
        let bindings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_step_role_contract_bindings \
                 WHERE task_id = 'T6-PREQ-BLOCK'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bindings, 0, "claim 阻断必须零副作用（无 binding 写入）");
    }

    // 投影：task.status 治理投影含 prerequisites（字段恒存在、四元组语义）。
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let resp = store
        .handle_task_status(
            peer.clone(),
            &serde_json::json!({"task_id": "T6-PREQ-BLOCK"}),
        )
        .unwrap();
    let preq = resp["governance"]["prerequisites"]
        .as_array()
        .expect("status 投影 governance.prerequisites 必须为数组");
    assert_eq!(preq.len(), 1);
    assert_eq!(preq[0]["provider_task_id"], serde_json::json!("t6-p-open"));
    assert_eq!(preq[0]["lifecycle_status"], serde_json::json!("open"));
    assert_eq!(preq[0]["dep_type"], serde_json::json!("requires_existing"));
    assert_eq!(
        preq[0]["unmet_reason"],
        serde_json::json!("provider_not_completed")
    );
    // 顶层透传一致。
    assert_eq!(
        resp["prerequisites"],
        resp["governance"]["prerequisites"],
        "status 顶层 prerequisites 必须与 governance.prerequisites 一致"
    );

    // status_tree 节点同样携带且同构。
    let tree = store
        .handle_task_status_tree(
            peer.clone(),
            &serde_json::json!({"task_id": "T6-PREQ-BLOCK"}),
        )
        .unwrap();
    assert_eq!(
        tree["governance"]["prerequisites"],
        resp["governance"]["prerequisites"],
        "status_tree 与 task.status 的 prerequisites 必须同构"
    );

    // next_action 同构（三处投影同一引擎同一 shape）。
    let conn = store.conn.lock().unwrap();
    let next = evaluate_next_action(&conn, "ws-inst-test", "T6-PREQ-BLOCK")
        .expect("next_action 评估应成功");
    assert_eq!(
        resp["governance"]["prerequisites"],
        next["prerequisites"],
        "task.status 与 task.next_action 的 prerequisites 必须同构"
    );
}

#[test]
fn prerequisite_satisfied_allows_claim_and_projection_empty() {
    // Check 2：provider=closed → claim 成功（放行分支）、投影 prerequisites==[]
    //（字段存在、空数组语义）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_workspace(&store);
    {
        let mut conn = store.conn.lock().unwrap();
        loop_create_task(&mut conn, "T6-PREQ-MET");
        let r1 = loop_setup_contract(&mut conn, "T6-PREQ-MET", "executor");
        setup_step(&conn, "T6-PREQ-MET", 1, "inspect", "pending", "");
        insert_provider(&conn, "t6-p-closed", "closed");
        insert_decl(
            &conn,
            "T6-PREQ-MET",
            "requires_existing",
            "ref-t6-p-closed",
            "t6-p-closed",
            true,
        );

        // claim 放行：硬依赖满足 → 正常写入 binding。
        let resp = claim_step(
            &mut conn,
            &frozen(),
            &claim_key("req-t6-met"),
            &claim_input("T6-PREQ-MET", 1, &r1),
        )
        .expect("硬依赖满足 claim 应成功");
        assert_eq!(resp["ok"].as_bool(), Some(true));
        let bindings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_step_role_contract_bindings \
                 WHERE task_id = 'T6-PREQ-MET'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bindings, 1, "放行分支必须恰写入 1 条 binding");
    }

    // 投影：依赖满足 → prerequisites==[]。
    let peer = PeerCredential::new_unix(1000, 1000, 1234);
    let resp = store
        .handle_task_status(peer, &serde_json::json!({"task_id": "T6-PREQ-MET"}))
        .unwrap();
    assert_eq!(
        resp["governance"]["prerequisites"],
        serde_json::json!([]),
        "依赖满足时 status 投影 prerequisites 必须为空数组"
    );
    assert_eq!(
        resp["prerequisites"],
        serde_json::json!([]),
        "顶层透传同样为空数组"
    );

    // next_action 同样为空数组（同构）。
    let conn = store.conn.lock().unwrap();
    let next = evaluate_next_action(&conn, "ws-inst-test", "T6-PREQ-MET")
        .expect("next_action 评估应成功");
    assert_eq!(
        next["prerequisites"],
        serde_json::json!([]),
        "next_action 投影 prerequisites 必须为空数组"
    );
}

#[test]
fn prerequisite_gate_disabled_keeps_claim_compatible() {
    // Check 3：capability 关闭态（gate_enabled=false 直测）→ 硬依赖未满足仍放行，
    // claim 行为与存量一致（AC-10 兼容分支端到端）。
    let (_dir, db_path) = temp_db();
    let store = TaskCollabStore::new(&db_path).unwrap();
    seed_workspace(&store);
    {
        let mut conn = store.conn.lock().unwrap();
        loop_create_task(&mut conn, "T6-PREQ-DISABLED");
        let r1 = loop_setup_contract(&mut conn, "T6-PREQ-DISABLED", "executor");
        setup_step(&conn, "T6-PREQ-DISABLED", 1, "inspect", "pending", "");
        insert_provider(&conn, "t6-p-disabled", "open");
        insert_decl(
            &conn,
            "T6-PREQ-DISABLED",
            "requires_existing",
            "ref-t6-p-disabled",
            "t6-p-disabled",
            true,
        );

        // gate_enabled=false：硬依赖未满足不阻断（与存量 claim 行为一致）。
        let resp = claim_step_inner(
            &mut conn,
            &frozen(),
            &claim_key("req-t6-disabled"),
            &claim_input("T6-PREQ-DISABLED", 1, &r1),
            false,
        )
        .expect("gate 关闭时硬依赖未满足不应阻断");
        assert_eq!(resp["ok"].as_bool(), Some(true));
        let bindings: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_step_role_contract_bindings \
                 WHERE task_id = 'T6-PREQ-DISABLED'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bindings, 1, "gate 关闭时 claim 正常写入 binding");
    }
}

#[test]
fn capability_projection_exposes_prerequisite_gate_v1() {
    // 要素 4：capability 投影暴露 prerequisite_gate_v1 三键（name/schema_version/enabled）。
    let projection = capability_projection();
    assert_eq!(
        projection["name"],
        serde_json::json!(CAPABILITY_NAME),
        "capability 投影必须暴露 gate 名"
    );
    assert_eq!(projection["name"], serde_json::json!("prerequisite_gate_v1"));
    assert_eq!(
        projection["schema_version"],
        serde_json::json!(CAPABILITY_SCHEMA_VERSION)
    );
    assert_eq!(projection["enabled"], serde_json::json!(true));
}
