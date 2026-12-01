//! 治理表摘要属性测试（tasks.md 1.13 / Property 14 / CP-14，Requirements 16.1、16.2）
//!
//! 被测对象：`callwarden_core::daemon::migration::digest::governance_table_digest`。
//!
//! CP-14 要求「摘要与物理布局无关」，等价于四条性质：
//!
//! 1. **行序无关**：同样的行，插入顺序（以及由删除/重插造成的 rowid 重编号）不同，摘要相同；
//! 2. **页布局无关**：`VACUUM` 前后摘要相同；
//! 3. **列声明顺序无关**：列名集合相同、内容相同时摘要相同；
//! 4. **内容敏感**：任一值或行数变化，摘要必须变化（否则「零丢失」校验形同虚设）。
//!
//! 本文件不引入 proptest 依赖（`Cargo.toml` 不在本 step 白名单），改为固定种子的
//! 确定性伪随机生成器 + 多轮迭代：失败时可按种子与迭代号复现。

use rusqlite::types::Value;
use rusqlite::{params, Connection};
use tempfile::TempDir;

use callwarden_core::daemon::migration::digest::{governance_table_digest, TableDigest};

/// 确定性线性同余伪随机数（失败可复现，无需外部依赖）
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(2862933555777941757).wrapping_add(3037000493))
    }

    fn next_u64(&mut self) -> u64 {
        // Numerical Recipes LCG 常量
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn below(&mut self, upper: u64) -> u64 {
        if upper == 0 {
            0
        } else {
            self.next_u64() % upper
        }
    }

    /// 覆盖五种存储类的随机值（untyped 列，保留原始类型）
    fn value(&mut self) -> Value {
        match self.below(5) {
            0 => Value::Null,
            1 => Value::Integer(self.below(2_000) as i64 - 1_000),
            2 => Value::Real(self.below(1_000) as f64 / 8.0),
            3 => Value::Text(format!("t{}", self.below(50))),
            _ => {
                let len = 1 + self.below(4) as usize;
                Value::Blob(vec![self.below(256) as u8; len])
            }
        }
    }
}

/// 生成一行三列随机值
fn random_row(rng: &mut Lcg) -> [Value; 3] {
    [rng.value(), rng.value(), rng.value()]
}

/// 建两张列声明顺序不同、列名集合相同的表
fn create_tables(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE t_forward (a, b, c);
         CREATE TABLE t_reverse (c, a, b);",
    )
    .expect("建表");
}

/// 按给定顺序写入行
fn insert_rows(conn: &Connection, table: &str, rows: &[[Value; 3]]) {
    for row in rows {
        conn.execute(
            &format!("INSERT INTO {table} (a, b, c) VALUES (?1, ?2, ?3)"),
            params![row[0], row[1], row[2]],
        )
        .expect("写入行");
    }
}

fn digest(conn: &Connection, table: &str) -> TableDigest {
    governance_table_digest(conn, table).expect("摘要必须成功")
}

/// 性质 1 + 3：行序、rowid 重编号、列声明顺序都不影响摘要（多轮随机）
#[test]
fn digest_is_independent_of_row_order_and_column_declaration() {
    for seed in 0..12u64 {
        let mut rng = Lcg::new(seed);
        let row_count = rng.below(9) as usize;
        let rows: Vec<[Value; 3]> = (0..row_count).map(|_| random_row(&mut rng)).collect();

        let conn = Connection::open_in_memory().expect("内存库");
        create_tables(&conn);

        insert_rows(&conn, "t_forward", &rows);
        let forward = digest(&conn, "t_forward");

        // 逆序插入，并在最前面插一条哨兵行后删除，制造 rowid 空洞（1 号位置空出）
        conn.execute(
            "INSERT INTO t_reverse (a, b, c) VALUES (?1, ?1, ?1)",
            params![Value::Blob(vec![0xAB, 0xCD])],
        )
        .expect("写哨兵行");
        let mut reversed = rows.clone();
        reversed.reverse();
        insert_rows(&conn, "t_reverse", &reversed);
        conn.execute_batch("DELETE FROM t_reverse WHERE rowid = 1;")
            .expect("删除哨兵行");
        let reverse = digest(&conn, "t_reverse");

        assert_eq!(
            forward.sha256, reverse.sha256,
            "seed={seed}：行序/rowid/列声明顺序不得影响摘要"
        );
        assert_eq!(forward.row_count, reverse.row_count, "seed={seed}：行数必须一致");
        assert_eq!(forward.row_count, rows.len() as u64);
    }
}

/// 性质 2：VACUUM（页布局重写）前后摘要相同
#[test]
fn digest_is_independent_of_page_layout() {
    let dir = TempDir::new().expect("临时目录");
    let path = dir.path().join("layout.db");
    let conn = Connection::open(&path).expect("文件库");
    create_tables(&conn);

    let mut rng = Lcg::new(7);
    let rows: Vec<[Value; 3]> = (0..25).map(|_| random_row(&mut rng)).collect();
    insert_rows(&conn, "t_forward", &rows);
    // 制造大量空闲页
    conn.execute_batch("DELETE FROM t_forward WHERE rowid % 3 = 0;")
        .expect("删除部分行");

    let before = digest(&conn, "t_forward");
    conn.execute_batch("VACUUM").expect("VACUUM");
    let after = digest(&conn, "t_forward");

    assert_eq!(before.sha256, after.sha256, "VACUUM 不得改变摘要");
    assert_eq!(before.row_count, after.row_count);
}

