"""GATE-A 契约测试（AC-A4，任务卡 T-1797831688180-2903f7c0）。

职责边界（见 docs/governance/gate-observer-v1.md 第 11 节）：
  - 本文件验证 cw-gates/1 冻结接口的「外形 + 字节 + 打包」契约：
    schema 拒绝非法结构、冻结正例字节链自洽、历史样本可复原且最小差异、
    故障注入可转红。
  - 本文件不实现判定引擎（suite/new_ids/integrity/trace/receipt 语义判定
    属于观察器），不调用 B 侧源文件，不依赖当前会话或本机绝对路径。

冻结正例来源：本次 Call Warden 冻结提交的 interface/positive，字节级内嵌于
下方常量（FROZEN_*），其 SHA256 已与派工冻结声明核对一致。

参考解释器：Python 3.14.3（jsonschema 4.25.1）。运行方式：
  python -B -m pytest --noconftest -p no:cacheprovider tests/test_gate_observer_contract.py --junitxml=<树外新件>
  python -B tests/test_gate_observer_contract.py            （unittest 独立可跑）

plan_sha256 两种约定（均为「计划原始字节」语义，见 contract.md L19）：
  - 冻结正例：plan.json 分发文件原始字节（含缩进与尾换行）；
  - history 变体：plan 对象规范化字节（键排序紧凑 UTF-8、无 BOM、无尾换行，
    test-plan.md L4）。
"""

import hashlib
import json
import os
import tempfile
import unittest

import jsonschema

FROZEN_PLAN_SHA256 = '34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036'
FROZEN_RUN_SHA256 = '4c999383c562de16105b48df1a334fca035cd7e9af35dd9b1bf2c08c688675f5'

FROZEN_PLAN_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "binding": {\n    "workspace_instance_id": "sample-ws",\n    "task_id": "SYNTHETIC-TASK",\n    "step_ids": [\n      "s1"\n    ],\n    "contract_revision": 1,\n    "contract_sha256": "1111111111111111111111111111111111111111111111111111111111111111",\n    "baseline_commit": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",\n    "candidate_commit": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",\n    "artifact_sha256": "2222222222222222222222222222222222222222222222222222222222222222",\n    "review_round": 1,\n    "verdict_id": "sample-v",\n    "reviewer_pass_event_id": 101,\n    "environment_sha256": "3333333333333333333333333333333333333333333333333333333333333333",\n    "runner_version": "sample/1"\n  },\n  "required_ac": [\n    "AC-1",\n    "AC-2",\n    "AC-3",\n    "AC-4"\n  ],\n  "checks": [\n    {\n      "check_id": "tests.required",\n      "ac_id": "AC-1",\n      "kind": "suite",\n      "source": "required.xml",\n      "format": "pytest-junit",\n      "required": [\n        "test_demo.py::test_one"\n      ]\n    },\n    {\n      "check_id": "tests.fresh",\n      "ac_id": "AC-1",\n      "kind": "new_ids",\n      "source": "added.xml",\n      "format": "pytest-junit",\n      "baseline": "base.txt",\n      "candidate": "candidate.txt"\n    },\n    {\n      "check_id": "tests.rust",\n      "ac_id": "AC-1",\n      "kind": "suite",\n      "source": "libtest.log",\n      "format": "rust-libtest",\n      "required": [\n        "case::one"\n      ]\n    },\n    {\n      "check_id": "file.leaf",\n      "ac_id": "AC-2",\n      "kind": "integrity",\n      "source": "frozen.txt",\n      "expected_sha256": "e80b71cd14d3cbd65f4173abcbfcf01a545dbca32a72d575108b553a648cc96f"\n    },\n    {\n      "check_id": "event.order",\n      "ac_id": "AC-3",\n      "kind": "trace",\n      "source": "trace.json",\n      "order": [\n        "verdict.pass",\n        "reviewer_pass",\n        "accepted",\n        "readback",\n        "apply",\n        "close"\n      ],\n      "forbid": []\n    },\n    {\n      "check_id": "no.verdict",\n      "ac_id": "AC-3",\n      "kind": "trace",\n      "source": "deny.json",\n      "order": [\n        "attempt",\n        "reject.missing_verdict"\n      ],\n      "forbid": [\n        "verdict.pass",\n        "apply",\n        "close"\n      ]\n    },\n    {\n      "check_id": "rpc.replay",\n      "ac_id": "AC-4",\n      "kind": "receipt",\n      "source": "replay.json",\n      "fields": [\n        "event_id",\n        "status",\n        "assignment_id"\n      ]\n    }\n  ]\n}\n'

