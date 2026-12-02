//! 迁移零丢失属性测试（tasks.md 8.6 / design §8.2 Properties 13、15）
//!
//! Property 13（CP-13）迁移零丢失：随机治理数据集写入旧 schema 库，
//! 经 8.4 编排（split → apply merge → verify → B2）后，非 workspaces 的 G 层
//! 表摘要逐位相等（[`governance_table_digest`]，CP-14 编码等价关系）、行数
//! 相等；`workspaces` 旧行全部存在且旧七列值不变（重复 root 行经 §8.3 合并
//! 变为别名 tombstone，但旧列不触碰）。
//!
//! Property 15（CP-15）外键完整：迁移（含 §8.3 合并应用与悬空补建）后
//! `PRAGMA foreign_key_check` 为空——即使随机数据包含悬空 workspace 引用
//! （M-09 形态），apply 的悬空补建 tombstone 行也会恢复引用完整性。
//!
//! Validates: Requirements 16.2（摘要平价）、16.3（workspaces 例外校验）、
//! 16.4（外键完整）。
//!
//! 随机源：LCG（`seed * 6364136223846793005 + 1442695040888963407`），
//! seed 固定可复现（与 `workspace_merge_props.rs` 同模式）。

use std::path::Path;

use callwarden_core::daemon::identity::git_probe::{RepoIdentity, RepoKind};
use callwarden_core::daemon::identity::path_canon::PathError;
use callwarden_core::daemon::identity::register_decision::EligibilityPolicy;
use callwarden_core::daemon::migration::cli::{run_migrate_stage2_with_env, MigrateStage2Paths};
use callwarden_core::daemon::migration::digest::governance_table_digest;
use callwarden_core::daemon::migration::plan_report::PlanConfirmation;
use callwarden_core::daemon::migration::workspace_merge::MergeEnvironment;
use rusqlite::{Connection, OpenFlags};

// ============================================
// LCG 随机源（seed 固定可复现）
// ============================================

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    /// 随机文本（含 NULL 语义由调用方控制；此处保证 ASCII 可见字符 + 长度变化）
    fn text(&mut self, tag: &str, max_len: usize) -> String {
        let len = 1 + self.below(max_len as u64) as usize;
        let mut s = format!("{tag}-");
        for _ in 0..len {
            // 可见 ASCII 32..126，避开引号避免 SQL 干扰（内容经参数绑定无注入）
            let byte = 32 + self.below(95) as u8;
            s.push(byte as char);
        }
        s
    }
}

// ============================================
// 随机治理数据集 fixture（旧 schema 库）
// ============================================

