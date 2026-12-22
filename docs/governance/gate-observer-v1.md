# Gate Observer v1 结构化验收规范（REQ-15 / GATE-A）

- 规范对象：cw-gates/1 离线观察器（gate observer）的验收契约与样本打包格式。
- 权威来源：冻结设计 `interface/contract.md`、`interface/positive/`、`interface/vectors.json`（冻结提交 callwarden@d29b835978961f097b1e35f3404468a0c9755832，manifest sha256:1f4c52d5b02efbfce2e7306b15c5a72635bc474172f4274d52be0a3a50be24b2）。本文与其冲突时，以冻结件为准。
- 本卡交付：本文（AC-A1）、`tests/fixtures/gate_observer_v1/schema.json`（AC-A2）、`tests/fixtures/gate_observer_v1/history.json`（AC-A3）、`tests/test_gate_observer_contract.py`（AC-A4）。
- 关联卡：GATE-B（T-1797831688180-30be2142）独立实现解析与观察工具；本卡不依赖、不预置、不代验 B 的任何文件。

## 1. 目的与范围

REQ-15 批准 GATE-A 与 GATE-B 并行离线观察：A 把 cw-gates/1 接口正式化（本规范 + JSON Schema + 历史脱敏正反样本 + 契约测试），B 独立实现 `tools/gate_observer.py` 解析与判定。观察器只做差异核对：把"计划钉住的期望"与"采集到的实际字节/轨迹/回执"逐项比对，输出结构化报告。它不是验收通过的证据，不是发布门禁，也不接入任何真实 gate 或 CI 强制拦截。

本规范覆盖：对象模型（§4）、判定语义（§5）、信任边界（§6）、旧文字 gates.json 迁移（§7）、版本变更（§8）、无权威副作用（§9）、脱敏案例还原（§10）、语义校验边界（§11）、REQ→AC→check_id→输入→判定→证据映射（§12）、验收门禁（§13）。

## 2. 术语

| 术语 | 含义 |
|---|---|
| plan（计划） | 原主理人冻结的观察输入：版本、绑定、必需 AC、检查项列表。对应 `plan.json`。 |
| run（采集索引） | 一次采集的实测元数据：计划字节摘要、尝试 ID、叶子摘要映射、退出码。对应 `run.json`。 |
| report（判定输出） | 观察器输出：总体状态 + 按 plan 顺序列全的逐项 check_id/status/reason。对应 `expected.json` 形状。 |
| trace（动作轨迹） | 治理动作事件数组（seq 严格递增），用于轨迹校验。对应 `trace.json`。 |
| receipt（回执） | first/replay 两次写入的对比对象。对应 `replay.json`。 |
| leaf（叶子） | 采集到的证据文件本身；`run.files` 记录其字节 SHA256。 |
| check（检查项） | plan 中的最小判定单元，五类：suite / new_ids / integrity / trace / receipt。 |
| 负例（红样本） | 在正例副本上只改变目标语义（及必要派生摘要）得到的最小反例。 |

## 3. 冻结来源与兼容性声明

本规范与冻结 cw-gates/1 完全兼容，不新增必填字段、不改原因码、不改判定语义。冻结接口的三份权威件：