FROZEN_RUN_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "binding": {\n    "workspace_instance_id": "sample-ws",\n    "task_id": "SYNTHETIC-TASK",\n    "step_ids": [\n      "s1"\n    ],\n    "contract_revision": 1,\n    "contract_sha256": "1111111111111111111111111111111111111111111111111111111111111111",\n    "baseline_commit": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",\n    "candidate_commit": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",\n    "artifact_sha256": "2222222222222222222222222222222222222222222222222222222222222222",\n    "review_round": 1,\n    "verdict_id": "sample-v",\n    "reviewer_pass_event_id": 101,\n    "environment_sha256": "3333333333333333333333333333333333333333333333333333333333333333",\n    "runner_version": "sample/1"\n  },\n  "plan_sha256": "34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036",\n  "attempt_id": "synthetic-01",\n  "files": {\n    "added.xml": "d3249e1c83a54e851b2a13bd21f01bb32c77fce3e38cf61bc53dc2ba79ec4300",\n    "base.txt": "b11b6cedffb5a33c665a78c4dcea67ea096d578ae82a7db1968cfd5e0ef4a2b3",\n    "candidate.txt": "65e5eab795ecd5affafa223cf2095a1e9a25e256cc1cbc49c3c26010b1034ed0",\n    "deny.json": "f2f0338b54e053b514f68a4db54f5c7c18415d3a1052897e99537df65dea61a0",\n    "frozen.txt": "e80b71cd14d3cbd65f4173abcbfcf01a545dbca32a72d575108b553a648cc96f",\n    "libtest.log": "1a0e5784a218f7b67b1d13e1786ed6a2584a162df2186280b0c5a7ed5abcc4fd",\n    "replay.json": "fdbd0c7d3f26be90f0b9ac4a905b86757c9f108bc113affd1c171050c70badec",\n    "required.xml": "61bf1089ab5438c479c5b80b6a8a3500147d3362c0bd0f4ce7dfec4cbd7b041b",\n    "trace.json": "859ba0fbcf8965958af749007945c7e42714d2b1b5a172cd8d54052ba5b7b2c6"\n  },\n  "exit_codes": {\n    "required.xml": 0,\n    "added.xml": 0,\n    "libtest.log": 0\n  }\n}\n'

FROZEN_EXPECTED_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "plan_sha256": "34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036",\n  "run_sha256": "4c999383c562de16105b48df1a334fca035cd7e9af35dd9b1bf2c08c688675f5",\n  "status": "PASS",\n  "checks": [\n    {\n      "check_id": "tests.required",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "tests.fresh",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "tests.rust",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "file.leaf",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "event.order",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "no.verdict",\n      "status": "PASS",\n      "reason": "OK"\n    },\n    {\n      "check_id": "rpc.replay",\n      "status": "PASS",\n      "reason": "OK"\n    }\n  ]\n}\n'

FROZEN_LEAF_TEXTS = {'added.xml': '<testsuites><testsuite tests="1" failures="0" errors="0" skipped="0"><testcase classname="test_demo" name="test_two"/></testsuite></testsuites>\n', 'base.txt': 'test_demo.py::test_one\n', 'candidate.txt': 'test_demo.py::test_one\ntest_demo.py::test_two\n', 'deny.json': '[\n  {\n    "seq": 1,\n    "action": "attempt",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": null\n  },\n  {\n    "seq": 2,\n    "action": "reject.missing_verdict",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": null\n  }\n]\n', 'frozen.txt': 'fixture\n', 'libtest.log': 'running 1 test\ntest case::one ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n', 'replay.json': '{\n  "first": {\n    "event_id": 23,\n    "status": "in_progress",\n    "assignment_id": "a1"\n  },\n  "replay": {\n    "event_id": 23,\n    "status": "in_progress",\n    "assignment_id": "a1"\n  },\n  "extra_writes": 0\n}\n', 'required.xml': '<testsuite tests="1" failures="0" errors="0" skipped="0"><testcase classname="test_demo" name="test_one"/></testsuite>\n', 'trace.json': '[\n  {\n    "seq": 1,\n    "action": "verdict.pass",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  },\n  {\n    "seq": 2,\n    "action": "reviewer_pass",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  },\n  {\n    "seq": 3,\n    "action": "accepted",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  },\n  {\n    "seq": 4,\n    "action": "readback",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  },\n  {\n    "seq": 5,\n    "action": "apply",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  },\n  {\n    "seq": 6,\n    "action": "close",\n    "task_id": "SYNTHETIC-TASK",\n    "step_id": "s1",\n    "round": 1,\n    "verdict_id": "sample-v"\n  }\n]\n'}

SOURCES = [{'task_id': 'T-1797728137302-c2cc69ac', 'source': 'req15-r2-compat-alm-20261219/integration/r2/hold.md', 'sha256': '99af38a83c37e0666c475138a2c0f86e98922a8f0a6a26f45cc8cae66b530121'}, {'task_id': 'T-1797728137302-da9c9422', 'source': 'req15-r2-compat-alm-20261219/integration/alm/hold.md', 'sha256': '9378f2227b2aadbf299876f65994e8de5c28434a7cf6a351a168af9d5578bde0'}, {'task_id': 'T-1797761922369-afb011f7', 'source': 'req15-repair-20261220/integration/r2/decision.md', 'sha256': '3a1ea11ec4a803d44b823359974148b3b857d72515554a44ce8549f934f3d5f4'}, {'task_id': 'T-1797761922369-aed3e909', 'source': 'req15-repair-20261220/integration/alm/decision.md', 'sha256': '173e70f9b28e877cf46351eefb809aa13a008a600605e6f5d547360790b49493'}]

