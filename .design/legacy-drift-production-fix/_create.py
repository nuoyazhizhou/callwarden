"""建单脚本（一次执行，幂等保护：按标题查重后创建）。建单成功后回填 task-map.md 回执字段。"""
import json, os, re, subprocess, sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
CW = "cw"
TASK_ID = "T-1796187953825-70595ac9"
TITLE = "第三方遗留生产缺陷收口：cli/journal.py sqlite3 纯净度、query_write_audit_events python facade 缺失、mcp_server.py i18n 回潮"

desc_first = "REQ-PYTEST-BASELINE（GAP 收口）| must | 复评官 V-77b47fd657b586932f18170f warn 行动项：三项第三方并行会话遗留生产缺陷真实建单，防 GAP 孤儿化。GAP#1 cli/journal.py import sqlite3 违例（check_client_purity 软门禁，方案 b' 持久层搬出 cli/）；GAP#2 query_write_audit_events 缺 python facade 与矩阵登记（verify_route_matrix mirror⊆M 红 + 4 测红）；GAP#3 mcp_server.py:127 硬编码中文回潮（baseline_exempt #7 挂账，t() 化+双 catalog 补 key+撤豁免）。硬约束：生产面最小改动、权威审计链零改动、rust_ext 零改动、门禁测试断言本体不动。规划依据 .design/legacy-drift-production-fix/（HEAD f17c628）。只建单不派实施。"

steps = [
    {
        "action": "fix",
        "target_file": "cli/journal.py",
        "target_symbol": "cli/journal.py sqlite3 持久层（import sqlite3 / _SCHEMA / 连接与追加实现）",
        "check_items": "REQ-PYTEST-BASELINE GAP#1：先实跑 py -3 scripts/check_client_purity.py 落 .design/legacy-drift-production-fix/evidence/gates-open.txt（open-01）；按方案 b' 把 sqlite3 持久层搬出 cli/（新模块位置以实跑门禁结果定），cli/journal.py 改薄壳转发，行为与并发语义（tests/test_cli_journal.py）零回归；不得改 check_client_purity.py 与门禁测试断言本体；完成判据 check_client_purity rc=0 + test_check_client_purity_script_exit_zero 转绿",
    },
    {
        "action": "fix",
        "target_file": "server/tools/tools_task.py",
        "target_symbol": "query_write_audit_events（新增 @mcp.tool + _route，模板 audit_verify_chain）",
        "check_items": "REQ-PYTEST-BASELINE GAP#2：server/tools/tools_task.py 沿 audit_verify_chain(:486) 模板补 query_write_audit_events @mcp.tool+_route(READ_ONLY) facade，语义对齐 rust_ext/src/daemon/query_compat_handlers.rs::handle_query_write_audit_events；scripts/gen_route_matrix.py TOOL_MODULES/ROUTE_OVERRIDES 登记；py -3 scripts/gen_route_matrix.py --emit-json 重生成 deliverables/software-company/tool_migration_matrix.json；判据 verify_route_matrix rc=0、tests/test_route_matrix_generation.py 3 测与 tests/convergence/test_m1_route_matrix.py 1 测转绿、--emit-json 二次运行 diff 为空；rust_ext 零改动",
    },
    {
        "action": "fix",
        "target_file": "server/mcp_server.py",
        "target_symbol": "_start_daemon_for_mcp_startup（daemon_http_autostart_failed 的硬编码中文 error 实参）",
        "check_items": "REQ-PYTEST-BASELINE GAP#3：mcp_server.py t() 的 error 硬编码中文改 i18n key（mcp.messages 命名空间，key 名按现有约定），i18n/zh_CN.json 与 i18n/en_US.json 双 catalog 同步补 key；tests/test_mcp_i18n_messages.py 移除 server/mcp_server.py 参数化 baseline_exempt；.design/pytest-baseline-reconciliation/exemptions.md 删 #7 行；判据 test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] 转绿且 -m baseline_exempt --collect-only -q 与清单一致；不得新增任何豁免",
    },
    {
        "action": "test",
        "target_file": ".design/legacy-drift-production-fix/evidence/closure-evidence.md",
        "target_symbol": "closure-evidence.md（收口证据归档）",
        "check_items": "REQ-PYTEST-BASELINE 收口：实跑并归档 py -3 scripts/check_client_purity.py（rc=0）、py -3 scripts/verify_route_matrix.py（rc=0）、pytest tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py tests/convergence/test_m2_client_purity.py tests/test_mcp_i18n_messages.py tests/test_cli_journal.py（全绿 nodeid）；-m baseline_exempt --collect-only -q 与 exemptions.md 一致性输出；git diff --stat 触面对账（限 envelope allowed_edit_scope，rust_ext 与权威审计链零改动）；开工/收尾双 HEAD 登记；无关第三方红登记不处置",
    },
]

def run(args):
    env = dict(os.environ, PYTHONIOENCODING="utf-8")
    p = subprocess.run([CW] + args, capture_output=True, text=True, encoding="utf-8",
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
