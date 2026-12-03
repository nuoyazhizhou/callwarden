//! snapshot 与 overlay 集成测试（tasks.md 13.7 / design §8 Properties 11-12、§10.3）。
//!
//! 集成测试二进制：lib 以非 cfg(test) 编译，直接使用 graph_store 公开 API。
//! 使用**真实 git 仓库**（主仓 + worktree + 两个分支）与**独立临时 graph.db**
//! （不触碰生产数据根，等价 data_class=test 独立数据根约定）验证：
//!
//! - **Property 11: 分支共享（CP-11 / Req 7.2）** — 同一 repo 的两个 snapshot，
//!   路径 p 内容相同 ⇔ blob_id 相同（内容寻址去重跨分支/checkouts 共享）；
//! - **Property 12: overlay 正确（CP-12 / Req 7.3）** — 工作区状态 W 与基准
//!   snapshot s：`files(s ⊕ overlay(W))` = 应用忽略规则与语言过滤后的
//!   `files_on_disk(W)`；删除以 blob=NULL 标记；已提交/已还原路径被剪除
//!   （Req 7.4 mtime+size 跳过）。

use std::path::{Path, PathBuf};
use std::process::Command;

use callwarden_core::daemon::graph_store::blob_store::BlobStore;
use callwarden_core::daemon::graph_store::overlay::refresh_overlay;
use callwarden_core::daemon::graph_store::snapshot_git::build_snapshot;
use callwarden_core::daemon::graph_store::workspace_view::files_of;
use callwarden_core::daemon::ignore_rules::IgnoreRules;
use rusqlite::Connection;