# ---- 全局 reason 契约的冻结候选报告（AC-A2 正例与防倒退红样字节） ----
# 逐字节内嵌自冻结候选原件，SHA256 与冻结 reconciliation 一致：
#   BAD   f775e31e26d2a5d1dc67181c089836cb272bf65ab2f223a2f8979c5d52b6c2b5
#   STALE a2c6ecb480fc4fd06372d91aed15e24ea31202bc5bc194e88e045c2ce30ced7c
GLOBAL_BAD_REPORT_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "plan_sha256": "34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036",\n  "run_sha256": "f090142a402de82e454370021641f25efe92d1a951903592f6786c2ec3904fb8",\n  "status": "INCOMPLETE",\n  "reason": "INVALID_INPUT",\n  "checks": []\n}\n'

GLOBAL_STALE_REPORT_LEGACY_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "plan_sha256": "34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036",\n  "run_sha256": "9a9b77dd97b40c46634ba9f0674eb1c9a3bb2d96e8a26d2fd252bf3e468624af",\n  "status": "STALE",\n  "checks": [\n    {\n      "check_id": "tests.required",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "tests.fresh",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "tests.rust",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "file.leaf",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "event.order",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "no.verdict",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "rpc.replay",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    }\n  ]\n}\n'

# 旧 STALE 报告 + 顶层 reason=BINDING_MISMATCH（新 schema 下的正例形态）。
GLOBAL_STALE_REPORT_JSON = '{\n  "version": "cw-gates/1",\n  "mode": "observe",\n  "plan_sha256": "34e85ee231ae645787d16430d279c95c2fcfcc46c6a1b675c1947849472b5036",\n  "run_sha256": "9a9b77dd97b40c46634ba9f0674eb1c9a3bb2d96e8a26d2fd252bf3e468624af",\n  "status": "STALE",\n  "reason": "BINDING_MISMATCH",\n  "checks": [\n    {\n      "check_id": "tests.required",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "tests.fresh",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "tests.rust",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "file.leaf",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "event.order",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "no.verdict",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    },\n    {\n      "check_id": "rpc.replay",\n      "status": "STALE",\n      "reason": "BINDING_MISMATCH"\n    }\n  ]\n}\n'

# 旧版（BASE 85a2b5e9…）$defs.report 原样内嵌：复现旧版行为做红样对照
# （旧版无 reason 属性：BAD 被拒、缺顶层 reason 的 STALE 被接受）。
OLD_REPORT_DEF = {'type': 'object',
 'additionalProperties': False,
 'required': ['version', 'mode', 'plan_sha256', 'run_sha256', 'status', 'checks'],
 'properties': {'version': {'const': 'cw-gates/1'},
                'mode': {'const': 'observe'},
                'plan_sha256': {'type': ['string', 'null'], 'pattern': '^[0-9a-f]{64}$'},
                'run_sha256': {'type': ['string', 'null'], 'pattern': '^[0-9a-f]{64}$'},
                'status': {'enum': ['PASS', 'FAIL', 'INCOMPLETE', 'STALE']},
                'checks': {'type': 'array',
                           'items': {'type': 'object',
                                     'additionalProperties': False,
                                     'required': ['check_id', 'status', 'reason'],
                                     'properties': {'check_id': {'$ref': '#/$defs/identifier'},
                                                    'status': {'enum': ['PASS',
                                                                        'FAIL',
                                                                        'INCOMPLETE',
                                                                        'STALE']},
                                                    'reason': {'$ref': '#/$defs/identifier'}}}},
                'diagnostics': {'type': 'array', 'items': {'type': 'object'}}}}

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE_DIR = os.path.join(HERE, "fixtures", "gate_observer_v1")
SCHEMA_PATH = os.path.join(FIXTURE_DIR, "schema.json")
HISTORY_PATH = os.path.join(FIXTURE_DIR, "history.json")

# 原因码全集（vectors.json / 规范第 5 节）
REASON_CODES = {
    "OK",
    "HASH_MISMATCH",
    "NEW_IDS_MISMATCH",
    "RECEIPT_MISMATCH",
    "TRACE_MISMATCH",
    "MISSING",
    "INVALID_INPUT",
    "TEST_FAILED",
    "BINDING_MISMATCH",
}

# 五个案例的预期负例原因（与 test-plan 四张历史卡 + 缺 verdict 对照一致）
CASE_IDS = [
    "hist-r2-leaf-drift",
    "hist-alm-trace-missing",
    "hist-r2-receipt-mismatch",
    "hist-alm-new-ids-mismatch",
    "extra-trace-missing-verdict",
]

NEGATIVE_REASONS = {
    "hist-r2-leaf-drift": "HASH_MISMATCH",
    "hist-alm-trace-missing": "MISSING",
    "hist-r2-receipt-mismatch": "RECEIPT_MISMATCH",
    "hist-alm-new-ids-mismatch": "NEW_IDS_MISMATCH",
    "extra-trace-missing-verdict": "TRACE_MISMATCH",
}