/// 旧库 G 层子集 DDL（模拟旧 schema 形态；split 按旧 DDL 重建+复制）
const LEGACY_G_DDL: &str = "
CREATE TABLE workspaces (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL,
    created_at REAL NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1,
    description TEXT,
    active_task_id TEXT,
    runtime_policy TEXT NOT NULL DEFAULT 'standard'
);
CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    description TEXT
);
CREATE TABLE task_steps (
    step_id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id),
    seq INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    result TEXT
);
CREATE TABLE task_workspace_bindings (
    binding_id INTEGER PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id),
    workspace_id INTEGER REFERENCES workspaces(id),
    bound_at REAL
);
CREATE TABLE task_events (
    event_id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id),
    event_type TEXT NOT NULL,
    payload TEXT,
    recorded_at REAL NOT NULL
);
CREATE TABLE symbols (symbol_id INTEGER PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE defect_patterns (pattern_id INTEGER PRIMARY KEY, pattern TEXT);
CREATE TABLE token_savings_ledger (id INTEGER PRIMARY KEY, tokens INTEGER);
";

/// 随机 root 模板：git 仓 / temp 残留 / 相对路径（合并语义全覆盖）
const ROOT_TEMPLATES: [&str; 4] = ["C:/repo/main", "C:/repo/other", "C:/temp", "rel"];

/// 写入随机治理数据集；返回 (workspaces 行数, tasks id 列表)。
fn seed_legacy_db(path: &Path, seed: u64) -> (u64, Vec<String>) {
    let mut rng = Lcg(seed ^ 0xA5A5_5A5A_0000_0001);
    let conn = Connection::open(path).unwrap();
    // 悬空引用（M-09 现实形态）只能经关闭 FK 写入；迁移编排的悬空补建负责恢复完整
    conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    conn.execute_batch(LEGACY_G_DDL).unwrap();

    // workspaces：1..=40 行，root 从模板集派生（同 root 重复触发合并）
    let ws_count = 1 + rng.below(40);
    for id in 1..=ws_count {
        let tpl = ROOT_TEMPLATES[rng.below(ROOT_TEMPLATES.len() as u64) as usize];
        let root = match tpl {
            "C:/temp" => format!("C:/temp/ws{seed}_{id}"),
            "rel" => format!("rel{seed}_{id}"),
            other => other.to_string(),
        };
        let is_active: i64 = if rng.below(10) == 0 { 0 } else { 1 };
        let description: Option<String> = if rng.below(4) == 0 {
            None
        } else {
            Some(rng.text("desc", 12))
        };
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, is_active, description)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                id,
                rng.text("ws", 8),
                root,
                rng.below(1_000_000) as f64,
                is_active,
                description
            ],
        )
        .unwrap();
    }

    // tasks：1..=30 行
    let task_count = 1 + rng.below(30);
    let mut task_ids = Vec::new();
    for i in 0..task_count {
        let id = format!("T-{seed}-{i}");
        let status = ["open", "in_progress", "closed"][rng.below(3) as usize];
        let description: Option<String> = if rng.below(3) == 0 {
            None
        } else {
            Some(rng.text("d", 16))
        };
        conn.execute(
            "INSERT INTO tasks (id, title, status, description) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, rng.text("title", 10), status, description],
        )
        .unwrap();
        task_ids.push(id);
    }

    // task_steps：随机 0..=60 行，task_id 有效
    let step_count = rng.below(60);
    for i in 0..step_count {
        let task = &task_ids[rng.below(task_ids.len() as u64) as usize];
        let status = ["pending", "done", "failed"][rng.below(3) as usize];
        let result: Option<String> = if rng.below(3) == 0 {
            None
        } else {
            Some(rng.text("r", 8))
        };
        conn.execute(
            "INSERT INTO task_steps (step_id, task_id, seq, status, result)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![format!("S-{seed}-{i}"), task, rng.below(50), status, result],
        )
        .unwrap();
    }

    // task_workspace_bindings：随机 0..=80 行；~15% 悬空引用（id 9000+，M-09 形态）
    let bind_count = rng.below(80);
    for i in 0..bind_count {
        let task = &task_ids[rng.below(task_ids.len() as u64) as usize];
        let workspace_id: Option<i64> = if rng.below(7) == 0 {
            Some(9000 + rng.below(100) as i64) // 悬空：两源都不存在
        } else {
            Some(rng.below(ws_count) as i64 + 1)
        };
        let bound_at: Option<f64> = if rng.below(4) == 0 {
            None
        } else {
            Some(rng.below(1_000_000) as f64)
        };
        conn.execute(
            "INSERT INTO task_workspace_bindings (binding_id, task_id, workspace_id, bound_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![i, task, workspace_id, bound_at],
        )
        .unwrap();
    }

    // task_events：随机 0..=120 行
    let event_count = rng.below(120);
    for i in 0..event_count {
        let task = &task_ids[rng.below(task_ids.len() as u64) as usize];
        let payload: Option<String> = if rng.below(2) == 0 {
            None
        } else {
            Some(rng.text("p", 20))
        };
        conn.execute(
            "INSERT INTO task_events (event_id, task_id, event_type, payload, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                format!("E-{seed}-{i}"),
                task,
                rng.text("ev", 6),
                payload,
                rng.below(1_000_000) as f64
            ],
        )
        .unwrap();
    }

    // K/H/O 各一行（不迁移，仅验证 K/H/O 禁入与不受影响）
    conn.execute("INSERT INTO symbols VALUES (1, 'foo')", [])
        .unwrap();
    conn.execute("INSERT INTO defect_patterns VALUES (1, 'null-deref')", [])
        .unwrap();
    conn.execute("INSERT INTO token_savings_ledger VALUES (1, 100)", [])
        .unwrap();
    conn.close().unwrap();
    (ws_count, task_ids)
}

