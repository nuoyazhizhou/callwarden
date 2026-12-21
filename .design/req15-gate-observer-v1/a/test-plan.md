# GATE-A 验收

使用本机现有 jsonschema 作开发验证，不改依赖配置。建议 Python unittest 独立可跑，避免 pytest 全局插件写库。可在固定解释器执行 python -B -m pytest --noconftest -p no:cacheprovider tests/test_gate_observer_contract.py --junitxml=<树外新件>。独立测试用例不依赖当前会话、本机绝对路径或 B 源文件。用本次 Call Warden 冻结提交的 interface/positive 做互操作对照。schema 冻结外形，跨对象一致性与安全边界需明确另验，不能声称仅靠 schema 即可证明业务逻辑。
history.json 为单文件离线案例集，version=cw-gates/1，cases 数组，每项包含 source_task_id、source_ref、synthetic=true、case_id、delta、positive 和 negative。每个变体自含 plan 对象、run 对象、leaves 文件名到原始 UTF-8 文本、expected 期望状态/失败 check_id/原因；明确 plan 序列化为键排序紧凑 UTF-8 无 BOM、无尾换行，run.plan_sha256 按这些字节。叶子摘要含精确换行，故意损坏的样本不得自动修复。用临时目录还原实际字节，并验证每个负例仅改变目标语义和必要派生摘要。
四对依次体现第一轮 R2 受管叶漂移 HASH_MISMATCH，第一轮 ALM 只有文案没有真实动作轨迹 MISSING，第二轮 R2 退回结果与重放结果不同 RECEIPT_MISMATCH，第二轮 ALM 旧用例重复计为新增 NEW_IDS_MISMATCH。来源见 sources.json。只读摘要，仓内只写 task_id、来源摘要哈希及自制最小样本。不得复制证据树、凭据、真实路径、PKI 或库。额外覆盖缺 verdict 的 trace 正负对照。GATE-C 才做 A×B 全套回放。
执行前冻结测试集合、基线与实际解释器。按项目上下文采用 tokenslim run 对应命令，保留完整机器原件。不可用当前开发中的 observer 自证通过，必须独立判据。独立 Tester 按 acceptance-checklist.json 逐条给出原件索引，任何条目未执行或有矛盾不得派裁决。清单只约束本卡交付质量，不改变其他卡状态。