# 每个案例正→负的最小差异声明：mutated=双端均在且文本不同的叶子；
# removed=仅正例有的叶子；files_updated=run.files 摘要随之更新的叶子。
DELTA_SPEC = {
    "hist-r2-leaf-drift": {"mutated": {"frozen.txt"}, "removed": set(), "files_updated": set()},
    "hist-alm-trace-missing": {"mutated": set(), "removed": {"trace.json"}, "files_updated": set()},
    "hist-r2-receipt-mismatch": {"mutated": {"replay.json"}, "removed": set(), "files_updated": {"replay.json"}},
    "hist-alm-new-ids-mismatch": {"mutated": {"added.xml"}, "removed": set(), "files_updated": {"added.xml"}},
    "extra-trace-missing-verdict": {"mutated": {"deny.json"}, "removed": set(), "files_updated": {"deny.json"}},
}

# 负例 failed_check_id 应指向的检查（其 source 即被改/删的叶子）
DELTA_CHECK_SOURCE = {
    "hist-r2-leaf-drift": "frozen.txt",
    "hist-alm-trace-missing": "trace.json",
    "hist-r2-receipt-mismatch": "replay.json",
    "hist-alm-new-ids-mismatch": "added.xml",
    "extra-trace-missing-verdict": "deny.json",
}


def _reject_constant(value):
    raise ValueError("non-finite JSON constant: %s" % value)


def _no_duplicate_keys(pairs):
    seen = set()
    for key, _ in pairs:
        if key in seen:
            raise ValueError("duplicate JSON key: %r" % key)
        seen.add(key)
    return dict(pairs)


def strict_load(text):
    """严格 JSON 加载：拒绝重复键与非有限数（schema 外形之外的语义前置）。"""
    return json.loads(text, object_pairs_hook=_no_duplicate_keys, parse_constant=_reject_constant)


def load_schema():
    with open(SCHEMA_PATH, "rb") as handle:
        return strict_load(handle.read().decode("utf-8"))


def load_history():
    with open(HISTORY_PATH, "rb") as handle:
        return strict_load(handle.read().decode("utf-8"))