/// 性质 2 补充：关闭连接再打开（模拟 daemon 重启）后摘要不变
#[test]
fn digest_survives_reopen() {
    let dir = TempDir::new().expect("临时目录");
    let path = dir.path().join("reopen.db");

    let first = {
        let conn = Connection::open(&path).expect("文件库");
        create_tables(&conn);
        let mut rng = Lcg::new(99);
        let rows: Vec<[Value; 3]> = (0..15).map(|_| random_row(&mut rng)).collect();
        insert_rows(&conn, "t_forward", &rows);
        digest(&conn, "t_forward")
    };

    let second = {
        let conn = Connection::open(&path).expect("重新打开");
        digest(&conn, "t_forward")
    };

    assert_eq!(first, second, "重启不得改变摘要");
}

/// 性质 4：值变化必须改变摘要；行数变化必须改变摘要
#[test]
fn digest_changes_when_content_changes() {
    for seed in 0..6u64 {
        let mut rng = Lcg::new(1_000 + seed);
        let rows: Vec<[Value; 3]> = (0..5).map(|_| random_row(&mut rng)).collect();

        let conn = Connection::open_in_memory().expect("内存库");
        create_tables(&conn);
        insert_rows(&conn, "t_forward", &rows);
        let before = digest(&conn, "t_forward");

        // 改值：把第 1 行的 a 列换成哨兵值（Null 也一定不同）
        conn.execute("UPDATE t_forward SET a = ?1 WHERE rowid = 1", params![Value::Text("sentinel".to_string())])
            .expect("改值");
        let mutated = digest(&conn, "t_forward");
        assert_ne!(
            before.sha256, mutated.sha256,
            "seed={seed}：值变化必须改变摘要"
        );
        assert_eq!(before.row_count, mutated.row_count);

        // 加行：行数变化必须改变摘要
        conn.execute(
            "INSERT INTO t_forward (a, b, c) VALUES (?1, ?2, ?3)",
            params![Value::Null, Value::Null, Value::Null],
        )
        .expect("加行");
        let grown = digest(&conn, "t_forward");
        assert_ne!(mutated.sha256, grown.sha256, "seed={seed}：加行必须改变摘要");
        assert_eq!(grown.row_count, before.row_count + 1);
    }
}

/// 性质 4 补充：类型不同即内容不同（INTEGER/REAL/TEXT/BLOB/NULL 两两相异）
#[test]
fn digest_distinguishes_storage_classes() {
    let conn = Connection::open_in_memory().expect("内存库");
    conn.execute_batch("CREATE TABLE t_forward (a);").expect("建表");

    let values = [
        Value::Null,
        Value::Integer(0),
        Value::Real(0.0),
        Value::Text(String::new()),
        Value::Blob(Vec::new()),
    ];
    let mut digests = Vec::new();
    for value in values {
        conn.execute("DELETE FROM t_forward", []).expect("清空");
        conn.execute("INSERT INTO t_forward (a) VALUES (?1)", params![value])
            .expect("写入");
        digests.push(digest(&conn, "t_forward").sha256);
    }

    for i in 0..digests.len() {
        for j in (i + 1)..digests.len() {
            assert_ne!(
                digests[i], digests[j],
                "存储类 {i} 与 {j} 必须产生不同摘要"
            );
        }
    }
}

/// 组合性质：随机生成 → 打乱 → VACUUM → 重开，四步摘要始终一致（端到端 CP-14）
#[test]
fn digest_is_stable_across_all_layout_operations() {
    let dir = TempDir::new().expect("临时目录");
    let path = dir.path().join("combo.db");

    let mut rng = Lcg::new(20_261_201);
    let row_count = 30usize;
    let rows: Vec<[Value; 3]> = (0..row_count).map(|_| random_row(&mut rng)).collect();

    let baseline = {
        let conn = Connection::open(&path).expect("文件库");
        create_tables(&conn);
        insert_rows(&conn, "t_forward", &rows);
        digest(&conn, "t_forward")
    };

    // 另一张表：倒序插入
    {
        let conn = Connection::open(&path).expect("重新打开");
        let mut reversed = rows.clone();
        reversed.reverse();
        insert_rows(&conn, "t_reverse", &reversed);
        conn.execute_batch("VACUUM").expect("VACUUM");
        let other = digest(&conn, "t_reverse");
        assert_eq!(baseline.sha256, other.sha256, "组合场景下摘要必须一致");
        assert_eq!(baseline.row_count, row_count as u64);
    }

    // 再次重开后仍一致
    let conn = Connection::open(&path).expect("第三次打开");
    assert_eq!(baseline.sha256, digest(&conn, "t_forward").sha256);
}