/// 运行 git 命令（只在本测试构造夹具时使用写命令）。
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "cw-test")
        .env("GIT_AUTHOR_EMAIL", "cw-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "cw-test")
        .env("GIT_COMMITTER_EMAIL", "cw-test@example.invalid")
        .output()
        .expect("git 可执行");
    assert!(
        out.status.success(),
        "git {:?} 失败:\nstdout={}\nstderr={}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// 在 `dir` 初始化一个带首个提交的 git 仓库（默认分支 main）。
fn init_repo(dir: &Path) {
    std::fs::create_dir_all(dir).expect("mkdir repo");
    git(
        dir,
        &["-c", "init.defaultBranch=main", "init", "-q", "--initial-branch=main"],
    );
    git(dir, &["config", "commit.gpgsign", "false"]);
}

/// 写文件并提交（路径以 POSIX 相对路径书写）。
fn commit_file(dir: &Path, rel: &str, content: &str, message: &str) {
    let abs = dir.join(rel);
    if let Some(parent) = abs.parent() {
        std::fs::create_dir_all(parent).expect("mkdir parent");
    }
    std::fs::write(&abs, content).expect("write fixture file");
    git(dir, &["add", "--", rel]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// 独立临时 graph.db（每个测试独享，测试结束自动清理）。
fn temp_store(tag: &str) -> (tempfile::TempDir, BlobStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join(format!("cw_snap_{tag}.db"));
    let conn = Connection::open(&db_path).expect("open graph.db");
    let store = BlobStore::open_with_schema(conn).expect("graph schema");
    (dir, store)
}

/// 从 files_of 结果构造 rel_path → blob_id 映射。
fn file_map(files: &[callwarden_core::daemon::graph_store::workspace_view::WorkspaceFile])
-> std::collections::BTreeMap<String, i64> {
    files
        .iter()
        .map(|f| (f.rel_path.clone(), f.blob_id))
        .collect()
}

// ============================================
// Property 11：分支共享（CP-11 / Req 7.2）
// ============================================

#[test]
fn cp11_shared_content_dedupes_across_branches_and_worktrees() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let main_repo = sandbox.path().join("main-repo");
    init_repo(&main_repo);

    // main：src/lib.rs = "fn alpha() {}\n"
    commit_file(&main_repo, "src/lib.rs", "fn alpha() {}\n", "base");
    let base_commit = git(&main_repo, &["rev-parse", "HEAD"]);

    // feature/x：修改 src/lib.rs，新增内容与 main lib.rs 完全相同的 src/dup.rs
    git(&main_repo, &["checkout", "-q", "-b", "feature/x"]);
    commit_file(&main_repo, "src/lib.rs", "fn beta() {}\n", "feature change");
    commit_file(
        &main_repo,
        "src/dup.rs",
        "fn alpha() {}\n",
        "add duplicate content",
    );
    let feature_commit = git(&main_repo, &["rev-parse", "HEAD"]);
    git(&main_repo, &["checkout", "-q", "main"]);

    // worktree checkout feature/x（同一 repo 的第二个 checkout）
    let worktree: PathBuf = sandbox.path().join("wt-feature");
    git(
        &main_repo,
        &["worktree", "add", "-q", &worktree.to_string_lossy(), "feature/x"],
    );

    let (_db, store) = temp_store("cp11");
    let rules = IgnoreRules::default_baseline();

    // 两个 snapshot：main（主仓根）与 feature/x（worktree 根），同一 repo_id
    let s1 = build_snapshot(&store, &main_repo, 1, "main", &rules).expect("snapshot main");
    let s2 = build_snapshot(&store, &worktree, 1, "HEAD", &rules).expect("snapshot feature");
    assert!(!s1.reused && !s2.reused);
    assert_eq!(s1.entry_count, 1, "main 只有 src/lib.rs 入索引");
    assert_eq!(s2.entry_count, 2, "feature 有 src/lib.rs + src/dup.rs");

    // CP-11：同一 (repo, 路径, 内容) ⇔ 同一 blob_id
    let blob_of = |snapshot_id: i64, rel_path: &str| -> i64 {
        let conn = store.conn().lock().expect("conn");
        conn.query_row(
            "SELECT se.blob_id FROM snapshot_entries se
             JOIN paths p ON p.path_id = se.path_id
             WHERE se.snapshot_id = ?1 AND p.rel_path = ?2",
            rusqlite::params![snapshot_id, rel_path],
            |r| r.get(0),
        )
        .expect("snapshot entry")
    };
    let main_lib = blob_of(s1.snapshot_id, "src/lib.rs");
    let feat_lib = blob_of(s2.snapshot_id, "src/lib.rs");
    let feat_dup = blob_of(s2.snapshot_id, "src/dup.rs");

    // 内容相同（main.lib == feat.dup）→ 同一 blob_id（跨分支共享）
    assert_eq!(
        main_lib, feat_dup,
        "内容相同的文件跨分支必须共享同一 blob_id（CP-11）"
    );
    // 内容不同 → 不同 blob_id
    assert_ne!(
        main_lib, feat_lib,
        "内容不同的同名路径必须产生不同 blob_id（CP-11 另一侧）"
    );

    // Req 7.1：同一 (repo, tree, rules) 重复构建直接复用，不重复 ls-tree/cat-file
    let again = build_snapshot(&store, &main_repo, 1, &base_commit, &rules).expect("rebuild");
    assert!(again.reused, "同 tree 同规则必须命中已有 snapshot");
    assert_eq!(again.snapshot_id, s1.snapshot_id);
    assert_eq!(again.entry_count, 1);

    // 不同 tree 不复用：worktree snapshot 与 main snapshot 是两行
    assert_ne!(s1.snapshot_id, s2.snapshot_id);
    let _ = feature_commit;
}

// ============================================
// Property 12：overlay 正确（CP-12 / Req 7.3）
// ============================================

#[test]
fn cp12_overlay_equals_filtered_disk_state() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let repo = sandbox.path().join("repo");
    init_repo(&repo);

    // base：a.py / b.py / sub/c.py（notes.txt 非语言，不入索引）
    commit_file(&repo, "a.py", "print(1)\n", "base a");
    commit_file(&repo, "b.py", "print(2)\n", "base b");
    commit_file(&repo, "sub/c.py", "print(3)\n", "base c");
    commit_file(&repo, "notes.txt", "not a language\n", "base txt");

    let (_db, store) = temp_store("cp12");
    let rules = IgnoreRules::default_baseline();

    let base = build_snapshot(&store, &repo, 1, "HEAD", &rules).expect("base snapshot");
    assert_eq!(base.entry_count, 3, "base 只有 3 个 .py 入索引");

    // 工作区状态 W：修改 a.py、删除 b.py、新增未跟踪 d.py、
    // 新增被默认基线忽略的 cache.pyc、新增非语言 more.txt
    std::fs::write(repo.join("a.py"), "print(10)\n").expect("modify a.py");
    std::fs::remove_file(repo.join("b.py")).expect("delete b.py");
    std::fs::write(repo.join("d.py"), "print(4)\n").expect("add d.py");
    std::fs::write(repo.join("cache.pyc"), "ignored\n").expect("add ignored");
    std::fs::write(repo.join("more.txt"), "not a language\n").expect("add txt");

    const WS: i64 = 1;
    let ov = refresh_overlay(&store, &repo, WS, &rules).expect("overlay refresh");
    assert_eq!(ov.reread, 2, "a.py 修改 + d.py 新增需重读");
    assert_eq!(ov.deleted, 1, "b.py 磁盘删除需删除标记");

    // CP-12：base ⊕ overlay == 过滤后的磁盘文件集合
    let files = files_of(&store, WS, Some(base.snapshot_id), "").expect("files_of");
    let m = file_map(&files);
    assert_eq!(
        m.keys().collect::<Vec<_>>(),
        vec!["a.py", "d.py", "sub/c.py"],
        "删除的 b.py 不在集合；忽略的 cache.pyc 与非语言 more.txt 不在集合"
    );

    // 逐路径与磁盘实际内容比对（blob_id 相同 ⇔ 内容相同）
    for rel in ["a.py", "d.py", "sub/c.py"] {
        let raw = std::fs::read(repo.join(rel)).expect("read disk file");
        let disk_blob = store.ingest_blob(&raw).expect("ingest disk content");
        assert_eq!(
            m.get(rel).copied(),
            Some(disk_blob.blob_id),
            "{} 的 blob_id 必须等于磁盘内容入库结果（CP-12）",
            rel
        );
    }

    // 无 base 时只含 overlay 行（b.py 删除标记对空集 remove 无影响）
    let overlay_only = file_map(&files_of(&store, WS, None, "").expect("overlay only"));
    assert_eq!(
        overlay_only.keys().collect::<Vec<_>>(),
        vec!["a.py", "d.py"],
        "无 base 视图只含 overlay 覆盖的路径"
    );

    // scope_prefix 过滤：sub 前缀只含 sub/c.py
    let scoped = file_map(
        &files_of(&store, WS, Some(base.snapshot_id), "sub").expect("scoped view"),
    );
    assert_eq!(scoped.keys().collect::<Vec<_>>(), vec!["sub/c.py"]);
}

#[test]
fn cp12_overlay_reread_skip_and_prune() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let repo = sandbox.path().join("repo");
    init_repo(&repo);
    commit_file(&repo, "x.py", "one\n", "base");

    let (_db, store) = temp_store("cp12b");
    let rules = IgnoreRules::default_baseline();
    let base = build_snapshot(&store, &repo, 1, "HEAD", &rules).expect("base snapshot");

    const WS: i64 = 1;

    // 修改 x.py（同字节数，验证 mtime 维度而非 size 维度）
    std::fs::write(repo.join("x.py"), "two\n").expect("modify x.py");
    let first = refresh_overlay(&store, &repo, WS, &rules).expect("first refresh");
    assert_eq!((first.reread, first.skipped, first.pruned), (1, 0, 0));

    // 无进一步修改：mtime+size 未变 → 跳过重读（Req 7.4）
    let second = refresh_overlay(&store, &repo, WS, &rules).expect("second refresh");
    assert_eq!((second.reread, second.skipped), (0, 1), "未变路径跳过重读");

    // 还原 x.py（回到 base 内容）：路径退出 changes 集合 → 旧行被剪除
    git(&repo, &["checkout", "--", "x.py"]);
    let third = refresh_overlay(&store, &repo, WS, &rules).expect("third refresh");
    assert_eq!(third.pruned, 1, "已还原路径的 overlay 行必须剪除");

    // base ⊕ overlay 回到 base 本身：只剩 base 的 x.py（overlay 不引入差异）
    let files = file_map(&files_of(&store, WS, Some(base.snapshot_id), "").expect("files_of"));
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        vec!["x.py"],
        "还原后视图应回到 base 本身"
    );
    let base_blob: i64 = {
        let conn = store.conn().lock().expect("conn");
        conn.query_row(
            "SELECT se.blob_id FROM snapshot_entries se
             JOIN paths p ON p.path_id = se.path_id
             WHERE se.snapshot_id = ?1 AND p.rel_path = 'x.py'",
            rusqlite::params![base.snapshot_id],
            |r| r.get(0),
        )
        .expect("base entry")
    };
    assert_eq!(files["x.py"], base_blob, "还原后 blob 必须回到 base 版本");
    let overlay_only = file_map(&files_of(&store, WS, None, "").expect("overlay only"));
    assert!(overlay_only.is_empty());
}
