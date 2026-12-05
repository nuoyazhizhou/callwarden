# -*- coding: utf-8 -*-
"""Reviewer r3 verdict submission for T-1795466678317-5f23dbcc fix_defect S-0d21409aa12e0c6e6323e474."""
import json
import sys

from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK = "T-1795466678317-5f23dbcc"
STEP = "S-0d21409aa12e0c6e6323e474"
IDENTITY = {
    "agent_id": "reviewer-loopforge-r3",
    "agent_instance_id": "reviewer-loopforge-r3",
    "session_id": "sess-reviewer-loopforge-r3-20261203",
    "model_id": "workbuddy",
    "role": "reviewer",
}
LEASE_TOKEN = "a76d231bd3763910ca70ff8b35d71d0d5821d1ee722bf3bf6606c6351b5bc510"
FENCING = 5

FINDINGS = [
    {
        "id": "F-r3-1",
        "severity": "warn",
        "scope": "adjacent_defect",
        "finding_type": "i18n_reference_integrity",
        "introduced_by_change": False,
        "call_chain": "install.py:803/1251/1259/1268 t() 引用 -> cli.messages.install_check_git/install_git_ok/install_git_missing/install_git_too_old 双 catalog 缺失",
        "impact_radius": "tests/test_i18n_key_existence.py 引用完整性门禁在 HEAD 红（12P/1F）；运行时 t() default 兜底不崩",
        "owner_route": "executor",
        "blocking": False,
        "title": "【相邻缺陷·归属 T-1796110066832-ef0e7350 executor】install.py 4 个 i18n key 双 catalog 缺失致门禁红（非本卡引入，不阻断本卡）",
        "evidence": "并行卡 T-1796110066832-ef0e7350 的 c6a10f3（2026-12-03 10:47:47，早于本整改 commit 8933364 的 10:56:42 约 9 分钟）在 install.py 新增 t(\"cli.messages.install_check_git/install_git_ok/install_git_missing/install_git_too_old\") 引用（git show c6a10f3 -- install.py 实证 4 处新增；66c959b^ 即 c6a10f3 已含引用），i18n/zh_CN.json 与 en_US.json 的 cli.messages 下均无这 4 个 key（脚本实测 MISSING）。亲跑 tests/test_i18n_key_existence.py：12 passed, 1 failed——失败项为上述 4 key（zh_CN 缺少被引用的 key），migration_v62 断言已通过。本卡 F1 目标（migration_v62）已修复并验证；门禁整体红由并行提交引入，修复归属 T-1796110066832 整改路径。",
        "minimal_fix": "由 T-1796110066832 在其整改/收尾路径为 install.py 4 个引用在 i18n/zh_CN.json 与 en_US.json 的 cli.messages 下补 key（en 与 install.py default 原文一致，zh 按先例意译），复跑 tests/test_i18n_key_existence.py 全绿。",
        "acceptance": "tests/test_i18n_key_existence.py 13 项全绿（含 install 4 key）。",
    },
    {
        "id": "F-r3-2",
        "severity": "warn",
        "scope": "in_scope",
        "finding_type": "stale_assertion",
        "owner_route": "executor",
        "blocking": False,
        "title": "【陈旧断言】整改 report/commit message「tests/test_i18n_key_existence.py 13 项全绿」在 8933364 提交态不可复现（实测 12P/1F，失败项为并行引入的 install 4 key）",
        "evidence": "时间线实证：c6a10f3 10:47:47 落地（新引入 4 个缺失 key）-> 66c959b 10:48:20 -> 8933364 10:56:42 提交。executor 测试运行时刻早于 c6a10f3 进入其工作树时该声称属实，提交时已过期。判定为陈旧断言而非断言弱化：8933364 未触 tests/（测试未被改动/跳过/弱化），且 executor 对超范围改动、台账 M 态等更不利事项均全量披露，无放水迹象。",
        "minimal_fix": "无需代码整改；后续在并行提交活跃窗口内，门禁类测试应在提交前一刻复跑，保证提交态断言可复现。",
        "acceptance": "后续提交的测试声称在对应 commit 上可复现。",
    },
    {
        "id": "F-r3-3",
        "severity": "nit",
        "scope": "in_scope",
        "finding_type": "ledger_timing",
        "owner_route": "executor",
        "blocking": False,
        "title": "台账修正句「随本卡关单 chore 一笔入库」已被并行 a8d68b8 提前实现（整改条目已在 HEAD 入库），evidence 文本表述滞后",
        "evidence": "三态实测：66c959b^（=c6a10f3）225 条/本任务 0 条；66c959b 234 条/本任务 9 条（step#2 九条，与 evidence 修正句一致）；工作树原 235/10（8933364 整改条目 M 态）。并行 s13.7 ledger chore a8d68b8（11:34:05）已将含整改条目的 ledger 提交（HEAD=235/10，含 8933364 条目）。实质目标（条目持久化入库）已达成。",
        "minimal_fix": "无需整改；关单 chore 核对台账以 HEAD 为准。",
        "acceptance": "台账含 8933364 条目（已在 HEAD 满足）。",
    },
]

