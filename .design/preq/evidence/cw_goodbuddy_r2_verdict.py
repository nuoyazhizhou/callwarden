#!/usr/bin/env python3
"""Submit one blind_first_pass reviewer verdict for T-1795466681663-26a126dc.

Usage: python cw_goodbuddy_r2_verdict.py <step_index 0|1|2>
"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1795466681663-26a126dc"
CONTRACT_ID = "TC-T-1795466681663-26a126dc"
CONTRACT_HASH = "sha256:c949a719337fc246a05b6a7c8ec04ed836b905aec49a55d8ab66bc598d98d9fc"
ROLE_CONTRACT_ID = "rcl-T-1795466681663-26a126dc-reviewer"
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "ed23702a4a4dfb36"
VIEW_MANIFEST_HASH = "30297c32acd96c4d7ea74e36565ebb7f0a5dd2f2a45da706883168b08641c2bd"
LEASE_TOKEN = "a1bd0057108c32afcfca53b440920b3bdf341df3f870f35688a4cc99d9914ce1"
FENCING = 1

AGENT_ID = "goodbuddy-reviewer-r2"
AGENT_INSTANCE_ID = "goodbuddy-reviewer-r2-inst"
MODEL_ID = "hunyuan-hy"
ROLE = "reviewer"
SESSION_ID = "sess-goodbuddy-r2-1796117821617"

STEPS = {
    "0": {
        "step_id": "S-1795466681671-2715d658",
        "request_id": "req-goodbuddy-r2-blind-s0-20261124-01",
        "attestation": (
            "独立盲评（blind_first_pass）：git show 052e98e 全量 diff 复核，证据文档 54 行齐全"
            "（5 核心文件定位+三方向映射+行锚点+负向选择+daemon 往返+后续计划）；抽查锚点"
            " src/main/index.ts:596-617 权限门/:673-684 safeStorage/:441-451 Continue host fork"
            "/:1593 registerIpcHandlers/:25 ipcChannels import、src/preload/index.ts:2114 exposeInMainWorld、"
            "src/shared/ipc-channels.ts:69-74 agent 通道、src/main/agent/runtime-session-binding-store.ts"
            ":189-252 状态机/:448 claimAcpSession、build/agent-bundle.cjs:100 readTrustedKeyRegistry"
            " 全部逐字命中；goodbuddy HEAD d6e44a68 与证据一致，行数 1912/2114/453/915/1255/7760"
            " 全部吻合。AC①候选三方向+选 3-5 核心文件满足。评审未改任何源码/文档/证据/任务状态。"
        ),
        "clause_results": [
            {
                "clause": "候选方向：Electron 主渲染进程分工/agent 会话管理/桌面分发",
                "result": "pass",
                "evidence": "证据文档第一节三方向→文件映射表齐全：主/渲染分工命中 index.ts/window.ts/preload/index.ts/ipc-channels.ts；会话管理命中 runtime-session-binding-store.ts；桌面分发命中 agent-bundle.cjs/electron.vite.config.ts。抽查 index.ts:596-617 权限门、:441-451 fork、preload:2114 桥、ipc-channels:69-74 通道逐字命中",
            },
            {
                "clause": "选出 3-5 个核心实现文件",
                "result": "pass",
                "evidence": "恰选 5 个核心文件（index.ts 1912 行/preload 2114 行/ipc-channels.ts 453 行/runtime-session-binding-store.ts 915 行/agent-bundle.cjs 1255 行），行数与仓库 HEAD d6e44a68 实测全部吻合；另有辅读 window.ts 与负向选择说明",
            },
        ],
        "findings": [],
    },
    "1": {
        "step_id": "S-1795466681671-27164480",
        "request_id": "req-goodbuddy-r2-blind-s1-20261124-01",
        "attestation": (
            "独立盲评（blind_first_pass）：git show 5ccdcab 全量 diff 复核，11 条借鉴点 63-73 齐全"
            "（可直接落地 6/需改造 3/不适用 2），每条带 file:line 且标注对 callwarden 的意义；"
            "抽查 22 处锚点：19 处逐字精确命中（trusted-ipc-sender.ts:6-17 三重校验+L15 拒绝文案、"
            "binding-store.ts:313 liveBindingPredicate、:359-366 部分唯一索引、:189-252 六类不变量全量、"
            ":654/:664/:671-690 容量驱逐、:40 maximumRows、index.ts:481-486 allowLoadingUnsignedLibraries/disclaim、"
            "agent-bundle.cjs:484-521 canonical 比对 L497+verify L511-516、:274-293 canonicalManifestBytes、"
            "ipc.ts:103/:952/:3263-3547 断言覆盖 213 处），3 处轻微行号偏移（L468→471、L331-333→333-335、"
            "L339-348→346-354）语义全部正确，详见 findings R2-GB-02-01。AC②每条带证据+三分类标注满足。"
            "评审未改任何源码/文档/证据/任务状态。"
        ),
        "clause_results": [
            {
                "clause": "每条可借鉴点带 file:line 证据",
                "result": "pass",
                "evidence": "11/11 条带 file:line。抽查 22 处锚点：19 处逐字精确命中；3 处 2-7 行偏移（L468→471、L331-333→333-335、L339-348→346-354）但均落在同一函数/CHECK 块内，语义引用全部正确（见 findings R2-GB-02-01）",
            },
            {
                "clause": "标注 可直接落地/需改造/不适用",
                "result": "pass",
                "evidence": "三分类齐全：可直接落地 63-68（6 条）、需改造 69-71（3 条）、不适用 72-73（2 条）；不适用条目均注明派生形态归属（白名单桥+sender 校验见 63、digest fail-closed+签名验证见 71）",
            },
        ],
        "findings": [
            {
                "id": "R2-GB-02-01",
                "severity": "🟡",
                "title": "3 处行号锚点偏移（2-7 行），与「17/17 逐字命中」声明有出入；语义全部正确",
                "evidence": "抽查 22 处锚点，19 处逐字精确命中，3 处偏移：69 条 runtime-session-binding-store.ts 的 assertSessionAvailable 证据写 L468、实际 L471（偏 3 行，L468 位于同一事务内 zod parse 语句中）；68 条 PRAGMA journal_mode=WAL/synchronous=FULL/foreign_keys=ON 写 L331-333、实际 L333-335（偏 2 行）；67 条七态集合写 L339-348、实际 L346-354（起点偏 7 行，L339 是同表 binding_id CHECK 起点）。三处均落在同一函数/CHECK 约束块内，语义引用全部正确。",
                "conclusion": "非阻塞：AC「每条可借鉴点带 file:line 证据」满足——锚点真实存在、语义匹配、无静默失败。建议后续把 3 处行号修正为精确值（L471/L333-335/L346-354），或将「逐字命中」声明改为「语义命中」，消除复核口径歧义。",
            }
        ],
    },
    "2": {
        "step_id": "S-1795466681671-27169b9c",
        "request_id": "req-goodbuddy-r2-blind-s2-20261124-01",
        "attestation": (
            "独立盲评（blind_first_pass）：git show 9efefd0 全量 diff 复核（33 插入 4 删除、仅"
            " docs/reports/testcode-11-repo-analysis-2026-11-23.md 1 文件）：分级表 goodbuddy 从"
            "「结构 + README 级」移入「实现级深读」✓（结构级仅剩 orca，实现级行补 goodbuddy 深读"
            "五实现指向二·补 E）；新增二·补 E 段编号 63-73 与 5ccdcab 证据文件 11 条逐条一一对应"
            "✓（标题/锚点/三分类/对 callwarden 意义全量对齐，接续二·补 D 的 62 无断号）；"
            "日期注记与第四节 goodbuddy 一句话定位已更新 ✓；三分类标注每条都有（63-68 可落地/"
            "69-71 需改造/72-73 不适用）✓。报告继承了步骤 2 的 3 处行号偏移，见 findings"
            " R2-GB-03-01，非阻塞。AC③满足。评审未改任何源码/文档/证据/任务状态。"
        ),
        "clause_results": [
            {
                "clause": "分析深度分级表该仓升级为「实现级」",
                "result": "pass",
                "evidence": "git show 9efefd0 diff：goodbuddy 从「结构 + README 级」行移除，加入「实现级深读」行（2026-11-24），结构级仅剩 orca；日期注记追加 goodbuddy 升级实现级深读、第四节 goodbuddy 定位更新为已实现级深读",
            },
            {
                "clause": "可借鉴清单补充条目",
                "result": "pass",
                "evidence": "新增二·补 E 段编号 63-73 共 11 条，与 5ccdcab 证据文件 11 条逐条一一对应（标题/锚点/三分类/对 callwarden 意义全量对齐），接续二·补 D 的 62 无断号；含深读对象、三方向覆盖、复核记录与落地顺序建议",
            },
        ],
        "findings": [
            {
                "id": "R2-GB-03-01",
                "severity": "🟡",
                "title": "二·补 E 段继承步骤 2 的 3 处行号偏移（L468/L331-333/L339-348），「17/17 命中」声明与独立复核有出入",
                "evidence": "报告 69 条写 assertSessionAvailable L468（实际 L471）、68 条写 PRAGMA L331-333（实际 L333-335）、67 条写七态集合 L339-348（实际 L346-354），与 5ccdcab 证据同源；偏移 2-7 行、语义全部正确。报告核心结论（分级表迁移、11 条对齐、三分类齐全）不受影响。",
                "conclusion": "非阻塞：分级表 goodbuddy 已移入「实现级深读」、63-73 与证据 11 条一一对应、三分类每条都有，AC③ 满足。建议与 R2-GB-02-01 一并修正 3 处行号或改命中口径。",
            },
            {
                "id": "R2-GB-03-02",
                "severity": "💭",
                "title": "报告 63 条锚点 ipc.ts:103,952,3263+ 复核全部通过；「覆盖 30+ handler」为保守约数，可换精确计数",
                "evidence": "L103 assertTrustedSender import、L952 registerIpcHandlers 定义、L3263 起断言调用均逐字命中；grep 统计 ipc.ts 中 assertTrustedSender(event 调用 213 处，「覆盖 30+ handler」声明成立且保守。",
                "conclusion": "可选：无需修改；后续维护时可用精确计数替换约数。",
            }
        ],
    },
}


def build_identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-reviewer",
        "provider": "workbuddy",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": SESSION_ID,
        "role": ROLE,
        "runtime_hash": "workbuddy-goodbuddy-reviewer-r2",
    }


def main() -> int:
    step_key = sys.argv[1]
    step = STEPS[step_key]
    client = HttpDaemonRpcClient()
    params = {
        "task_id": TASK_ID,
        "step_id": step["step_id"],
        "contract_id": CONTRACT_ID,
        "contract_revision": 1,
        "contract_hash": CONTRACT_HASH,
        "role_contract_id": ROLE_CONTRACT_ID,
        "role_contract_revision": 1,
        "role_contract_hash": ROLE_CONTRACT_HASH,
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": step["attestation"],
        "clause_results": step["clause_results"],
        "findings": step["findings"],
        "view_manifest_hash": VIEW_MANIFEST_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "request_id": step["request_id"],
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
        "identity": build_identity(),
    }
    res = client.call("verdict.submit", params)
    print(json.dumps(res, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
