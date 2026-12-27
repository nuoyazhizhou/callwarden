"""Send task.report through the controlled holder process (token stays in holder memory)."""

import json
import subprocess
import sys
import time
from pathlib import Path

EV = Path(r"C:/git_work/callwarden/evidence/B5a/20261226-r1")
QUEUE = Path(r"C:/Users/wanpi/AppData/Local/Temp/cw_b5a_ce92b12e_work/queue")
RES = EV / "receipts"
CAND = Path(r"C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/callwarden")
BASELINE = "020d8a49ca5f713ec5c204a9f9d7569d9194bd6c"

RID = "51_report_receipt"
manifest_sha = "sha256:6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad"
diff_text = subprocess.run(
    ["git", "diff", f"{BASELINE}..HEAD", "--", "rust_ext/src/daemon/task_collab_lifecycle.rs"],
    cwd=str(CAND), capture_output=True, text=True, encoding="utf-8",
).stdout

summary = (
    "[T-1798334273140-ce92b12e] B5a fix 完成（dispatch DSP-B5A-20261226-01，唯一 pending 步骤 S-1798334370817-0fefa4a8）。"
    "改动：仅白名单文件 rust_ext/src/daemon/task_collab_lifecycle.rs 的 handle_task_handoff（commit aaaa673e33e80383813d67f85badda0cc9864914，"
    "分支 candidate/b5a-t1798334273140-ce92b12e，基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c，git status --short 干净，diff 仅该文件 +53/-15）。"
    "内容：adjudicator_accepted 事务内校验由「仅 stepless 传非空 step_id 拒绝」扩为双向+真实性判定：同一事务内以 COUNT(*) FROM task_steps 与 step_id 匹配——"
    "(0,None) 放行 task-level 收口；(0,Some) 拒；(_,None) 拒（有步骤任务传 null）；(_,Some) 再查 task_steps 是否存在 (task_id,id)，不存在拒；"
    "三个拒绝分支统一 E_HANDOFF_STEP_REQUIRED，均发生在任何账本/事件写入之前。同步更新 L1457-1460/L1469/L1498-1503/L1788-1796 陈旧注释。"
    "未改全局 null 处理、未改测试、未改其它 outcome 分支；adjudicator_returned 传 null 引用带 step verdict 仍由既有分支报 E_REMEDIATION_VERDICT_STEP_MISMATCH。"
    "行数：前 2512 行 → 后 2550 行（+38）。规则 47 按职责拆分方案（本轮显式豁免同卡拆分，仅记录）："
    "task_collab_report.rs（validate_report_snapshot_authority L25-137 + handle_task_report L138-827）、"
    "task_collab_remediation.rs（handle_task_remediation_create L828-1230）、"
    "task_collab_step_resolve.rs（handle_task_step_resolve L1231-1428）、"
    "task_collab_handoff.rs（handle_task_handoff L1429-2550，内部再按 a) envelope/路由/角色 identity、b) executor report provenance、"
    "c) reviewer_pass verdict provenance、d) adjudicator_accepted 步骤绑定、e) remediation plan、f) 重放/R2 钉扎/回执/assignment 队列分段），"
    "共享 helper 留 task_collab_shared.rs/task_collab_lease.rs；迁移顺序为先纯校验段再写入段、逐批同版回归，按批回滚。"
    "验证：必测集合先以 --list 收集为 2 项（test_task_handoff_stepless_adjudicator_arms_and_step_guard、"
    "test_task_handoff_stepless_task_level_pass_and_blocked_arms），基线首败复现（有步骤任务 adjudicator_accepted step_id=null 返回 Ok，"
    "task_collab_tests_governance.rs:3275 unwrap_err on Ok，rc=101，1 failed）；修复后同版运行两条必测命令均 rc=0："
    "exact 1 passed/0 failed/0 ignored，filter 2 passed/0 failed/0 ignored，逐名核对 2/2 命中、零漏跑/零跳过/零失败。"
    "隔离真实 daemon 往返（候选树 debug 构建 cw-daemon sha256 ccaa33f9…，独占临时 data_root/task.db/registry.db/loopback 动态端口，无共享 daemon）："
    "stepful accepted null→E_HANDOFF_STEP_REQUIRED、stepful accepted 伪造 step→E_HANDOFF_STEP_REQUIRED、错角色 identity→E_HANDOFF_ROLE_IDENTITY_MISMATCH、"
    "陈旧 fencing→E_LEASE_FENCING_STALE、异租约 token→E_LEASE_TOKEN_MISMATCH，全部拒绝且 DB 快照摘要前后一致（task_events 11→11 零新增事件、"
    "task_assignments/task_leases 行逐字段一致无分配完成、task_steps 一致、status 去挂钟字段零漂移）；"
    "stepful accepted 真实 step 成功、同请求异外层 envelope 重放 replayed=true 且 event_id/status 一致零增量；"
    "stepful reviewer_pass null 仍拒；stepful returned null 仍报 E_REMEDIATION_VERDICT_STEP_MISMATCH；stepful returned 真实 step 成功产出 fix_defect。"
    "证据：evidence/B5a/20261226-r1/manifest.json（sha256=" + manifest_sha + "），含基线/候选 SHA、命令原文/退出码/原始日志/结果集合逐名核对、"
    "首败、负例、真实 daemon 往返与零漂移探针、脱敏回执（lease_id=L-bfd60dc79ad5af2c、fencing=1，无 raw token）；"
    "report/handoff/release 脱敏回执在清单冻结后写入 receipts/。未合并/推送/部署/全量刷新（refresh 未执行，留主理人收尾）。交独立 Reviewer。"
)

spec = {
    "id": RID,
    "op": "report",
    "params": {
        "task_id": "T-1798334273140-ce92b12e",
        "step_id": "S-1798334370817-0fefa4a8",
        "summary": summary,
        "success": True,
        "snapshot_id": "46215ce184c213c4",
        "evidence_path": "evidence/B5a/20261226-r1/manifest.json",
        "evidence_hash": manifest_sha,
        "changes": [
            {
                "file_path": "rust_ext/src/daemon/task_collab_lifecycle.rs",
                "hash_before": "3f72bb3ca6ecae6024464b892a6909f4c9f5453d856e07e1d6a34439a965570b",
                "hash_after": "56b178ecd17e32c61523015c7f2271870da725b6ee5fdfd1dbfa9324eeb86fbb",
                "diff": diff_text,
            }
        ],
        "contract_claim": {
            "skill_id": "cw-executor-senior-engineer",
            "skill_version": "1",
            "prompt_hash": "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed",
        },
        "request_id": "req-b5a-ce92b12e-report-1",
    },
}

tmp = QUEUE / f"{RID}.tmp"
tmp.write_text(json.dumps(spec, ensure_ascii=False, indent=2), encoding="utf-8")
tmp.replace(QUEUE / f"{RID}.cmd.json")
result_path = RES / f"{RID}.result.json"
deadline = time.time() + 120
while time.time() < deadline:
    if result_path.is_file():
        data = json.loads(result_path.read_text(encoding="utf-8"))
        print(json.dumps(data, ensure_ascii=False, indent=2)[:4000])
        sys.exit(0 if data.get("ok") else 1)
    time.sleep(0.5)
print("TIMEOUT waiting for", result_path)
sys.exit(2)