ATTESTATION = (
    "独立复评 T-1795466678317-5f23dbcc 整改 step S-0d21409aa12e0c6e6323e474"
    "（fix_defect，commit 8933364，接替前任 V-b86fd196，identity reviewer-loopforge-r3 与 executor-loopforge-r3 严格分离）。"
    "逐条核验上轮 5 findings：F1 已关闭——migration_v62 双 catalog 补 key，en_US.json 与 db_base.py:5013 default 一字不差，"
    "引用完整性测试中 migration_v62 断言通过；F2 已关闭——step2-evidence.json disclosed_deviations 补披露 104fc14 触碰"
    " task_collab_lifecycle.rs（亲验 +106/-11=117 行、8 hunk、0 处 handoff/E_HANDOFF_STEP_REQUIRED/stepless 改动、"
    "3ca07c9 2026-12-02 11:25:25 吸收时间线属实），台账修正句经三态实测属实。"
    "超范围 db/db_tasks.py 6 行裁定保留：实证基线 66c959b 上 test_gate_reject_defaults_target_and_rework_limit 失败"
    "（KeyError: 'error'，target≠关口时 E_REWORK_LIMIT 限流死），旧代码检查关口自身 rework_count 而递增/返回均在 target；"
    "三方对齐核实（8878bec ledger note 原文「gate_reject 限流按目标步骤 rework_count 计数」、Rust 权威 f3b04f8 出生即"
    " target 基同注释、递增落点 target），修正后 test_db_task_gate_model.py 13P + 回归子集 103P+4 既有"
    " E_TEST_CLIENT_ON_PRODUCTION errors 复跑相符，且该修正同时修复了原始 step2 证据误称 13P 的基线红灯。"
    "触面抽查 8933364 仅 4 文件无夹带。结论 PASS，附 3 条非阻塞 findings：相邻缺陷 install.py 4 key 缺失"
    "（c6a10f3 引入，归属 T-1796110066832）、「13 项全绿」为陈旧断言（时间线判定非弱化）、台账表述滞后（已提前达成）。"
)

params = {
    "task_id": TASK,
    "step_id": STEP,
    "contract_id": "TC-T-1795466678317-5f23dbcc",
    "contract_hash": "sha256:acbb31519845360631673efba0b95a35a5f614ac779d4e17d3cc1a40bbd790a4",
    "contract_revision": 1,
    "role_contract_id": "rcr-T-1795466678317-5f23dbcc-reviewer-r1",
    "role_contract_hash": "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b",
    "role_contract_revision": 1,
    "snapshot_id": "ac59cef4880e3c5f",
    "view_manifest_hash": "6e7e1985f33bce80fa5bfbd5f5c7a8883187438f8ff30590fa2d400569ac2f4f",
    "request_id": "req-reviewer-loopforge-r3-20261203-r1",
    "phase": "blind_first_pass",
    "overall": "pass",
    "attestation": ATTESTATION,
    "amendment_ref": "",
    "clause_results": [],
    "findings": FINDINGS,
    "identity": IDENTITY,
    "lease_token": LEASE_TOKEN,
    "fencing_counter": FENCING,
}

cli = HttpDaemonRpcClient()
res = cli.call("verdict.submit", params)
print(json.dumps(res, ensure_ascii=False, indent=1))
