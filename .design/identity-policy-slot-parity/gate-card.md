# gate-card.md · identity-policy-slot-parity

- feature：identity-policy-slot-parity ｜ R 阶段：R3 设计门禁
- 生成时间：2026-12-01 16:30 +0800 ｜ 依据 HEAD：dcc461b987b77fae029eb5b5b36291ce51044d31
- 评审来源：verdict V-444fd55f9f9d4acc3baa71d7 finding RG2-05（单 B T-1796102753284-fb28ec7c 相邻缺陷，fail-closed 方向非绕过，优先级中等）

## 方案对比（≥2，含优缺点与失效模式）

### 方案 A：read 侧对齐（扩展 `policy_from_envelope_payload`，采用）

- 做法：read 侧解析扩展为与 `parse_identity_policy` 逐行等价（单元素数组可解析、0/≥2 元素与双槽位 → None），槽位提取抽共享 helper 双侧共用。
- 优点：**保留 P0-L 已固化的设计意图**（"identity_policies 单元素数组等价单 policy"，role_worker.rs :76-89 注释 + :963-1013 单测）；同时修复 revise（落库后 Unresolved）与 create（回读臂误拒 :3499-3509）两条症状；P0-L repair 路径自动自愈（Already-Resolved 判定变正确）；调用点零改动（签名不变）；CLI 预检零改动（本就同 parse 语义）。
- 缺点/失效模式：两侧解析存在漂移风险 → 缓解：共享 helper 结构性消除；未知 policy 值将变为 `Declared(unknown)` 而非 Unresolved → 调用方既有口径对未知值本就 fail-closed，方向不变。
- 兼容性：字符串槽位字节级不变（分支只新增数组臂）。

### 方案 B：门禁侧收紧（拒绝数组槽位，否决）

- 做法：`parse_identity_policy` 不再接受 `identity_policies`，或 `envelope_has_policy_slot` 只认字符串键。
- 优点：read 侧零改动；envelope 只剩单一槽位形态，最简。
- 缺点/失效模式：**直接违背 P0-L 已固化设计决策与既有单元测试**（:963-1013 显式断言数组等价 + multiple/zero fail-closed），等于推翻他人已关单的有意设计而非修复相邻缺陷；移除已文档化能力，属 breaking change；单 B 门禁臂与 CLI 预检均须反向改动（两处），改动面反而更大。
- 否决理由：修复"两侧不一致"不应通过删除已声明并测试固化的能力实现；若真要收缩槽位语义应另立设计单走正式决策，不属本缺陷单范围。

### 方案 C：落库归一化（persist 时改写数组→字符串，否决）

- 做法：bootstrap/revise 落库前把 `identity_policies` 数组改写为 `identity_policy` 字符串再算 hash 与序列化。
- 优点：read 侧零改动，库内单一 canonical 形态。
- 缺点/失效模式：`contract_hash` 对改写后 payload 计算，与 caller 提交的 `supersedes_contract_hash` 链语义漂移（hash 不再对应 caller 所见 envelope）；侵入两条独立落库路径（task_contract_bootstrap.rs / task_contract_revise.rs），改动面最大；对已落库历史 revision 无法追溯改写（append-only），新旧形态混存。
- 否决理由：破坏 hash-linked 链完整性语义，风险/收益比最差。

## 异常场景矩阵（8 类，处置归属卡 C1 判定矩阵）

1. 缺槽位 `{}`：门禁 Err（单 B 已拒）/ read None → NoContract 区分既有三态，不变。
2. `identity_policy` 空串/全空白：门禁 Err / read None，不变。
3. 槽位非字符串（数字/对象）：门禁 Err / read None，不变。
4. `identity_policies` 0 元素：门禁 Err / read None（本单新增显式 None，原为 None）。
5. `identity_policies` ≥2 元素：门禁 Err / read None（同上）。
6. 双槽位同现：门禁 Err(multiple) / read None（同上）。
7. 未知 policy 字符串/数组元素：门禁 Ok → caller 对 Declared(unknown) fail-closed / read Some(unknown) 同口径，方向不变。
8. 非法 JSON / 非 object payload：read None（Unresolved），不变。

## 未决项（三态）

- **open-01（assumption）**：假设当前任务库中**不存在**已落库的数组槽位 revision（reviewer 于评审阶段发现，推测无生产任务实际踩中）。需确认方式：卡 C3 只读审计实证；若发现，方案 A 下自愈为 Declared(policy)，无需迁移。
- **open-02（open）**：pytest 全量回归与 T-1796112148603-2a733bcc（基线采集，in_progress）并行冲突——**阻塞 step#5（C4 回归对账）**。放行条件：主理人确认基线采集完成或协调执行窗口。cargo 回归不受阻。
- **open-03（confirmed）**：HEAD 已被并行会话前移——实施开工时点必须 `git rev-parse` 重新登记实际 HEAD 至 evidence，实施基线以开工时点为准；本单 allowed_edit_scope 与 query_compat_handlers.rs（当前 git status M，非本单范围）不相交。

## 范围冻结

- 允许：卡 C1（role_worker.rs 单文件生产改动）、C2/C3 测试、C4 证据。**不改**：`parse_identity_policy` 语义与错误信息、claim/next_action 调用方、CLI 预检（cli/main.py 零改动）、create 侧门禁结构、P0-L repair 路径、门禁臂 :1190-1215。
- 回滚：单 commit 交付，独立可 revert；落库数据 append-only 无需数据回滚（方案 A 只读路径变化）。
- 后续 owner：实施 executor（主理人派工）；审计证据 owner 同单。
- 人工 AC 判据冻结于 ac-map.md（每条含方法与判据）。