/// 写入随机注册表（daemon_workspaces 0..=30 行，root 同模板派生）。
fn seed_registry_db(path: &Path, seed: u64) {
    let mut rng = Lcg(seed ^ 0xB7B7_7B7B_0000_0002);
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE daemon_workspaces (
             workspace_id INTEGER PRIMARY KEY AUTOINCREMENT,
             workspace_instance_id TEXT NOT NULL UNIQUE,
             snapshot_id TEXT,
             owner_uid INTEGER NOT NULL,
             git_remote_url TEXT DEFAULT '',
             git_head_commit_sha TEXT DEFAULT '',
             client_view_root TEXT NOT NULL,
             host_real_root TEXT NOT NULL,
             toolchain_fingerprint TEXT DEFAULT '',
             registered_at REAL NOT NULL,
             last_active_at REAL NOT NULL,
             status TEXT DEFAULT 'active'
         );",
    )
    .unwrap();
    let n = rng.below(30);
    for i in 0..n {
        let tpl = ROOT_TEMPLATES[rng.below(ROOT_TEMPLATES.len() as u64) as usize];
        let root = match tpl {
            "C:/temp" => format!("C:/temp/ws{seed}_reg{i}"),
            "rel" => format!("rel{seed}_reg{i}"),
            other => other.to_string(),
        };
        conn.execute(
            "INSERT INTO daemon_workspaces
             (workspace_id, workspace_instance_id, owner_uid, client_view_root, host_real_root,
              registered_at, last_active_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1.0, 1.0)",
            rusqlite::params![i, format!("inst-{seed}-{i}"), 1000, root, root],
        )
        .unwrap();
    }
    conn.close().unwrap();
}

// ============================================
// 测试环境（与 cli.rs 同模式：规范化恒等 + fixture 探测）
// ============================================

fn make_env() -> MergeEnvironment<'static> {
    // Box::leak 实现 'static（测试专用；集成测试进程短生命周期，泄漏无影响）
    let policy: &'static EligibilityPolicy = Box::leak(Box::new(EligibilityPolicy {
        temp_dirs: vec!["C:/temp".to_string()],
        program_dirs: vec![],
        data_root: "C:/data_root".to_string(),
    }));
    let canon: &'static dyn Fn(&str) -> Result<String, PathError> =
        &*Box::leak(Box::new(move |s: &str| Ok(s.to_string()))
            as Box<dyn Fn(&str) -> Result<String, PathError>>);
    let exists_fn: &'static dyn Fn(&str) -> bool = &*Box::leak(Box::new(move |root: &str| {
        ROOT_TEMPLATES.iter().any(|t| root.starts_with(t)) || root.starts_with("C:/temp/ws")
    }) as Box<dyn Fn(&str) -> bool>);
    let identify_fn: &'static dyn Fn(&str) -> Result<RepoIdentity, PathError> =
        &*Box::leak(Box::new(move |root: &str| {
            if root.starts_with("C:/repo/") {
                Ok(RepoIdentity {
                    kind: RepoKind::Git,
                    identity_key: format!("git:{}", root),
                    toplevel: Some(root.to_string()),
                    common_dir: Some(format!("{root}/.git")),
                    git_dir: Some(format!("{root}/.git")),
                    superproject: None,
                    head_commit: None,
                    head_ref: None,
                    hash_algo: None,
                    origin_key: None,
                })
            } else {
                Err(PathError::new("E_TEST_PROBE", "fixture"))
            }
        })
            as Box<dyn Fn(&str) -> Result<RepoIdentity, PathError>>);
    MergeEnvironment {
        policy,
        canonicalize: canon,
        exists: exists_fn,
        identify: identify_fn,
    }
}

fn paths_of(dir: &tempfile::TempDir, tag: &str) -> MigrateStage2Paths {
    MigrateStage2Paths {
        legacy_path: dir.path().join(format!("legacy-{tag}.db")),
        registry_path: dir.path().join(format!("registry-{tag}.db")),
        governance_path: dir.path().join(format!("governance-{tag}.db")),
        b2_path: dir.path().join(format!("b2-{tag}.db")),
    }
}

fn ro_conn(path: &Path) -> Connection {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap()
}

/// 非 workspaces 的 G 层表清单（fixture 覆盖面）
const CHECK_TABLES: [&str; 4] = [
    "tasks",
    "task_steps",
    "task_workspace_bindings",
    "task_events",
];

// ============================================
// Property 13（CP-13）：迁移零丢失
// ============================================