1. `interface/contract.md`：文件协议、固定判定语义（五类检查）、版本与后续。
2. `interface/positive/`：合成互操作正例（plan.json / run.json / expected.json / evidence/*）。经字节核对：plan.json 字节 SHA256 = run.plan_sha256（34e85ee2…b5036），run.json 字节 SHA256 = expected.run_sha256（4c999383…675f5），全部叶子摘要与 run.files 一致。
3. `interface/vectors.json`：12 条单次变换向量（POS/DUP/EMPTY/LEAF/REPIn/RPC/ORDER/SIDE/GAP/STALE/BAD/RED），给出期望总体、受检 check_id 与原因码。

`tests/test_gate_observer_contract.py` 以字节级常量内嵌该合成正例（无本机路径、无凭据），对 A 的 schema 做互操作对照；历史样本只引用 sources.json 的 task_id 与摘要哈希，不嵌入真实原件。

## 4. 对象模型

### 4.1 plan（计划）

字段（全部必填，另见 schema `#/$defs/plan`）：

- `version`：常量 `"cw-gates/1"`。
- `mode`：常量 `"observe"`。
- `binding`：绑定对象（workspace_instance_id、task_id、step_ids、contract_revision、contract_sha256、baseline_commit、candidate_commit、artifact_sha256、review_round、verdict_id、reviewer_pass_event_id、environment_sha256、runner_version）。Git 对象 40 位小写十六进制；SHA256 字段 64 位小写十六进制。
- `required_ac`：非空、无重复的 AC 字符串数组；其集合必须等于 checks 声明的 ac_id 集合。
- `checks`：非空数组，每项含唯一 check_id、一个 ac_id、一个 kind；kind 决定专属字段：
  - `suite`：source（叶子文件名）、format（pytest-junit | rust-libtest）、required（非空且不重复的用例名数组）。
  - `new_ids`：source、format、baseline、candidate（同口径收集的完整 ID 每行一个）。
  - `integrity`：source、expected_sha256（64 位小写十六进制）。
  - `trace`：source、order（非空且不重复的动作序列）、forbid（允许为空但不得重复的禁用动作数组）。
  - `receipt`：source、fields（非空且不重复的顶层业务字段名数组）。
- step_ids、required_ac、checks、required、fields、order 均不得重复、不得为空；forbid 允许空。每一项检查都是必需项（没有可选检查）。

### 4.2 run（采集索引）

- `version`/`mode` 常量同 plan；`binding` 必须与 plan.binding 逐字段一致。
- `plan_sha256`：绑定 plan 原始字节（按文件字节 SHA256，小写 64 位）。
- `attempt_id`：非空尝试标识。
- `files`：所有 source/baseline/candidate 的并集到实测叶子摘要的映射；键为单层文件名（ASCII 字母数字开头，后续仅字母数字、点、下划线、连字符；禁路径分隔符、绝对路径、重解析点）。
- `exit_codes`：仅含 suite 与 new_ids 的 source，整数码值。
- 未索引或缺件 → INCOMPLETE/MISSING；已索引叶子与字节不符 → FAIL/HASH_MISMATCH。运行期改动 run 无法越过计划里明确钉住的摘要。禁止相信输入自报的 PASS。

### 4.3 report（判定输出）

- 字段见冻结 `interface/positive/expected.json`：version、mode、plan_sha256、run_sha256、status、checks。
- `checks` 按 plan 顺序列全，每项含 check_id、status、reason。status ∈ {PASS, FAIL, INCOMPLETE, STALE}。
- 全局格式错误不可恢复时：checks=[]、status=INCOMPLETE、reason=INVALID_INPUT。
- 绑定漂移（含 plan_sha256 不符）时：整批 STALE，reason=BINDING_MISMATCH，已知检查项同态。
- 聚合优先级：全局无效输入优先于漂移，之后按项从重聚合 FAIL > INCOMPLETE > PASS。
- 可追加不含原文的 diagnostics 数组（记录涉及的 check_id、文件名、期望/实际摘要或数量）；禁止返回执行授权。稳定输入对应稳定结果，不含本机绝对路径、时间和随机值。

### 4.4 trace（动作轨迹）

事件数组，每项含 seq（整数）、action、task_id、step_id、round、verdict_id（可为 null）。seq 严格递增；事件 task_id、step_id、round 与 binding 一致；verdict_id 若非 null 必须与 binding 一致。正链 verdict.pass、reviewer_pass、accepted、readback、apply、close 要求非空同一 verdict；校验必需有序子序列与禁止动作集合；正反对照均要实际输入。完整轨迹缺必需动作、错序、错域、禁用动作出现 → TRACE_MISMATCH；缺轨迹文件 → MISSING。只证明输入轨迹满足约束。

### 4.5 receipt（回执）

`first` 与 `replay` 同为对象；plan 指定 fields 中的每个字段都应存在且按类型和值相等；`extra_writes` 必须为整数零。违反即 RECEIPT_MISMATCH。不得只比较 event_id。仅支持显式列出的顶层业务字段。

## 5. 固定判定语义（五类检查）

1. **suite**。pytest-junit 支持 testsuite 与 testsuites；普通模块函数按 classname 点分模块转目录加 `.py::name`，保留参数名。只支持可唯一确定的模块级用例；类、歧义及无法映射的输出不得猜测。校验原始 testcase、声明计数、失败/错误/跳过/xfail 及重复项；失败和非零退出不得 PASS。rust-libtest 解析标准 test 路径与 ok/FAILED/ignored、尾行及退出码；截断、无尾行或不一致不得 PASS。两者必须逐名等于冻结 required，禁止只看行数或 rc。
2. **new_ids**。baseline 和 candidate 为同口径收集的 UTF-8 完整 ID 每行一个，不得重复。候选减基线必须非空且逐名等于 source 的实跑集合，同时保留旧集；本版无改名许可。收集差异、旧测冒充新增或新增遗漏 → NEW_IDS_MISMATCH。新增也须全部通过。
3. **integrity**。除 run.files 复算外，与 plan.expected_sha256 独立比较；日志先关流再封存。任何叶子漂移 → HASH_MISMATCH。只认本版平铺清单，嵌套清单不视为已验全部后代。
4. **trace**。见 §4.4。
5. **receipt**。见 §4.5。

原因码以 vectors.json 为准；其他无法解析的输入 → INVALID_INPUT；证据缺失 → MISSING；非零退出或必测集失败 → TEST_FAILED。

## 6. 信任边界

观察器**能**证明的：在受控输入上，声明值与实际字节/结构一致（摘要复算、格式解析、轨迹/回执约束满足）。

观察器**不能**证明的：

- 执行环境真实性（run 中的 SHA、版本、退出码都是外部提供的期望与实测元数据，观察器只比较声明）；
- 输入自报的 PASS（禁止相信）；
- 历史业务是否真实发生过（历史样本是脱敏合成重建，不是原业务回放）；
- 任何治理状态的正确性（观察结果无权改变治理状态）。

运行期篡改 run.json 无法越过 plan 中钉住的摘要（如 integrity 的 expected_sha256、trace 的 order/forbid），但 plan 本身若被篡改则整批 STALE（BINDING_MISMATCH）——plan_sha256 只保证 plan 字节与 run 声明一致，不保证 plan 内容可信。v1 全部观察结果只供差异核对；真实来源认证、正式状态阻断、任意业务语义和全量历史实跑留给之后的设计或 GATE-C/D。不得将模拟样本宣传为已完成真实全卡回放。

## 7. 旧文字 gates.json 迁移

旧自然语言 gates.json（自由文本描述的验收条款）**不自动执行、不推断 PASS**。迁移规则：

1. 旧文字仅作历史文档保留，不具备任何可执行语义；任何"文字里写了通过"都不产生 PASS。
2. 迁移 = 由原主理人显式重发为 cw-gates/1 结构化 plan：绑定真实 workspace/task/step/合同摘要、声明 required_ac 与五类 checks、附 evidence 采集索引；未完成结构化的旧条款一律视为未验收。
3. 迁移后的 plan 同样只供差异核对（v1），不产生正式放行效力；正式放行仍走治理闭环（Executor → Reviewer → Tester → Adjudicator）。
4. 本卡四份新增文件不迁移、不解释、不执行任何旧 gates.json。

## 8. 版本变更

- cw-gates/1 已冻结：schema 以 `const` 钉死 version/mode；未知版本 → INVALID_INPUT，不猜测、不自动升级。
- 任何字段、原因码、判定语义变更必须升版本号（cw-gates/2…），并由原主理人重新核定接口、schema 与 vectors；A、B 两卡均不得自行改版。
- 版本变更后旧版本样本不自动转换；跨版本比对视为无效输入。

## 9. 无权威副作用

观察器（B 卡实现，本卡只约束契约）：

- 只读取显式受控输入；不触发测试本身、不导入受测项目、不执行计划内代码或命令；不接触 daemon、网络、数据库、真实宿主或凭据。
- 结果独立新建，已存在、与输入重叠或无法安全落盘时拒绝覆盖；只有此报告及其父目录可被创建。
- 终端仅输出短摘要；结果生成成功退出 0（包括 FAIL/INCOMPLETE/STALE），调用或输出错误非零；不能把退出码 0 当作验收通过。
- 绝不写入 daemon、任务库、CI 配置或任何治理状态；不改变关单结果。本卡角色自身的治理动作全部经 canonical CLI 完成，与观察器无关。

## 10. 脱敏案例还原（history.json）

`tests/fixtures/gate_observer_v1/history.json` 为单文件离线案例集：`version=cw-gates/1`、`cases` 数组。每个 case 含 `source_task_id`、`source_ref`、`source_sha256`（仅引用冻结 sources.json 的 task_id、来源相对路径与摘要哈希）、`synthetic=true`、`case_id`、`delta`（差异说明）、`positive` 与 `negative` 两个变体。每个变体自含：

- `plan`：完整 plan 对象；
- `run`：完整 run 对象；
- `leaves`：文件名 → 原始 UTF-8 文本（含精确换行）；
- `expected`：期望 status / failed_check_id / reason。

字节规则：

- plan 序列化为键排序、紧凑分隔符、UTF-8 无 BOM、无尾换行；`run.plan_sha256` 按这些字节计算。
- 叶子摘要含精确换行；故意损坏的样本不得自动修复（不做换行翻译、不补 BOM、不修剪空白）。
- 还原步骤：在全新临时目录按字节写出 plan.json、run.json 与全部叶子 → 严格 JSON 解析（拒绝重复键与非有限数）→ schema 校验 → 复算 run.plan_sha256 与 run.files 摘要 → 与 expected 对照。负例仅改变目标语义和必要派生摘要（plan 不变；run 除 files 外不变）。

四张历史卡（第一轮 R2 受管叶漂移 HASH_MISMATCH、第一轮 ALM 只有文案没有真实动作轨迹 MISSING、第二轮 R2 退回结果与重放结果不同 RECEIPT_MISMATCH、第二轮 ALM 旧用例重复计为新增 NEW_IDS_MISMATCH）各含最小合成反例与同形正例；另按 test-plan 附一组缺 verdict 的 trace 正负对照。案例是脱敏合成（synthetic=true），不宣称运行过原业务；无法由本版验证的真实执行/来源认证缺口在 GATE-C/D 处理。

## 11. 语义校验边界（责任分工）

| 校验 | 责任层 | 说明 |
|---|---|---|
| 缺字段、错类型、未知版本/kind、额外键、空 checks、非法摘要格式 | JSON Schema（AC-A2） | Draft 2020-12 自包含，`additionalProperties: false`，`const` 钉版本 |
| 对象重复键、非有限数（NaN/Infinity） | 严格加载（观察器 loader） | JSON 解析层拒绝；schema 无法表达 |
| binding 与 plan 逐字段一致 | 语义校验（观察器） | 跨对象一致性 |
| check_id 唯一、required_ac 集与 ac_id 集相等、step_ids 唯一 | 语义校验（观察器） | 跨条目约束 |
| 文件名大小写别名、Windows 保留名、单件 8 MiB / 全量 64 MiB 限制 | 严格加载（观察器） | 环境级约束；schema 只保证单层名字符集 |
| extra_writes=0、seq 严格递增、trace 子序列/forbid、receipt 字段等值、suite/new_ids 逐名比较 | 观察器判定语义（B 卡） | 固定判定语义，schema 不复刻 |
| XML DTD/实体扩展拒绝 | 观察器解析层 | 安全边界 |

schema 冻结外形；跨对象一致性与安全边界需按上表另验，不能声称仅靠 schema 即可证明业务逻辑。

## 12. REQ→AC→check_id→输入→判定→证据映射

| REQ | AC | 交付物（check 目标） | 输入 | 判定 | 证据 |
|---|---|---|---|---|---|
| REQ-15 | AC-A1 | docs/governance/gate-observer-v1.md | 本文 vs 冻结 interface/contract.md、a/test-plan.md、a/ac-map.md | Reviewer 人工核对兼容性与映射完整性 | 本文 + reviewer 报告 |
| REQ-15 | AC-A2 | tests/fixtures/gate_observer_v1/schema.json | 冻结 positive 5 类对象（plan/run/report/trace/receipt）+ 变异反例（缺字段/错类型/未知版本或 kind/额外键/空 checks/非法摘要） | jsonschema Draft 2020-12：正例全有效、反例全拒绝 | JUnit + 校验输出 |
| REQ-15 | AC-A3 | tests/fixtures/gate_observer_v1/history.json | 4 张历史卡各 1 对正反样本 + 1 组缺 verdict trace 对照 | 临时根复原 + 摘要复算 + 最小差异断言 | JUnit + 复原清单 |
| REQ-15 | AC-A4 | tests/test_gate_observer_contract.py | 冻结正例字节 + 历史样本 + 三类红样突变（破坏 schema/移除历史场景/改一个叶子） | 独立测试全绿 + 突变转红证明 | JUnit 原件 + 运行日志 |

## 13. 验收门禁（GATE-A-1…8 对照）

- GATE-A-1/2/3/4：§12 映射逐项落地；观察程序绝不调用治理写入口或改变关单结果（本卡无观察器实现，只有契约与样本）。
- GATE-A-5：仅新增本卡四个白名单文件，四步每步一文件；第三轮两卡及其树、输入和证据保持原样，R4 暂缓。
- GATE-A-6：原始正反对照、真实收集集合、JUnit 和失败注入位置可复核，逐 AC 响应。
- GATE-A-7：临时环境且无真实治理、宿主或共享副作用；输出排他写，清单各叶复算，所有尝试保留。
- GATE-A-8：独立 Tester 在裁决前对最终 SHA 实跑冻结范围；现场主理人逐项核原件，不以绿色摘要替代。

本卡观察结果不具备正式放行效力；合并前由原主理人用 A 的正式资产与 B 的最终程序做交叉检查（GATE-C/D 及 A×B 交叉验收不在本卡范围）。
