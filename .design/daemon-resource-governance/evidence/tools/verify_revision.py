#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""修订与漂移记录器：产出 revision.json，供 render_evidence.py 判定条件 1。

判定口径
  - code_revision = 证据 worktree 的 `git rev-parse HEAD`（执行时实测）。
  - run_revision  = ac_runner.py 在每个批次启动时记录的同一个 HEAD。
  - 漂移：worktree `git status --porcelain` 中任何未提交改动都算污染；
    若改动路径落在 feature 相关文件集内，则计为 feature_drift 并直接判不干净。
  - 另记录 master 工作树 HEAD（对照用）：master 若已被其他会话推进，
    在报告里必须写明，但不影响 worktree 内证据的有效性（worktree 独立且干净）。

用法:
  python verify_revision.py --worktree C:/git_work/callwarden-wt-tester \
      --main C:/git_work/callwarden --out ../revision.json
"""
import argparse
import json
import subprocess
import time

# 本 feature（daemon-resource-governance）涉及的实现文件
FEATURE_FILES = [
    "rust_ext/src/daemon/resources.rs",
    "rust_ext/src/daemon/snapshot_state.rs",
    "rust_ext/src/daemon/fs_handlers.rs",
    "rust_ext/src/daemon/build_flight.rs",
    "rust_ext/src/daemon/workspace.rs",
    "rust_ext/src/daemon/health.rs",
    "rust_ext/src/bin/cw_daemon.rs",
    "rust_ext/src/snapshot.rs",
    "rust_ext/src/graph.rs",
    "rust_ext/src/config.rs",
    "rust_ext/src/daemon/build_journal.rs",
    "rust_ext/Cargo.toml",
]


def git(repo, *args):
    return subprocess.run(["git", "-C", repo] + list(args),
                          capture_output=True, text=True).stdout.strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--worktree", required=True)
    ap.add_argument("--main", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()

    head = git(a.worktree, "rev-parse", "HEAD")
    porcelain = git(a.worktree, "status", "--porcelain")
    raw = [l[3:].strip() for l in porcelain.splitlines() if l.strip()]
    # 构建产物目录不算源码漂移（独立 CARGO_TARGET_DIR 就在 worktree 内，属预期产物）
    BUILD_OUT = (".cargo-target/", "logs/", "target/")
    artifacts = [f for f in raw if f.replace("\\", "/").startswith(BUILD_OUT)]
    dirty = [f for f in raw if f not in artifacts]
    feature_drift = [f for f in dirty if f.replace("\\", "/") in FEATURE_FILES]
    main_head = git(a.main, "rev-parse", "HEAD")
    main_dirty = [l for l in git(a.main, "status", "--porcelain").splitlines() if l.strip()]

    rec = {
        "generated_at": time.strftime("%Y-%m-%d %H:%M:%S%z"),
        "code_revision": head,
        "worktree": a.worktree,
        "worktree_dirty_files": dirty,
        "dirty_files": dirty,
        "build_artifacts_present": artifacts,
        "feature_files_in_scope": FEATURE_FILES,
        "feature_drift": feature_drift,
        "drift_ok": len(dirty) == 0,
        "main_repo": a.main,
        "main_revision": main_head,
        "main_dirty_file_count": len(main_dirty),
        "main_dirty_sample": main_dirty[:20],
        "main_head_equals_worktree": main_head == head,
        "note": ("证据 worktree 干净（0 未提交改动）且 HEAD 与 master 一致。"
                 if len(dirty) == 0 and main_head == head else
                 "见 worktree_dirty_files / main_dirty_sample 字段。"),
    }
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(rec, f, ensure_ascii=False, indent=2)
    print(json.dumps({k: rec[k] for k in
                      ("code_revision", "drift_ok", "dirty_files", "feature_drift",
                       "main_revision", "main_head_equals_worktree")},
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