#[test]
fn cp13_migration_zero_loss_random_datasets() {
    let seeds: [u64; 5] = [1, 42, 0xC0FFEE, 7, 0xDEAD_BEEF];
    for seed in seeds {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_of(&dir, &seed.to_string());
        let (ws_count, _tasks) = seed_legacy_db(&paths.legacy_path, seed);
        seed_registry_db(&paths.registry_path, seed);

        let env = make_env();
        let report = run_migrate_stage2_with_env(&paths, &confirmed(), &ok_probe(), &env)
            .unwrap_or_else(|e| panic!("seed {seed} 编排失败: {e}"));

        // 8.2 校验全过（Req 16.2/16.3 的编排内断言）
        assert!(report.verify_passed, "seed {seed} verify 未通过");

        // 独立复核：非 workspaces G 表摘要逐位相等（CP-13）
        let legacy = ro_conn(&paths.legacy_path);
        let gov = ro_conn(&paths.governance_path);
        for table in CHECK_TABLES {
            let d1 = governance_table_digest(&legacy, table)
                .unwrap_or_else(|e| panic!("seed {seed} 旧库 {table} 摘要失败: {e}"));
            let d2 = governance_table_digest(&gov, table)
                .unwrap_or_else(|e| panic!("seed {seed} 治理库 {table} 摘要失败: {e}"));
            assert_eq!(d1, d2, "seed {seed} 表 {table} 摘要不平价（零丢失破坏）");
        }

        // workspaces：旧行全部存在且旧七列值不变（Req 16.3）
        let mut stmt = legacy.prepare("SELECT id, name, root_path, created_at, is_active, description, active_task_id, runtime_policy FROM workspaces").unwrap();
        let legacy_rows: Vec<(
            i64,
            String,
            String,
            f64,
            i64,
            Option<String>,
            Option<String>,
            String,
        )> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(legacy_rows.len() as u64, ws_count, "seed {seed} 旧行数不符");
        for row in &legacy_rows {
            let (id, name, root, created, active, desc, active_task, policy) = row;
            let (n2, r2, c2, a2, d2, t2, p2): (String, String, f64, i64, Option<String>, Option<String>, String) = gov
                .query_row(
                    "SELECT name, root_path, created_at, is_active, description, active_task_id, runtime_policy FROM workspaces WHERE id = ?1",
                    rusqlite::params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                )
                .unwrap_or_else(|e| panic!("seed {seed} 旧行 #{id} 丢失: {e}"));
            assert_eq!(
                (&n2, &r2, &c2, &a2, &d2, &t2, &p2),
                (name, root, created, active, desc, active_task, policy),
                "seed {seed} 旧行 #{id} 旧列漂移"
            );
        }
        drop(stmt);
        // 连接随作用域结束关闭；tempdir 清理文件
    }
}

// ============================================
// Property 15（CP-15）：外键完整
// ============================================

#[test]
fn cp15_foreign_keys_intact_after_migration_with_dangling_refs() {
    // 数据集含悬空 workspace 引用（M-09 形态），编排含悬空补建（Req 17.5）
    let seeds: [u64; 3] = [11, 22, 33];
    for seed in seeds {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_of(&dir, &seed.to_string());
        seed_legacy_db(&paths.legacy_path, seed);
        seed_registry_db(&paths.registry_path, seed);

        let report = run_migrate_stage2_with_env(&paths, &confirmed(), &ok_probe(), &make_env())
            .unwrap_or_else(|e| panic!("seed {seed} 编排失败: {e}"));
        assert!(report.verify_passed);

        let gov = ro_conn(&paths.governance_path);
        let violations: Vec<String> = {
            let mut stmt = gov.prepare("PRAGMA foreign_key_check").unwrap();
            let it = stmt
                .query_map([], |r| {
                    Ok(format!(
                        "{} row {:?}",
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<i64>>(1)?
                    ))
                })
                .unwrap();
            it.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert!(
            violations.is_empty(),
            "seed {seed} 外键完整性破坏（CP-15）: {violations:?}"
        );
    }
}

// ============================================
// 辅助函数
// ============================================

fn confirmed() -> PlanConfirmation {
    PlanConfirmation::Confirmed {
        confirmed_by: "cp13-cp15-test".to_string(),
        note: "零丢失属性测试".to_string(),
    }
}

fn ok_probe() -> impl Fn() -> Result<(), String> {
    || Ok(())
}
