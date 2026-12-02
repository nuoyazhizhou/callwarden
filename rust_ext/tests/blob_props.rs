//! blob 层属性测试（tasks.md 12.7 / design §8 Properties 8-10）
//!
//! 集成测试二进制：lib 以非 cfg(test) 编译，直接使用 graph_store 公开 API。
//!
//! - **CP-08（Req 6.1）**：∀ 字节序列 x、y：`canonicalize(x) = canonicalize(y)`
//!   ⇔ `ingest_blob(x) = ingest_blob(y)`（双条件，两个方向都断言）；
//! - **CP-09（Req 6.2/6.4）**：∀ blob b、语言 l：ensure_parsed(b, l) 在任意
//!   调用序列/库实例中返回同一 parse_id（同库）且符号集合相同（跨库）；
//! - **CP-10（Req 6.3）**：∀ 并发的 ensure_parsed(b, l)：blob_parses 中
//!   `(b, l, PARSER_FP)` 恰好一行。
//!
//! 随机化：LCG（与 delta_roundtrip_props 同款），CP-08/09 各 100 seeds、
//! CP-10 10 seeds（每 seed 多线程并发，文件库争用有 busy_timeout 兜底）。

use callwarden_core::canonicalize::canonicalize_bytes;
use callwarden_core::daemon::graph_store::blob_store::{ParseOutcome, parser_fingerprint, BlobStore};
use callwarden_core::daemon::graph_store::schema::existing_tables;
use rusqlite::Connection;

/// LCG 线性同余生成器（wrapping 算术，与 CP-23 同款）。
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
}

static FILE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn unique_db_path(tag: &str) -> String {
    let id = FILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "cw_blob_props_{tag}_{}_{}.db",
        std::process::id(),
        id
    ));
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().to_string()
}

