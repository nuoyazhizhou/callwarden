"""A5 证据 manifest 生成器：T-1798254669712-9c7367bc（REQ-01 P0-1 A5）。

汇总代码指纹、命令与结果、正负例、事件说明、回滚与脱敏回执。
manifest 本身不进 artifacts_sha256（report 的 evidence_hash 单独钉它）。
"""
import hashlib
import json
import os
from pathlib import Path

EV = Path(r"C:/git_work/callwarden/evidence/A5/v1")
TASK_ID = "T-1798254669712-9c7367bc"
STEP_ID = "S-1798254737171-e8bebb68"


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


ARTIFACTS = [
    "claim-receipt.json",
    "diff.patch",
    "baseline-red-cargo-test.log",
    "positive-run1-cargo-test.log",
    "positive-run3-final-cargo-test.log",
    "inject-A-missing-cargo-test.log",
    "inject-B-duplicate-cargo-test.log",
    "inject-C-wrong-rpc-cargo-test.log",
    "inject-D-same-count-renamed-cargo-test.log",
    "gate-gen-check.log",
    "gate-verify.log",
    "incident-stale-artifact.json",
    "_negative_injections.py",
]

manifest = {
    "schema": "cw.evidence.manifest.v1",
    "task": {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "req": "REQ-01",
        "node": "A5",
        "ac": "AC-A5",
        "title": "rust_ext/src/daemon/route_matrix.rs:tests::test_coverage_is_248 + tests::test_meta_tools_length fix Rust 测试 A5",
        "action": "fix",
        "target_file": "rust_ext/src/daemon/route_matrix.rs",
        "target_symbol": "tests::test_coverage_is_248 + tests::test_meta_tools_length",
    },
    "identity": {
        "agent_id": "wb-exec-t1798254-r1",
        "agent_instance_id": "inst-wb-exec-t1798254-r1-20261225",
        "session_id": "sess-wb-exec-t1798254-r1-20261225",
        "model_id": "sage-2.1-flash",
        "role": "executor",
        "runtime_role": "implementer",
        "note": "lease token 按 Req 11.2 不入盘（仅 ~/.callwarden/role-sessions/ 进程外落盘）；lease_id=L-7d36850cdfea513f fencing=1（随 report 使用后释放，见台账与回执）",
    },
    "workspace": {
        "workspace_id": 1,
        "workspace_instance_id": "4baea3ff12c2ea5c",
        "canonical_root": "C:/git_work/callwarden",
        "candidate_tree": "C:/git_work/cw-a5-t1798254669712",
        "candidate_tree_kind": "git worktree branch candidate/a5-t1798254669712-9c7367bc（基线 05f1a7f6 单卡单树、单写入者，Reviewer/Tester/Adjudicator 只读复用）",
    },
    "versions": {
        "design_frozen": "17360ca695a2e31eb172bbb742b489c060c75981（.design/p0-reconciliation-20261226）",
        "code_baseline": "05f1a7f6956a95a31866df0f981db19bd54798d1",
        "candidate_commit": "6e836db7926dcae383eaf9e871888b4a01fa55a6",
        "rustc": "1.96.0（rust-toolchain.toml 钉 1.96.0）",
        "cargo": "1.96.0 (30a34c682 2026-05-25)",
        "tokenslim": "0.6.0 (04176c96-dirty)",
        "route_matrix_sha256_before": "fe531a11fee855c1cf924e6366452f6e43ef1e481b49eb987e6ec199a4d3854b",
        "route_matrix_sha256_after": "eb4f1786e265e8359dc7edeb691278399b59b2040d5c5a244ed583d7cd4582a8",
    },
    "root_cause": (
        "基线 05f1a7f6 处矩阵 JSON 与 Rust mirror 已同步为 258 条（提交 52c7073c 同步"
        " 257→258 新增 task_handoff），但两条手写测试仍硬编码 248 → 基线即红"
        "（baseline-red-cargo-test.log：test_coverage_is_248 left=258 right=248、"
        "test_meta_tools_length left=Some(258) right=Some(248)，3 passed/2 failed，rc=101）。"
        "根因是断言与 SSOT 脱钩，非矩阵数据错误（gen --check 与 verify 七门禁在基线均通过）。"
    ),
    "fix_summary": (
        "删除两条硬编码测试，替换为以独立矩阵为唯一期望来源的两条测试："
        "test_coverage_matches_matrix（计数==tools 数==total_tools、mirror 重复名检测、"
        "名称集合双向相等——漏项/多项/同数异名全检出、逐名元数据六元组 assert_eq、"
        "ToolRegistry::validate_coverage 兜底）与 test_meta_tools_matches_matrix"
        "（/v1/meta/tools 行数锚定矩阵 total、逐行逐字段与矩阵比对、矩阵每名必须出现）。"
        "期望值运行时读 deliverables/software-company/tool_migration_matrix.json，"
        "CARGO_MANIFEST_DIR 编译期锚定本树仓库根（同树同版，不依赖进程 CWD）。"
    ),
    "scope": {
        "allowed_paths": ["rust_ext/src/daemon/route_matrix.rs"],
        "changed_files": ["rust_ext/src/daemon/route_matrix.rs"],
        "diff_stat": "1 file changed, 181 insertions(+), 6 deletions(-)",
        "generated_region_untouched": "前 418 行（BEGIN/END GENERATED ROUTE ENTRIES 生成区 + 运行代码）与基线逐字节一致（已程序化核对）",
        "handwritten_region": "第 419 行起 #[cfg(test)] mod tests；仅替换两条硬编码测试，保留 test_lookup_existing / test_list_by_backend 原样",
        "generator_boundary_verified": "gen_route_matrix.py --emit-rust 仅重写 marker 区间，footer（含测试区）原样保留 → 不触发「生成器覆盖测试区」重规划条款",
    },
    "commands": [
        {
            "purpose": "冻结构验证命令（基线红，scratch 树还原基线版 route_matrix.rs）",
            "cmd": "cd <scratch> && CARGO_TARGET_DIR=<isolated> tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib route_matrix",
            "rc": 101,
            "result": "3 passed, 2 failed —— test_coverage_is_248（258!=248）与 test_meta_tools_length（Some(258)!=Some(248)）FAILED，证明基线即红",
            "log": "baseline-red-cargo-test.log",
        },
        {
            "purpose": "冻结构验证命令（正向绿，候选树修复版）",
            "cmd": "cd C:/git_work/cw-a5-t1798254669712 && CARGO_TARGET_DIR=<isolated> tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib route_matrix",
            "rc": 0,
            "result": "5 passed, 0 failed（4 route_matrix 测试 + guards::write_classification_uses_route_matrix_and_fails_closed）",
            "log": "positive-run1-cargo-test.log",
        },
        {
            "purpose": "冻结构验证命令（最终正向，候选树专属 CARGO_TARGET_DIR 冷构建）",
            "cmd": "cd C:/git_work/cw-a5-t1798254669712 && CARGO_TARGET_DIR=C:/Users/wanpi/AppData/Local/Temp/cw_a5_candidate_target tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib route_matrix",
            "rc": 0,
            "result": "5 passed, 0 failed；冷构建 5m52s（296 crates），二进制由候选树源码全新构建，排除共享缓存陈旧产物",
            "log": "positive-run3-final-cargo-test.log",
        },
        {
            "purpose": "生成器门禁 --check",
            "cmd": "cd C:/git_work/cw-a5-t1798254669712 && python scripts/gen_route_matrix.py --check",
            "rc": 0,
            "result": "CHECK OK: 矩阵 JSON（258 工具）与 Rust mirror 条目段均与内存生成一致",
            "log": "gate-gen-check.log",
        },
        {
            "purpose": "verify_route_matrix.py 七门禁",
            "cmd": "cd C:/git_work/cw-a5-t1798254669712 && python scripts/verify_route_matrix.py",
            "rc": 0,
            "result": "names(T)==names(M)==mirror=258；dispatch 422 分支/白名单/compat 三向一致；核对通过",
            "log": "gate-verify.log",
        },
    ],
    "negative_examples": {
        "driver": "_negative_injections.py（scratch 树对修复版逐项注入，共享隔离 CARGO_TARGET_DIR，每次注入后还原）",
        "A_missing": "删除 task_handoff 条目 → 两测试均 FAILED：257 != 258（计数失配检出漏项）",
        "B_duplicate": "复制 task_handoff 条目 → 两测试均 FAILED：259 != 258（计数失配检出重复）",
        "C_wrong_rpc": "task.handoff → task.handoff.wrong → 两测试均 FAILED：逐名元数据 assert_eq 失配（module/backend 一致，仅 rpc_method 不同），证明逐字段核对非仅计数",
        "D_same_count_renamed": "task_handoff → task_handoff2（计数保持 258）→ test_coverage_matches_matrix FAILED：路由矩阵缺失独立矩阵中的工具 [task_handoff]；test_meta_tools_matches_matrix FAILED：含独立矩阵外的工具 task_handoff2 —— 同数异名被名称集合双向差集检出，证明非长度自证",
    },
    "incident": {
        "file": "incident-stale-artifact.json",
        "summary": "positive-run2（共享 CARGO_TARGET_DIR）因注入驱动最后编译的 D 注入二进制 + cargo mtime freshness 误判而复用陈旧产物，出现 D 注入签名失败 → 该日志作废留痕（positive-run2-INVALID-stale-artifact.log），最终正向改用候选树专属 target 冷构建（positive-run3）。候选树源文件经核对从未被污染（含 task_handoff、不含 task_handoff2）。",
    },
    "exceptions": [],
    "rollback": {
        "procedure": "候选树为独立 worktree（分支 candidate/a5-t1798254669712-9c7367bc），未合并/未推送；回滚 = git worktree remove C:/git_work/cw-a5-t1798254669712（或候选树内 git reset --hard 05f1a7f6956a95a31866df0f981db19bd54798d1），主仓与共享 runtime 零影响",
        "trigger": "Reviewer BLOCKED / Adjudicator 退回且整改放弃时按此撤销集成",
    },
    "redacted_receipts": {
        "lease": "lease_id=L-7d36850cdfea513f, role=implementer, fencing_counter=1, acquired_at=1798257116, expires_at=1798264316, token 已脱敏（Req 11.2）",
        "claim": "assignment_id=A-5cf67aa249fa80220e99833d, step S-1798254737171-e8bebb68 status=in_progress, action=fix, target_file=rust_ext/src/daemon/route_matrix.rs",
        "role_contract": "RC-T-1798254669712-9c7367bc-executor-0, skill=cw-executor-senior-engineer v1, prompt_template=cw.aprime.executor.startup.v5, prompt_hash=sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed",
    },
    "artifacts_sha256": {name: sha256_file(EV / name) for name in ARTIFACTS},
}

out = EV / "manifest.json"
out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("manifest written:", out)
print("manifest sha256:", sha256_file(out))
