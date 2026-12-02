//! 增量导回属性测试（tasks.md 10.4 / Property 23 / CP-23）
//!
//! **Property 23: 增量导回后治理表摘要一致（CP-23）**——Validates Requirements
//! 18.4、18.6、18.7；迭代次数 ≥ 100（Req 19.5，migration-fixture 属性）。
//!
//! 对每个生成的场景：
//!
//! 1. 生成 base（B2 等价）与 cur（governance.db 等价）：混合主键表
//!    （`tasks`/`task_steps`，含外键依赖）、多重集表（`task_events`）与
//!    `workspaces`（全形态治理 schema vs 旧七列 schema，含 tombstone）；
//! 2. 在 cur 上应用窗口内写入（插入/更新/删除/份数增减，保持模型与库一致）；
//! 3. `export_governance_delta(base, cur)` 导出增量；
//! 4. 旧库 = base 副本、阶段 0 备份 = base 副本，`import_governance_delta` 导回；
//! 5. 断言（Req 18.4/18.6/18.7）：
//!    - 导入报告 `passed == true`；
//!    - 除 `workspaces` 外每表 `governance_table_digest(old) == digest(cur)`；
//!    - `workspaces` 七旧列投影多重集与 cur（排除 tombstone）一致；
//!    - `PRAGMA foreign_key_check` 为空；
//!    - 原主键值保留（插入行的键在旧库中存在）。

use std::path::PathBuf;

use callwarden_core::daemon::data_root::now_unix_secs;
use callwarden_core::daemon::migration::delta_export::{
    export_governance_delta_with_tables, DELTA_EXCLUDED_TABLES,
};
use callwarden_core::daemon::migration::delta_import::import_governance_delta;
use callwarden_core::daemon::migration::digest::governance_table_digest;
use rusqlite::types::Value as SqlValue;
use rusqlite::Connection;

// ============================================
// LCG 随机源（seed 固定可复现，同 migration_zero_loss.rs）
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
    fn text(&mut self, tag: &str, max_len: usize) -> String {
        let len = 1 + self.below(max_len as u64) as usize;
        let mut s = format!("{tag}-");
        for _ in 0..len {
            let byte = 32 + self.below(95) as u8;
            s.push(byte as char);
        }
        s
    }
}

// ============================================
// 值生成
// ============================================

/// 随机 SQL 值（混合 INTEGER / TEXT / REAL / BLOB / NULL）。
fn gen_value(rng: &mut Lcg, tag: &str, i: usize) -> SqlValue {
    match rng.below(5) {
        0 => SqlValue::Null,
        1 => SqlValue::Integer(rng.below(1000) as i64),
        2 => SqlValue::Real(rng.below(10000) as f64 / 8.0),
        3 => SqlValue::Text(rng.text(tag, 8)),
        _ => SqlValue::Blob(vec![
            (rng.below(256) as u8),
            (rng.below(256) as u8),
            i as u8,
        ]),
    }
}

/// 表描述。
struct TableSpec {
    name: String,
    /// 主键表（true）或无主键多重集表（false）
    pk: bool,
    /// 非键列数（主键表另含 id 列）
    extra_cols: usize,
}

/// 行值（主键表：[id, extras...]；多重集表：[extras...]）。
type Row = Vec<SqlValue>;

// ============================================
// 场景生成与应用
// ============================================

/// 主键表模型：key → 行值（含键）。
struct PkModel {
    rows: std::collections::BTreeMap<i64, Row>,
}

/// 多重集表模型：整行 → 份数（用编码字符串做键，保留插入序无意义）。
struct MultisetModel {
    rows: std::collections::BTreeMap<String, (Row, u64)>,
}

/// 生成表的 DDL（base 与 cur 同 schema）。
fn table_ddl(spec: &TableSpec) -> String {
    if spec.pk {
        let mut cols = vec!["id INTEGER PRIMARY KEY".to_string()];
        for i in 0..spec.extra_cols {
            cols.push(format!("c{i}"));
        }
        format!("CREATE TABLE {} ({});", spec.name, cols.join(", "))
    } else {
        let cols = (0..spec.extra_cols)
            .map(|i| format!("c{i}"))
            .collect::<Vec<_>>();
        format!("CREATE TABLE {} ({});", spec.name, cols.join(", "))
    }
}