/// 随机生成 Python 风格源码行（def/import/return/call 混合）。
fn random_source(rng: &mut Lcg, base: u64) -> String {
    let n_fns = 1 + rng.below(4) as usize;
    let mut lines = Vec::new();
    if rng.below(2) == 0 {
        lines.push(format!("import mod{}", base));
    }
    for i in 0..n_fns {
        lines.push(format!("def fn{base}_{i}(x):"));
        if rng.below(2) == 0 {
            lines.push(format!("    return helper{base}_{i}(x)"));
        } else {
            lines.push(format!("    x = x + {i}"));
            lines.push("    return x".to_string());
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

/// 逻辑内容 → 原始字节（随机变体：BOM / CRLF / UTF-16LE / 末行换行）。
fn encode_variant(rng: &mut Lcg, logical: &str) -> Vec<u8> {
    let newline = if rng.below(2) == 0 { "\r\n" } else { "\n" };
    let text = logical.replace('\n', newline);
    let with_nl = if rng.below(3) == 0 && !text.ends_with('\n') {
        format!("{text}{newline}")
    } else {
        text
    };
    match rng.below(3) {
        0 => {
            // UTF-8 BOM
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(with_nl.as_bytes());
            v
        }
        1 => {
            // UTF-16LE BOM
            let mut v = vec![0xFF, 0xFE];
            for ch in with_nl.encode_utf16() {
                v.extend_from_slice(&ch.to_le_bytes());
            }
            v
        }
        _ => with_nl.into_bytes(),
    }
}

fn id_of(o: &ParseOutcome) -> i64 {
    match o {
        ParseOutcome::Parsed { parse_id } => *parse_id,
        ParseOutcome::Existing { parse_id, .. } => *parse_id,
        other => panic!("意外结果: {other:?}"),
    }
}

fn symbol_fingerprint(store: &BlobStore, parse_id: i64) -> Vec<String> {
    let mut v: Vec<String> = store
        .symbols_of(parse_id)
        .expect("symbols")
        .into_iter()
        .map(|s| format!("{}|{}|{}|{}", s.name, s.local_qualified_name, s.kind, s.depth))
        .collect();
    v.sort();
    v
}

/// CP-08（Req 6.1）：canonicalize 相等 ⇔ ingest 相等（双条件，100 seeds）
#[test]
fn property08_blob_dedup_biconditional() {
    for seed in 0..100u64 {
        let mut rng = Lcg(seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(1));
        let logical = random_source(&mut rng, seed);
        let x = encode_variant(&mut rng, &logical);
        let y = encode_variant(&mut rng, &logical);
        // 干扰项：不同逻辑内容
        let other_logical = format!("{logical}\n# extra {seed}\n");
        let z = encode_variant(&mut rng, &other_logical);

        let store =
            BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库")).expect("schema");
        let bx = store.ingest_blob(&x).expect("ingest x");
        let by = store.ingest_blob(&y).expect("ingest y");
        let bz = store.ingest_blob(&z).expect("ingest z");

        // ⇒ 方向：canonical 相等 ⇒ blob 相等
        let canon_eq = canonicalize_bytes(&x).expect("canon x").canonical_bytes
            == canonicalize_bytes(&y).expect("canon y").canonical_bytes;
        assert!(canon_eq, "seed {seed}: 同内容变体必须 canonical 相等");
        assert_eq!(bx.blob_id, by.blob_id, "seed {seed}: canonical 相等 ⇒ blob 相等");
        // ⇐ 方向：blob 相等 ⇒ canonical 相等（同 blob_id 即同 content_hash）
        if bx.blob_id == by.blob_id {
            assert_eq!(bx.blob_hash, by.blob_hash);
        }
        // 反例：不同内容 ⇒ canonical 不等 ⇒ blob 不等（双条件的否定侧）
        let canon_ne = canonicalize_bytes(&x).expect("canon x").canonical_bytes
            != canonicalize_bytes(&z).expect("canon z").canonical_bytes;
        assert!(canon_ne, "seed {seed}: 不同内容 canonical 必须不等");
        assert_ne!(bx.blob_id, bz.blob_id, "seed {seed}: 不同内容 ⇒ blob 不等");
    }
}

/// CP-09（Req 6.2/6.4）：同一内容在任意调用序列/库实例下同一 parse_id
/// （同库）与同一符号集（跨库），100 seeds
#[test]
fn property09_content_determines_symbols() {
    for seed in 100..200u64 {
        let mut rng = Lcg(seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(7));
        let logical = random_source(&mut rng, seed);
        let src = encode_variant(&mut rng, &logical);

        let store =
            BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库")).expect("schema");
        let first = store.ensure_parsed(&src, "python").expect("first parse");
        let pid1 = id_of(&first);
        let fp1 = symbol_fingerprint(&store, pid1);

        // 任意调用序列：插入若干无关解析后再解析同一内容
        for k in 0..(1 + rng.below(3)) {
            let noise = random_source(&mut rng, seed.wrapping_add(1000 + k));
            let noise_bytes = noise.into_bytes();
            let _ = store.ensure_parsed(&noise_bytes, "python").expect("noise");
        }
        let second = store.ensure_parsed(&src, "python").expect("second parse");
        let pid2 = id_of(&second);
        assert_eq!(pid1, pid2, "seed {seed}: 同库同内容必须同一 parse_id");
        assert_eq!(
            second,
            ParseOutcome::Existing {
                parse_id: pid1,
                status: "ok".to_string()
            }
        );
        assert_eq!(fp1, symbol_fingerprint(&store, pid1), "seed {seed}: 符号集稳定");

        // 跨库：另一 store 实例（内容相同 ⇒ 符号集相同；Req 6.2 的
        // 「任意路径/repo/snapshot」在 B1 下折叠为内容等价类）
        let store2 =
            BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库")).expect("schema");
        let third = store2.ensure_parsed(&src, "python").expect("third parse");
        let fp3 = symbol_fingerprint(&store2, id_of(&third));
        assert_eq!(fp1, fp3, "seed {seed}: 跨库符号集相同");
    }
}

/// CP-10（Req 6.3）：并发 ensure_parsed 同一 (b, l, fp) 恰好一行，10 seeds
#[test]
fn property10_concurrent_parse_exactly_one_row() {
    for seed in 0..10u64 {
        let mut rng = Lcg(seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(13));
        let logical = random_source(&mut rng, seed.wrapping_add(5000));
        let src = logical.into_bytes();
        let path = unique_db_path("cp10");

        let schema_conn = Connection::open(&path).expect("打开");
        BlobStore::open_with_schema(schema_conn).expect("schema");

        let threads = 2 + rng.below(5) as usize;
        let mut handles = Vec::new();
        for t in 0..threads {
            let p = path.clone();
            let s = src.clone();
            handles.push(std::thread::spawn(move || {
                let store =
                    BlobStore::open_with_schema(Connection::open(&p).expect("线程连接")).expect("schema");
                store.ensure_parsed(&s, "python").expect("并发解析")
            }));
            let _ = t;
        }
        let results: Vec<ParseOutcome> = handles
            .into_iter()
            .map(|h| h.join().expect("线程不 panic"))
            .collect();
        let ids: Vec<i64> = results.iter().map(id_of).collect();
        let first_id = ids[0];
        assert!(
            ids.iter().all(|id| *id == first_id),
            "seed {seed}: 并发双方必须收敛到同一行（实际 {ids:?}）"
        );

        let conn = Connection::open(&path).expect("核验连接");
        let parses: i64 = conn
            .query_row("SELECT COUNT(*) FROM blob_parses", [], |r| r.get(0))
            .expect("count parses");
        assert_eq!(parses, 1, "seed {seed}: blob_parses 恰好一行");
        let symbols: i64 = conn
            .query_row("SELECT COUNT(*) FROM blob_symbols", [], |r| r.get(0))
            .expect("count symbols");
        // 符号行只来自唯一一次解析（无重复写入）
        let ref_store = BlobStore::open_with_schema(Connection::open_in_memory().expect("内存库"))
            .expect("schema");
        let ref_out = ref_store.ensure_parsed(&src, "python").expect("参照解析");
        let ref_count = symbol_fingerprint(&ref_store, id_of(&ref_out)).len() as i64;
        assert_eq!(symbols, ref_count, "seed {seed}: 符号行数 = 单次解析产物");
        assert!(
            existing_tables(&conn).expect("tables").contains(&"blob_parses".to_string()),
            "graph schema 存在"
        );
        let _ = parser_fingerprint(); // 唯一三元组的 fp 维度可用
        let _ = std::fs::remove_file(&path);
    }
}
