"""建单脚本（一次执行，幂等保护：按 task_id 查重后创建）。建单成功后回填 task-map.md 回执字段。"""
import json, os, subprocess, sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
CW = "py -3 cw.py"
TASK_ID = "T-1796201799946-e2c41a07"
TITLE = "GAP#3-rust 生产修复：fresh 库读面 query_write_audit_events 缺表 internal_error（读臂 fail-soft 返空集）"

desc_first = "REQ-RUST-GAP3（GAP 收口）| must | 主理人裁决：第三方域（T-1795584884815-7777ebbc，登记 726d977）遗留生产缺陷建单，防 GAP 孤儿化。fresh/全新库直接调 MCP 读面 query_write_audit_events 返回 internal_error（no such table: write_audit_events）而非空集——写治理表仅在 write grant/commit 懒建，读 handler 裸 prepare 未处理表缺失。planner 取舍方案 a：读臂 prepare 失败且缺表（精确匹配表名）返空数组，读语义：无记录=空集；否决方案 b（注册时预建，触面过大且对存量/旁路恢复库不生效）。硬约束：fs_handlers.rs 与写路径零改动、route/dispatch/注册分发面零改动、python 侧零改动、diff 触面限 rust 读臂与测试。运维前置：收口 T2 复跑需 daemon 新构建 binary 并重启（部署窗口主理人统筹）。规划依据 .design/rust-gap-write-audit-read/（HEAD 0dbcd7e6）。只建单不派实施。"

steps = [
    {
        "action": "fix",
        "target_file": "rust_ext/src/daemon/query_compat_handlers.rs",
        "target_symbol": "handle_query_write_audit_events（prepare 段缺表 fail-soft）",
        "check_items": "REQ-RUST-GAP3 S0：handle_query_write_audit_events 的 conn.prepare 失败时判别 SQLite 缺表错误（精确匹配 no such table: write_audit_events，不得宽匹配任意 no such table），缺表返 Ok(Value::Array(vec![]))；其他 prepare 失败保持 internal_error 现状；limit/校验逻辑与 query_map 收集路径零改动；新增负向单测 test_query_write_audit_events_missing_table_returns_empty（fresh 内存库不建表 → unwrap Ok 且 == []，对齐既有 :9939 测试夹具风格）；判别 API（rusqlite 错误码 vs 消息匹配）按依赖版本实测定（open-01）；fs_handlers.rs 零改动",
    },
    {
        "action": "test",
        "target_file": "rust_ext/src/daemon/query_compat_handlers.rs",
        "target_symbol": "query_compat_handlers tests 模块（单测面全绿）",
        "check_items": "REQ-RUST-GAP3 S1：cargo test 落证据 .design/rust-gap-write-audit-read/evidence/cargo-test-s1.txt——新增缺表单测通过；既有 test_query_write_audit_events_basic_and_receipt_expansion / time_bounds / workspace_filter / limit_semantics / readonly_idempotent 零回归全绿；fs_handlers 治理表既有测试组（append-only 触发器等）全绿（AC-3 写路径语义零变化佐证）；fs_handlers.rs git diff 为空",
    },
    {
        "action": "test",
        "target_file": ".design/rust-gap-write-audit-read/evidence/closure-evidence.md",
        "target_symbol": "closure-evidence.md（收口证据归档）",
        "check_items": "REQ-RUST-GAP3 S2 收口：运维前置——daemon binary 按仓库既有流程重建并重启（stale runtime 会 method_not_found 伪影，部署窗口由主理人放行，窗口未开则先归档 rust 证据并把 T2 复跑登记为待放行项，不得豁免 AC-2）；窗口开启后跑 pytest tests/convergence/test_t2_mcp_full_invocation.py::test_all_mcp_tools_no_defect 落 evidence/t2-green.txt（全绿）；git diff --stat 触面对账（限 envelope allowed_edit_scope：query_compat_handlers.rs + .design/rust-gap-write-audit-read/**，fs_handlers.rs 与注册分发面零出现）；开工/收尾双 HEAD 登记 closure-evidence.md 并逐项甄别锚点漂移",
    },
]

def run(args):
    env = dict(os.environ, PYTHONIOENCODING="utf-8")
    p = subprocess.run(CW.split() + args, capture_output=True, text=True, encoding="utf-8",
                       errors="replace", timeout=180, cwd=REPO, env=env)
    return p.returncode, p.stdout or "", p.stderr or ""

envelope = json.load(open(os.path.join(HERE, "contract-r1-envelope.json"), encoding="utf-8"))

# 幂等：查重
rc, out, err = run(["task", "show", TASK_ID])
if rc == 0:
    print("已存在同 task_id，复用不重复建单：", TASK_ID)
    print(out)
    sys.exit(0)

args = ["task", "create",
        "--workspace-id", "1",
        "--workspace-instance-id", "4baea3ff12c2ea5c",
        "--title", TITLE,
        "--desc", desc_first,
        "--steps", json.dumps(steps, ensure_ascii=False),
        "--task-id", TASK_ID,
        "--identity-policy", "legacy_identity_v1",
        "--task-contract-envelope", json.dumps(envelope, ensure_ascii=False)]
rc, out, err = run(args)
print(out)
print(err, file=sys.stderr)
sys.exit(rc)