def canon_bytes(obj):
    """history 变体的 plan/run 规范化字节：键排序、紧凑、UTF-8、无 BOM、无尾换行。"""
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def sha_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha_text(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def validator_for(schema):
    jsonschema.Draft202012Validator.check_schema(schema)
    return jsonschema.Draft202012Validator(schema)


def old_report_validator():
    """复现 BASE 版 $defs.report 的验证器（防倒退红样对照用）。"""
    schema = load_schema()
    schema["$defs"]["report"] = OLD_REPORT_DEF
    return validator_for(schema)


def check_source_union(plan_obj):
    """plan 声明的全部输入叶子（source/baseline/candidate 的并集）。"""
    union = set()
    for chk in plan_obj["checks"]:
        union.add(chk["source"])
        if chk["kind"] == "new_ids":
            union.add(chk["baseline"])
            union.add(chk["candidate"])
    return union


class TestFrozenPositiveInterop(unittest.TestCase):
    """冻结正例字节级互操作对照（全部字节内嵌，不读任何本机路径）。"""

    @classmethod
    def setUpClass(cls):
        cls.plan_obj = strict_load(FROZEN_PLAN_JSON)
        cls.run_obj = strict_load(FROZEN_RUN_JSON)
        cls.report_obj = strict_load(FROZEN_EXPECTED_JSON)
        cls.validator = validator_for(load_schema())

    def test_frozen_plan_file_bytes_hash(self):
        self.assertEqual(sha_bytes(FROZEN_PLAN_JSON.encode("utf-8")), FROZEN_PLAN_SHA256)

    def test_frozen_run_file_bytes_hash(self):
        self.assertEqual(sha_bytes(FROZEN_RUN_JSON.encode("utf-8")), FROZEN_RUN_SHA256)

    def test_frozen_leaf_digests_match_run_index(self):
        for name, digest in self.run_obj["files"].items():
            self.assertIn(name, FROZEN_LEAF_TEXTS)
            self.assertEqual(sha_text(FROZEN_LEAF_TEXTS[name]), digest, name)

    def test_frozen_run_binds_plan_file_bytes(self):
        self.assertEqual(self.run_obj["plan_sha256"], FROZEN_PLAN_SHA256)

    def test_frozen_strict_load_rejects_nothing(self):
        for text in (
            FROZEN_PLAN_JSON,
            FROZEN_RUN_JSON,
            FROZEN_EXPECTED_JSON,
            FROZEN_LEAF_TEXTS["trace.json"],
            FROZEN_LEAF_TEXTS["deny.json"],
            FROZEN_LEAF_TEXTS["replay.json"],
        ):
            strict_load(text)

    def test_frozen_five_objects_validate_against_schema(self):
        self.validator.validate(self.plan_obj)
        self.validator.validate(self.run_obj)
        self.validator.validate(self.report_obj)
        self.validator.validate(strict_load(FROZEN_LEAF_TEXTS["trace.json"]))
        self.validator.validate(strict_load(FROZEN_LEAF_TEXTS["deny.json"]))
        self.validator.validate(strict_load(FROZEN_LEAF_TEXTS["replay.json"]))

    def test_frozen_binding_consistency(self):
        self.assertEqual(self.plan_obj["binding"], self.run_obj["binding"])

    def test_frozen_expected_checks_align_with_plan(self):
        self.assertEqual(
            [chk["check_id"] for chk in self.report_obj["checks"]],
            [chk["check_id"] for chk in self.plan_obj["checks"]],
        )
        for chk in self.report_obj["checks"]:
            self.assertEqual(chk["status"], "PASS")
            self.assertEqual(chk["reason"], "OK")

    def test_frozen_required_ac_covered(self):
        ac_in_checks = {chk["ac_id"] for chk in self.plan_obj["checks"]}
        self.assertEqual(ac_in_checks, set(self.plan_obj["required_ac"]))

    def test_frozen_check_ids_unique(self):
        ids = [chk["check_id"] for chk in self.plan_obj["checks"]]
        self.assertEqual(len(ids), len(set(ids)))

    def test_frozen_files_covers_check_sources(self):
        self.assertEqual(set(self.run_obj["files"]), check_source_union(self.plan_obj))

    def test_frozen_exit_codes_scope(self):
        allowed = {
            chk["source"]
            for chk in self.plan_obj["checks"]
            if chk["kind"] in ("suite", "new_ids")
        }
        self.assertEqual(set(self.run_obj["exit_codes"]), allowed)


class TestSchemaRejection(unittest.TestCase):
    """schema 外形拒绝：变异冻结对象，断言 jsonschema 拒绝；并显式记录语义边界。"""

    @classmethod
    def setUpClass(cls):
        cls.validator = validator_for(load_schema())

    def mutated_plan(self, **changes):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan.update(changes)
        return plan

    def mutated_run(self, **changes):
        run = strict_load(FROZEN_RUN_JSON)
        run.update(changes)
        return run

    def mutated_history(self):
        return load_history()

    def assert_invalid(self, obj):
        with self.assertRaises(jsonschema.ValidationError):
            self.validator.validate(obj)

    def test_reject_unknown_version(self):
        self.assert_invalid(self.mutated_plan(version="cw-gates/2"))

    def test_reject_unknown_mode(self):
        self.assert_invalid(self.mutated_plan(mode="enforce"))

    def test_reject_unknown_check_kind(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["checks"][0]["kind"] = "magic"
        self.assert_invalid(plan)

    def test_reject_missing_binding_field(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        del plan["binding"]["runner_version"]
        self.assert_invalid(plan)

    def test_reject_bad_sha256_format(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["binding"]["contract_sha256"] = "nothex"
        self.assert_invalid(plan)

    def test_reject_empty_checks(self):
        self.assert_invalid(self.mutated_plan(checks=[]))

    def test_reject_empty_required_ac(self):
        self.assert_invalid(self.mutated_plan(required_ac=[]))

    def test_reject_empty_step_ids(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["binding"]["step_ids"] = []
        self.assert_invalid(plan)

    def test_reject_path_separator_in_leaf_source(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["checks"][0]["source"] = "../escape.xml"
        self.assert_invalid(plan)

    def test_reject_absolute_path_leaf_source(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["checks"][0]["source"] = "/etc/passwd"
        self.assert_invalid(plan)

    def test_reject_non_integer_exit_code(self):
        run = strict_load(FROZEN_RUN_JSON)
        run["exit_codes"]["required.xml"] = "zero"
        self.assert_invalid(run)

    def test_reject_unknown_report_status(self):
        report = strict_load(FROZEN_EXPECTED_JSON)
        report["status"] = "MAYBE"
        self.assert_invalid(report)

    def test_reject_history_synthetic_false(self):
        history = self.mutated_history()
        history["cases"][0]["synthetic"] = False
        self.assert_invalid(history)

    def test_reject_history_unknown_field(self):
        history = self.mutated_history()
        history["cases"][0]["basis"] = "extra"
        self.assert_invalid(history)

    def test_reject_history_bad_source_sha256(self):
        history = self.mutated_history()
        history["cases"][0]["source_sha256"] = "xyz"
        self.assert_invalid(history)

    def test_boundary_duplicate_check_ids_accepted_by_schema(self):
        # 语义边界记录：check_id 唯一性由观察器语义层负责，schema 只冻结外形。
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["checks"].append(dict(plan["checks"][0]))
        self.assertTrue(self.validator.is_valid(plan))

    def test_boundary_cross_object_binding_drift_accepted_by_schema(self):
        # 语义边界记录：plan/run 的 binding 逐字段一致由语义层负责，单对象校验不覆盖。
        run = self.mutated_run()
        run["binding"]["task_id"] = "OTHER-TASK"
        self.assertTrue(self.validator.is_valid(run))

    def test_boundary_required_ac_mismatch_accepted_by_schema(self):
        # 语义边界记录：required_ac 集与 ac_id 集相等由语义层负责。
        plan = strict_load(FROZEN_PLAN_JSON)
        plan["required_ac"] = ["AC-1", "AC-2", "AC-3", "AC-4", "AC-9"]
        self.assertTrue(self.validator.is_valid(plan))

    def test_boundary_nonzero_extra_writes_accepted_by_schema(self):
        # 语义边界记录：extra_writes=0 由语义层负责，schema 只要求整数。
        receipt = strict_load(FROZEN_LEAF_TEXTS["replay.json"])
        receipt["extra_writes"] = 3
        self.assertTrue(self.validator.is_valid(receipt))

    # ---- 全局 reason 契约（AC-A2 新增 14 例；旧 56 例按名保留） ----
    # 语义依据 docs/governance/gate-observer-v1.md 第 11 节：
    #   全局无效输入报告 = status=INCOMPLETE + checks=[] + 顶层 reason=INVALID_INPUT；
    #   整批绑定漂移 = status=STALE + 顶层 reason=BINDING_MISMATCH + 各已知检查项
    #   status=STALE、reason=BINDING_MISMATCH（整批同态）；
    #   其余报告（PASS/FAIL/普通按项 INCOMPLETE）不得出现顶层 reason。

    def test_accept_report_global_invalid_input(self):
        report = strict_load(GLOBAL_BAD_REPORT_JSON)
        self.assertTrue(self.validator.is_valid(report))

    def test_accept_report_global_stale_binding_mismatch(self):
        report = strict_load(GLOBAL_STALE_REPORT_JSON)
        self.assertTrue(self.validator.is_valid(report))

    def test_accept_report_per_item_incomplete_keeps_original_shape(self):
        report = strict_load(FROZEN_EXPECTED_JSON)
        report["status"] = "INCOMPLETE"
        report["checks"] = [
            {"check_id": "tests.required", "status": "INCOMPLETE", "reason": "MISSING"}
        ]
        self.assertNotIn("reason", report)
        self.assertTrue(self.validator.is_valid(report))

    def test_reject_global_invalid_input_missing_reason(self):
        report = strict_load(GLOBAL_BAD_REPORT_JSON)
        del report["reason"]
        self.assert_invalid(report)

    def test_reject_global_stale_missing_top_reason(self):
        report = strict_load(GLOBAL_STALE_REPORT_LEGACY_JSON)
        self.assertNotIn("reason", report)
        self.assert_invalid(report)

    def test_reject_global_reasons_swapped(self):
        bad = strict_load(GLOBAL_BAD_REPORT_JSON)
        bad["reason"] = "BINDING_MISMATCH"
        self.assert_invalid(bad)
        stale = strict_load(GLOBAL_STALE_REPORT_JSON)
        stale["reason"] = "INVALID_INPUT"
        self.assert_invalid(stale)

    def test_reject_global_stale_wrong_item_reason(self):
        report = strict_load(GLOBAL_STALE_REPORT_JSON)
        report["checks"][0]["reason"] = "INVALID_INPUT"
        self.assert_invalid(report)

    def test_reject_global_stale_wrong_item_status(self):
        report = strict_load(GLOBAL_STALE_REPORT_JSON)
        report["checks"][0]["status"] = "FAIL"
        self.assert_invalid(report)

    def test_reject_report_wrong_status_with_global_reason(self):
        report = strict_load(FROZEN_EXPECTED_JSON)
        report["status"] = "FAIL"
        report["checks"] = [
            {"check_id": "tests.required", "status": "FAIL", "reason": "TEST_FAILED"}
        ]
        report["reason"] = "TEST_FAILED"
        self.assert_invalid(report)

    def test_reject_invalid_input_with_nonempty_checks(self):
        report = strict_load(GLOBAL_BAD_REPORT_JSON)
        report["checks"] = [
            {"check_id": "tests.required", "status": "PASS", "reason": "OK"}
        ]
        self.assert_invalid(report)

    def test_reject_report_extra_unknown_key(self):
        report = strict_load(GLOBAL_BAD_REPORT_JSON)
        report["notes"] = "unknown key must stay rejected"
        self.assert_invalid(report)

    def test_reject_pass_report_with_global_reason(self):
        report = strict_load(FROZEN_EXPECTED_JSON)
        report["reason"] = "OK"
        self.assert_invalid(report)

    def test_red_old_schema_rejects_bad_report(self):
        # 防倒退红样：旧 $defs.report 无 reason 属性，BAD 被旧版拒绝、新 schema 通过。
        report = strict_load(GLOBAL_BAD_REPORT_JSON)
        old = old_report_validator()
        with self.assertRaises(jsonschema.ValidationError):
            old.validate(report)
        self.assertTrue(self.validator.is_valid(report))

    def test_red_old_schema_accepts_stale_without_top_reason(self):
        # 防倒退红样：旧版接受缺顶层 reason 的整批 STALE，新 schema 必须拒绝。
        report = strict_load(GLOBAL_STALE_REPORT_LEGACY_JSON)
        old = old_report_validator()
        self.assertTrue(old.is_valid(report))
        self.assert_invalid(report)


class TestHistorySamples(unittest.TestCase):
    """历史样本：结构、来源绑定、期望一致性、最小差异、临时根复原、无路径凭据。"""

    @classmethod
    def setUpClass(cls):
        cls.history = load_history()
        cls.validator = validator_for(load_schema())

    def case(self, case_id):
        for case_obj in self.history["cases"]:
            if case_obj["case_id"] == case_id:
                return case_obj
        self.fail("case not found: %s" % case_id)

    def test_history_validates_against_schema(self):
        self.validator.validate(self.history)

    def test_history_case_ids_in_order(self):
        self.assertEqual([c["case_id"] for c in self.history["cases"]], CASE_IDS)

    def test_first_four_cases_bind_declared_sources(self):
        for case_obj, source in zip(self.history["cases"][:4], SOURCES):
            self.assertEqual(case_obj["source_task_id"], source["task_id"])
            self.assertEqual(case_obj["source_ref"], source["source"])
            self.assertEqual(case_obj["source_sha256"], source["sha256"])

    def test_extra_case_has_no_source(self):
        case_obj = self.case("extra-trace-missing-verdict")
        self.assertIsNone(case_obj["source_task_id"])
        self.assertIsNone(case_obj["source_ref"])
        self.assertIsNone(case_obj["source_sha256"])

    def test_all_cases_synthetic(self):
        for case_obj in self.history["cases"]:
            self.assertIs(case_obj["synthetic"], True)

    def test_positive_expected_pass(self):
        for case_obj in self.history["cases"]:
            expected = case_obj["positive"]["expected"]
            self.assertEqual(expected["status"], "PASS", case_obj["case_id"])
            self.assertIsNone(expected["failed_check_id"], case_obj["case_id"])
            self.assertEqual(expected["reason"], "OK", case_obj["case_id"])

    def test_negative_expected_fails_with_known_reason(self):
        for case_obj in self.history["cases"]:
            expected = case_obj["negative"]["expected"]
            self.assertIn(expected["status"], ("FAIL", "INCOMPLETE"), case_obj["case_id"])
            self.assertIsNotNone(expected["failed_check_id"], case_obj["case_id"])
            self.assertIn(expected["reason"], REASON_CODES - {"OK"}, case_obj["case_id"])

    def test_negative_reason_codes_match_history(self):
        for case_obj in self.history["cases"]:
            self.assertEqual(
                case_obj["negative"]["expected"]["reason"],
                NEGATIVE_REASONS[case_obj["case_id"]],
            )

    def test_negative_failed_check_targets_delta_leaf(self):
        for case_obj in self.history["cases"]:
            failed = case_obj["negative"]["expected"]["failed_check_id"]
            check = next(
                chk
                for chk in case_obj["negative"]["plan"]["checks"]
                if chk["check_id"] == failed
            )
            self.assertEqual(
                check["source"],
                DELTA_CHECK_SOURCE[case_obj["case_id"]],
                case_obj["case_id"],
            )

    def test_plan_canonical_sha256_binding(self):
        for case_obj in self.history["cases"]:
            for variant in (case_obj["positive"], case_obj["negative"]):
                self.assertEqual(
                    sha_bytes(canon_bytes(variant["plan"])),
                    variant["run"]["plan_sha256"],
                    case_obj["case_id"],
                )

    def test_leaf_digests_match_run_files(self):
        for case_obj in self.history["cases"]:
            for key in ("positive", "negative"):
                variant = case_obj[key]
                for name, text in variant["leaves"].items():
                    if case_obj["case_id"] == "hist-r2-leaf-drift" and key == "negative":
                        continue
                    self.assertEqual(
                        variant["run"]["files"][name],
                        sha_text(text),
                        (case_obj["case_id"], key, name),
                    )

    def test_run_files_covers_check_sources(self):
        for case_obj in self.history["cases"]:
            variant = case_obj["positive"]
            self.assertEqual(
                set(variant["run"]["files"]),
                check_source_union(variant["plan"]),
                case_obj["case_id"],
            )

    def test_exit_codes_scope(self):
        for case_obj in self.history["cases"]:
            variant = case_obj["positive"]
            allowed = {
                chk["source"]
                for chk in variant["plan"]["checks"]
                if chk["kind"] in ("suite", "new_ids")
            }
            self.assertEqual(
                set(variant["run"]["exit_codes"]),
                allowed,
                case_obj["case_id"],
            )

    def test_minimal_diff_between_variants(self):
        for case_obj in self.history["cases"]:
            case_id = case_obj["case_id"]
            pos, neg = case_obj["positive"], case_obj["negative"]
            spec = DELTA_SPEC[case_id]
            self.assertEqual(pos["plan"], neg["plan"], case_id)
            pos_keys, neg_keys = set(pos["leaves"]), set(neg["leaves"])
            self.assertEqual(pos_keys - neg_keys, spec["removed"], case_id)
            self.assertEqual(neg_keys - pos_keys, set(), case_id)
            changed = {k for k in pos_keys & neg_keys if pos["leaves"][k] != neg["leaves"][k]}
            self.assertEqual(changed, spec["mutated"], case_id)
            fpos, fneg = pos["run"]["files"], neg["run"]["files"]
            self.assertEqual(set(fpos), set(fneg), case_id)
            for name in spec["files_updated"]:
                self.assertNotEqual(fpos[name], fneg[name], (case_id, name))
            for name in set(fpos) - spec["files_updated"]:
                self.assertEqual(fpos[name], fneg[name], (case_id, name))

    def test_drift_case_negative_actually_drifts(self):
        case_obj = self.case("hist-r2-leaf-drift")
        pos_leaf = case_obj["positive"]["leaves"]["frozen.txt"]
        neg_leaf = case_obj["negative"]["leaves"]["frozen.txt"]
        self.assertNotEqual(pos_leaf, neg_leaf)
        self.assertEqual(
            sha_text(pos_leaf),
            case_obj["positive"]["run"]["files"]["frozen.txt"],
        )
        self.assertNotEqual(
            sha_text(neg_leaf),
            case_obj["negative"]["run"]["files"]["frozen.txt"],
        )

    def test_missing_case_negative_keeps_index(self):
        case_obj = self.case("hist-alm-trace-missing")
        neg = case_obj["negative"]
        self.assertNotIn("trace.json", neg["leaves"])
        self.assertIn("trace.json", neg["run"]["files"])

    def test_restore_roundtrip_to_temp_evidence_root(self):
        for case_obj in self.history["cases"]:
            for key in ("positive", "negative"):
                variant = case_obj[key]
                with tempfile.TemporaryDirectory() as tmp:
                    root = os.path.join(tmp, "case")
                    evidence = os.path.join(root, "evidence")
                    os.makedirs(evidence)
                    plan_path = os.path.join(root, "plan.json")
                    with open(plan_path, "wb") as handle:
                        handle.write(canon_bytes(variant["plan"]))
                    with open(os.path.join(evidence, "run.json"), "wb") as handle:
                        handle.write(canon_bytes(variant["run"]))
                    for name, text in variant["leaves"].items():
                        with open(os.path.join(evidence, name), "wb") as handle:
                            handle.write(text.encode("utf-8"))
                    with open(plan_path, "rb") as handle:
                        self.assertEqual(
                            sha_bytes(handle.read()),
                            variant["run"]["plan_sha256"],
                            (case_obj["case_id"], key, "plan.json"),
                        )
                    for name in variant["leaves"]:
                        if case_obj["case_id"] == "hist-r2-leaf-drift" and key == "negative":
                            continue
                        with open(os.path.join(evidence, name), "rb") as handle:
                            self.assertEqual(
                                sha_bytes(handle.read()),
                                variant["run"]["files"][name],
                                (case_obj["case_id"], key, name),
                            )

    def test_no_absolute_paths_or_credentials(self):
        with open(HISTORY_PATH, "rb") as handle:
            text = handle.read().decode("utf-8")
        for marker in (
            "C:\\", "C:/", "/Users/", "/home/", "wanpi", "git_work",
            ".codex", "BEGIN ", "PRIVATE KEY", "password", "token=",
            "cw-daemon", "127.0.0.1",
        ):
            self.assertNotIn(marker, text, marker)

    def test_no_self_reference_in_checks(self):
        for case_obj in self.history["cases"]:
            for chk in case_obj["positive"]["plan"]["checks"]:
                self.assertNotIn(chk["source"], ("plan.json", "run.json"))


class TestRedProofs(unittest.TestCase):
    """故障注入：破坏样本后验证机制必须能发现（改绿后再红 = 机制真实有效）。"""

    @classmethod
    def setUpClass(cls):
        cls.validator = validator_for(load_schema())

    def test_red_mutated_leaf_detected_by_digest(self):
        case_obj = load_history()["cases"][0]
        pos = case_obj["positive"]
        mutated = pos["leaves"]["frozen.txt"] + "drift"
        self.assertNotEqual(sha_text(mutated), pos["run"]["files"]["frozen.txt"])

    def test_red_removed_history_case_detected(self):
        history = load_history()
        removed = history["cases"].pop(2)
        ids = [c["case_id"] for c in history["cases"]]
        self.assertNotIn(removed["case_id"], ids)
        self.assertEqual(len(ids), 4)
        with self.assertRaises(AssertionError):
            self.assertEqual(ids, CASE_IDS)

    def test_red_schema_break_detected(self):
        plan = strict_load(FROZEN_PLAN_JSON)
        del plan["binding"]["task_id"]
        with self.assertRaises(jsonschema.ValidationError):
            self.validator.validate(plan)

    def test_red_frozen_plan_text_drift_detected(self):
        mutated = FROZEN_PLAN_JSON.replace('"review_round": 1', '"review_round": 2')
        self.assertNotEqual(mutated, FROZEN_PLAN_JSON)
        self.assertNotEqual(sha_bytes(mutated.encode("utf-8")), FROZEN_PLAN_SHA256)

    def test_red_history_plan_canonical_drift_detected(self):
        variant = load_history()["cases"][0]["positive"]
        plan = json.loads(json.dumps(variant["plan"]))
        plan["binding"]["review_round"] = 2
        self.assertNotEqual(sha_bytes(canon_bytes(plan)), variant["run"]["plan_sha256"])

    def test_red_history_leaf_digest_drift_detected(self):
        variant = load_history()["cases"][3]["positive"]
        mutated = variant["leaves"]["added.xml"].replace('tests="1"', 'tests="9"')
        self.assertNotEqual(mutated, variant["leaves"]["added.xml"])
        self.assertNotEqual(
            sha_text(mutated), variant["run"]["files"]["added.xml"]
        )


if __name__ == "__main__":
    unittest.main()