/// 把行写入库（参数绑定）。
fn insert_row(conn: &Connection, spec: &TableSpec, row: &Row) {
    let cols: Vec<String> = if spec.pk {
        let mut c = vec!["id".to_string()];
        c.extend((0..spec.extra_cols).map(|i| format!("c{i}")));
        c
    } else {
        (0..spec.extra_cols).map(|i| format!("c{i}")).collect()
    };
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        spec.name,
        cols.join(", "),
        (1..=cols.len())
            .map(|k| format!("?{k}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    conn.execute(&sql, rusqlite::params_from_iter(row.iter()))
        .expect("写入行");
}

/// 删除主键行（cur 侧窗口内删除）。
fn delete_pk_row(conn: &Connection, spec: &TableSpec, id: i64) {
    conn.execute(
        &format!("DELETE FROM {} WHERE id = ?1", spec.name),
        rusqlite::params![id],
    )
    .expect("删除主键行");
}

/// 更新主键行某个非键列（cur 侧窗口内更新）。
fn update_pk_col(conn: &Connection, spec: &TableSpec, id: i64, col_index: usize, value: &SqlValue) {
    let col = format!("c{col_index}");
    conn.execute(
        &format!("UPDATE {} SET {} = ?1 WHERE id = ?2", spec.name, col),
        rusqlite::params![value, id],
    )
    .expect("更新主键行");
}

/// 删除多重集表的一份匹配行。
fn delete_one_multiset(conn: &Connection, spec: &TableSpec, row: &Row) {
    let cols = (0..spec.extra_cols)
        .map(|i| format!("c{i}"))
        .collect::<Vec<_>>();
    let where_clause = cols
        .iter()
        .map(|c| format!("{c} IS ?"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let n = conn
        .execute(
            &format!(
                "DELETE FROM {} WHERE rowid IN (SELECT rowid FROM {} WHERE {} LIMIT 1)",
                spec.name, spec.name, where_clause
            ),
            rusqlite::params_from_iter(row.iter()),
        )
        .expect("删除多重集一份");
    assert_eq!(n, 1, "多重集删除必须恰好删掉一份");
}

/// 场景：所有表 + 模型 + workspaces 开关。
struct Scenario {
    tables: Vec<TableSpec>,
    pk_models: Vec<PkModel>,
    multiset_models: Vec<MultisetModel>,
    include_workspaces: bool,
}

/// 生成一个场景：建 base/cur 两库、写 base 数据、对 cur 应用窗口内写入。
/// 返回 (dir, base_path, cur_path, tables)。
fn build_scenario(seed: u64) -> (tempfile::TempDir, PathBuf, PathBuf, Vec<TableSpec>) {
    let mut rng = Lcg(seed);
    let dir = tempfile::tempdir().expect("临时目录");
    let base_path = dir.path().join("b2.db");
    let cur_path = dir.path().join("governance.db");

    // 表集合：主键表对（tasks→task_steps 外键依赖）+ 多重集表数量随机
    let mut tables = vec![
        TableSpec {
            name: "tasks".to_string(),
            pk: true,
            extra_cols: 1 + rng.below(3) as usize,
        },
        TableSpec {
            name: "task_steps".to_string(),
            pk: true,
            extra_cols: 1 + rng.below(2) as usize,
        },
    ];
    for k in 0..(1 + rng.below(2)) {
        tables.push(TableSpec {
            name: format!("task_events{k}"),
            pk: false,
            extra_cols: 1 + rng.below(3) as usize,
        });
    }
    let include_workspaces = rng.below(3) == 0;

    let ddl = tables.iter().map(table_ddl).collect::<Vec<_>>().join("\n");
    let ws_governance_ddl = "CREATE TABLE workspaces (
        id INTEGER PRIMARY KEY, name TEXT, root_path TEXT, created_at INTEGER,
        is_active INTEGER, description TEXT, active_task_id INTEGER, runtime_policy TEXT,
        repo_id INTEGER, canonical_root TEXT DEFAULT '', display_root TEXT DEFAULT '',
        git_dir TEXT, scope_prefix TEXT DEFAULT '', head_ref TEXT,
        base_snapshot_id INTEGER, workspace_instance_id TEXT,
        kind TEXT NOT NULL DEFAULT 'checkout', status TEXT NOT NULL DEFAULT 'active',
        alias_of INTEGER, last_active_at REAL NOT NULL DEFAULT 0);";
    let ws_legacy_ddl = ""; // 旧七列 DDL 仅在导回端断言投影时使用（旧库由 base 副本转换场景单独覆盖于单测）

    let mut base = Connection::open(&base_path).expect("base");
    base.execute_batch(&ddl).expect("base 建表");
    if include_workspaces {
        base.execute_batch(ws_governance_ddl)
            .expect("base workspaces");
    }
    let cur = Connection::open(&cur_path).expect("cur");
    cur.execute_batch(&ddl).expect("cur 建表");
    if include_workspaces {
        cur.execute_batch(ws_governance_ddl)
            .expect("cur workspaces");
    }

    // ---- base 数据 + cur 同步（模型驱动）----
    let mut pk_models: Vec<PkModel> = Vec::new();
    let mut multiset_models: Vec<MultisetModel> = Vec::new();
    let mut next_task_id: i64 = 1;

    for (index, spec) in tables.iter().enumerate() {
        let row_count = 1 + rng.below(6);
        if spec.pk {
            let mut model = PkModel {
                rows: std::collections::BTreeMap::new(),
            };
            let mut next_id: i64 = 1;
            if spec.name == "task_steps" {
                // 子表行引用 tasks 现有父行
                let parent_ids: Vec<i64> = pk_models[0].rows.keys().copied().collect();
                for _ in 0..row_count {
                    if parent_ids.is_empty() {
                        break;
                    }
                    let parent = parent_ids[rng.below(parent_ids.len() as u64) as usize];
                    let mut row = vec![SqlValue::Integer(next_id)];
                    // 第一列 = task_id（FK），其余随机
                    row.push(SqlValue::Integer(parent));
                    for i in 1..spec.extra_cols {
                        row.push(gen_value(&mut rng, &spec.name, i));
                    }
                    insert_row(&base, spec, &row);
                    insert_row(&cur, spec, &row);
                    model.rows.insert(next_id, row);
                    next_id += 1;
                }
            } else {
                for _ in 0..row_count {
                    let mut row = vec![SqlValue::Integer(next_id)];
                    for i in 0..spec.extra_cols {
                        row.push(gen_value(&mut rng, &spec.name, i));
                    }
                    insert_row(&base, spec, &row);
                    insert_row(&cur, spec, &row);
                    model.rows.insert(next_id, row);
                    next_id += 1;
                }
                if index == 0 {
                    next_task_id = next_id;
                }
            }
            pk_models.push(model);
        } else {
            let mut model = MultisetModel {
                rows: std::collections::BTreeMap::new(),
            };
            for _ in 0..row_count {
                let row: Row = (0..spec.extra_cols)
                    .map(|i| gen_value(&mut rng, &spec.name, i))
                    .collect();
                let copies = 1 + rng.below(2);
                let key = row_encoding(&row);
                for _ in 0..copies {
                    insert_row(&base, spec, &row);
                    insert_row(&cur, spec, &row);
                }
                let entry = model.rows.entry(key).or_insert_with(|| (row, 0));
                entry.1 += copies;
            }
            multiset_models.push(model);
        }
    }

    // workspaces：base 写一行
    if include_workspaces {
        base.execute_batch(
            "INSERT INTO workspaces (id, name, root_path, created_at, is_active)
             VALUES (1, 'w-base', 'C:/w', 1, 1);",
        )
        .expect("base workspaces 写入");
        cur.execute_batch(
            "INSERT INTO workspaces (id, name, root_path, created_at, is_active)
             VALUES (1, 'w-base', 'C:/w', 1, 1);",
        )
        .expect("cur workspaces 写入");
    }

    // ---- 窗口内写入（只改 cur；模型同步维护）----
    let ops = 3 + rng.below(6);
    for _ in 0..ops {
        let choice = rng.below(6);
        match choice {
            // 主键表插入新行
            0 | 1 => {
                let pi = rng.below(pk_models.len() as u64) as usize;
                let spec = &tables[pi];
                // 先取父键集合（task_steps 引用 tasks），再做可变借用
                let parent_ids: Vec<i64> = if spec.name == "task_steps" {
                    pk_models[0].rows.keys().copied().collect()
                } else {
                    Vec::new()
                };
                let model = &mut pk_models[pi];
                if spec.name == "task_steps" {
                    // 引用 tasks 现有父行
                    if parent_ids.is_empty() {
                        continue;
                    }
                    let parent = parent_ids[rng.below(parent_ids.len() as u64) as usize];
                    let next_id = model.rows.keys().next_back().copied().unwrap_or(0) + 1;
                    let mut row = vec![SqlValue::Integer(next_id), SqlValue::Integer(parent)];
                    for i in 1..spec.extra_cols {
                        row.push(gen_value(&mut rng, &spec.name, i));
                    }
                    insert_row(&cur, spec, &row);
                    model.rows.insert(next_id, row);
                } else {
                    let next_id = model.rows.keys().next_back().copied().unwrap_or(0) + 1;
                    let mut row = vec![SqlValue::Integer(next_id)];
                    for i in 0..spec.extra_cols {
                        row.push(gen_value(&mut rng, &spec.name, i));
                    }
                    insert_row(&cur, spec, &row);
                    model.rows.insert(next_id, row);
                    let _ = next_task_id;
                }
            }
            // 主键表更新非键列
            2 => {
                let pi = rng.below(pk_models.len() as u64) as usize;
                let spec = &tables[pi];
                let model = &mut pk_models[pi];
                if model.rows.is_empty() || spec.extra_cols == 0 {
                    continue;
                }
                let ids: Vec<i64> = model.rows.keys().copied().collect();
                let id = ids[rng.below(ids.len() as u64) as usize];
                let col_index = rng.below(spec.extra_cols as u64) as usize;
                let value = gen_value(&mut rng, &spec.name, col_index);
                update_pk_col(&cur, spec, id, col_index, &value);
                model.rows.get_mut(&id).unwrap()[1 + col_index] = value;
            }
            // 主键表删除（task_steps 先删引用行；tasks 删除时先删其子行）
            3 => {
                let pi = rng.below(pk_models.len() as u64) as usize;
                let spec = &tables[pi];
                if spec.name == "tasks" {
                    // 删父行：先删引用它的子行
                    let parent_ids: Vec<i64> = pk_models[0].rows.keys().copied().collect();
                    if parent_ids.is_empty() {
                        continue;
                    }
                    let parent = parent_ids[rng.below(parent_ids.len() as u64) as usize];
                    let child_spec = &tables[1];
                    let child_model = &mut pk_models[1];
                    let to_delete: Vec<i64> = child_model
                        .rows
                        .iter()
                        .filter(|(_, row)| row[1] == SqlValue::Integer(parent))
                        .map(|(id, _)| *id)
                        .collect();
                    for id in to_delete {
                        let row = child_model.rows.remove(&id).expect("子行存在");
                        delete_pk_row(&cur, child_spec, id);
                        let _ = row;
                    }
                    delete_pk_row(&cur, spec, parent);
                    pk_models[0].rows.remove(&parent);
                } else {
                    let model = &mut pk_models[pi];
                    if model.rows.is_empty() {
                        continue;
                    }
                    let ids: Vec<i64> = model.rows.keys().copied().collect();
                    let id = ids[rng.below(ids.len() as u64) as usize];
                    delete_pk_row(&cur, spec, id);
                    model.rows.remove(&id);
                }
            }
            // 多重集表插入（新行或追加份数）
            4 => {
                let mi = rng.below(multiset_models.len() as u64) as usize;
                let spec = &tables[tables.len() - multiset_models.len() + mi];
                let model = &mut multiset_models[mi];
                if rng.below(2) == 0 && !model.rows.is_empty() {
                    // 追加既有行的份数
                    let keys: Vec<String> = model.rows.keys().cloned().collect();
                    let key = keys[rng.below(keys.len() as u64) as usize].clone();
                    let row = model.rows.get(&key).expect("行存在").0.clone();
                    insert_row(&cur, spec, &row);
                    model.rows.get_mut(&key).expect("行存在").1 += 1;
                } else {
                    let row: Row = (0..spec.extra_cols)
                        .map(|i| gen_value(&mut rng, &spec.name, i))
                        .collect();
                    insert_row(&cur, spec, &row);
                    let key = row_encoding(&row);
                    model.rows.entry(key).or_insert_with(|| (row, 0)).1 += 1;
                }
            }
            // 多重集表删除一份
            _ => {
                let mi = rng.below(multiset_models.len() as u64) as usize;
                let spec = &tables[tables.len() - multiset_models.len() + mi];
                let model = &mut multiset_models[mi];
                if model.rows.is_empty() {
                    continue;
                }
                let keys: Vec<String> = model.rows.keys().cloned().collect();
                let key = keys[rng.below(keys.len() as u64) as usize].clone();
                {
                    let entry = model.rows.get(&key).expect("行存在");
                    if entry.1 == 0 {
                        continue;
                    }
                }
                let row = model.rows.get(&key).expect("行存在").0.clone();
                delete_one_multiset(&cur, spec, &row);
                let entry = model.rows.get_mut(&key).expect("行存在");
                entry.1 -= 1;
                if entry.1 == 0 {
                    model.rows.remove(&key);
                }
            }
        }
    }

    // workspaces 窗口内写入：更新 + 非 tombstone 插入 + tombstone 插入
    if include_workspaces {
        cur.execute_batch(
            "UPDATE workspaces SET name = 'w-window' WHERE id = 1;
             INSERT INTO workspaces (id, name, root_path, created_at, is_active)
             VALUES (2, 'w-new', 'C:/w2', 2, 1);
             INSERT INTO workspaces (id, name, root_path, created_at, is_active)
             VALUES (3, 'w-tomb', 'C:/tomb', 3, 0);
             UPDATE workspaces SET kind = 'tombstone', status = 'tombstone' WHERE id = 3;",
        )
        .expect("cur workspaces 窗口写入");
    }

    let _ = now_unix_secs(); // 锚定依赖（同 10.1-10.3 的时钟入口）
    (dir, base_path, cur_path, tables)
}

/// 行编码（多重集模型键；与导入端多重集删除语义对齐）。
fn row_encoding(row: &[SqlValue]) -> String {
    row.iter()
        .map(|v| match v {
            SqlValue::Null => "N".to_string(),
            SqlValue::Integer(i) => format!("I{i}"),
            SqlValue::Real(f) => format!("R{:?}", f),
            SqlValue::Text(t) => format!("T{t}"),
            SqlValue::Blob(b) => format!(
                "B{}",
                b.iter().map(|x| format!("{x:02x}")).collect::<String>()
            ),
        })
        .collect::<Vec<_>>()
        .join("\u{1}")
}

// ============================================
// Property 23（CP-23）
// ============================================

fn run_one_iteration(seed: u64) {
    let (_dir, base_path, cur_path, tables) = build_scenario(seed);
    let include_workspaces = tables.len() > 0
        && Connection::open(&base_path)
            .and_then(|c| {
                c.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='workspaces'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
            })
            .map(|n| n > 0)
            .unwrap_or(false);

    let mut table_names: Vec<String> = tables.iter().map(|t| t.name.clone()).collect();
    if include_workspaces {
        table_names.push("workspaces".to_string());
    }
    let delta =
        export_governance_delta_with_tables(&base_path, &cur_path, &|| Ok(()), &table_names)
            .expect("导出增量必须成功");

    // 旧库与阶段 0 备份 = base 副本（哈希必然一致）
    let legacy_path = _dir.path().join("legacy.db");
    let stage0_path = _dir.path().join("stage0.db");
    let pre_import_path = _dir.path().join("pre-import.db");
    std::fs::copy(&base_path, &legacy_path).expect("复制旧库");
    // 旧库的 workspaces 必须是旧七列形态（旧模型无治理追加列/tombstone 概念）
    if include_workspaces {
        let legacy = Connection::open(&legacy_path).expect("打开旧库");
        legacy
            .execute_batch(
                "CREATE TABLE workspaces_old7 (
                    id INTEGER PRIMARY KEY, name TEXT, root_path TEXT, created_at INTEGER,
                    is_active INTEGER, description TEXT, active_task_id INTEGER, runtime_policy TEXT);
                 INSERT INTO workspaces_old7
                    SELECT id, name, root_path, created_at, is_active,
                           description, active_task_id, runtime_policy FROM workspaces;
                 DROP TABLE workspaces;
                 ALTER TABLE workspaces_old7 RENAME TO workspaces;",
            )
            .expect("旧库 workspaces 转旧形态");
    }
    std::fs::copy(&legacy_path, &stage0_path).expect("复制阶段 0 备份");

    let report = import_governance_delta(
        &legacy_path,
        &stage0_path,
        &pre_import_path,
        &cur_path,
        &delta,
        &|| Ok(()),
    )
    .expect("导回必须不返回应用错误");

    // CP-23 断言 1：整体通过（含 FK 检查为空）
    assert!(
        report.passed,
        "seed {seed}: 导回必须整体通过: {}",
        report.summary()
    );
    assert!(
        report.foreign_key_check_empty,
        "seed {seed}: FK 检查必须为空"
    );

    // CP-23 断言 2：除 workspaces 外每表摘要一致（Req 18.7）
    let old = Connection::open(&legacy_path).expect("重开旧库");
    let cur_conn = Connection::open_with_flags(
        &cur_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_URI
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .expect("重开治理库");
    for spec in &tables {
        if spec.name == "workspaces" {
            continue;
        }
        let old_digest = governance_table_digest(&old, &spec.name)
            .unwrap_or_else(|e| panic!("seed {seed}: 旧库摘要失败 {e}"));
        let cur_digest = governance_table_digest(&cur_conn, &spec.name)
            .unwrap_or_else(|e| panic!("seed {seed}: 治理库摘要失败 {e}"));
        assert_eq!(
            old_digest.sha256, cur_digest.sha256,
            "seed {seed}: 表 {} 导回后摘要必须一致",
            spec.name
        );
    }

    // CP-23 断言 3：workspaces 七旧列投影一致（Req 18.7，导入报告已核验）
    if include_workspaces {
        assert_eq!(
            report.workspaces_check.matched,
            Some(true),
            "seed {seed}: workspaces 投影必须一致: {:?}",
            report.workspaces_check
        );
        assert_eq!(
            report.workspaces_check.tombstone_skipped, 1,
            "seed {seed}: 窗口内新增 tombstone 必须恰好跳过 1 行"
        );
    }

    // CP-23 断言 4：原主键值保留（Req 18.6）——插入行的键在旧库中存在
    for (delta_table, spec) in delta.tables.iter().zip(tables.iter()) {
        if spec.pk && spec.name != "workspaces" {
            // delta.columns 为排序后列名，id 位置按列名定位
            let id_pos = delta_table
                .columns
                .iter()
                .position(|c| c == "id")
                .expect("主键表必有 id 列");
            for row in &delta_table.inserted {
                let id = match &row[id_pos] {
                    callwarden_core::daemon::migration::delta_export::DeltaValue::Int(i) => *i,
                    other => panic!("seed {seed}: 主键必须为整数: {other:?}"),
                };
                let present: i64 = old
                    .query_row(
                        &format!("SELECT COUNT(*) FROM {} WHERE id = ?1", spec.name),
                        rusqlite::params![id],
                        |r| r.get(0),
                    )
                    .expect("查询插入行");
                assert_eq!(
                    present, 1,
                    "seed {seed}: 表 {} 插入行 id={id} 必须以原主键写入旧库",
                    spec.name
                );
            }
        }
    }

    // 防御性断言：排除表绝不出现在增量（Req 18.4）
    for delta_table in &delta.tables {
        assert!(
            !DELTA_EXCLUDED_TABLES.contains(&delta_table.table.as_str()),
            "seed {seed}: 排除表 {} 不得进入增量",
            delta_table.table
        );
    }
}

/// **Property 23（CP-23）**：100 个独立 seed 场景，全部满足
/// 「增量导回后治理表摘要一致」（Req 19.5 迭代数下限）。
#[test]
fn property23_delta_roundtrip_digest_consistency() {
    for seed in 1..=100u64 {
        run_one_iteration(seed);
    }
}
