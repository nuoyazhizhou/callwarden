# cw-gates/1 · 两卡只读接口

本目录是开工前冻结的合成互操作样例，不能用作产品已通过验收的证据。A 负责把接口正式化及准备历史反例，B 负责独立实现解析与观察工具。以本文和 positive 的具体类型、字段、vectors.json 为共同契约。禁止各自新增必填字段、私改原因码或依赖对方未完成的候选。发现歧义交原主理人统一修订。旧自然语言 gates.json 不自动执行或推断 PASS。

## 调用与边界

在 cw-alm 根执行以下建议固定命令。参数以实际绝对路径替换，--out 必须位于独立树外空路径。

~~~text
python -B tools/gate_observer.py --plan <positive/plan.json> --evidence-root <positive/evidence> --out <new/report.json>
~~~

标准库可离线运行。只读取显式受控输入，不触发测试本身、不导入受测项目、不执行计划内代码或命令，不接触 daemon、网络、数据库、真实宿主或凭据。结果独立新建，已存在、与输入重叠或无法安全落盘时拒绝覆盖。只有此报告及其父目录可被创建。终端仅输出短摘要。结果生成成功退出 0，包括 FAIL/INCOMPLETE/STALE，调用或输出错误非零。不能把退出码 0 当作验收通过。绝不接入任何真实 gate 或 CI 强制拦截。

## 文件协议

- UTF-8 无 BOM，JSON 严格解析。对象重复键、非有限数、未知键、类型混淆、空标识、未知版本/种类、重复编号、无断言或必需 AC 无覆盖均不能通过。时间戳不参与判定。按原文件字节 SHA256，小写 64 位。Git 对象 40 位。所有输入仅普通文件，文件名限单层 ASCII 字母数字开头，后续仅字母数字、点、下划线、连字符，禁路径分隔符、绝对路径、重解析点、链接及大小写别名。文件清单按名精确绑定，禁止引用自身。拒绝 XML DTD、实体扩展及非法内容。限制单件 8 MiB、整个读取 64 MiB，流式计数。禁止为读取而扫描整个目录或输出原始载荷。
- plan.json 表示原主理人冻结输入。字段和类型以 positive 为准，version=cw-gates/1，mode=observe。必需字段均非空，step_ids、required_ac、checks、required、fields、order 不得重复和空，forbid 允许空。每项有唯一 check_id，一个 ac_id 及 kind 对应字段。必需 AC 集与声明的 ac_id 集相等。每项都是必需项。
- evidence/run.json 的 plan_sha256 绑定计划原始字节，binding 与计划逐字段一致。各 SHA 和运行版本为外部提供的期望与实测元数据，观察器能比较声明，不能证明执行环境真实。files 是所有 source/baseline/candidate 的并集到实测叶子摘要的映射。exit_codes 仅含 suite 和 new_ids 的 source，整数返回码。attempt_id 非空。未索引或缺件 INCOMPLETE，已索引叶子若与字节不符 FAIL。运行期改动 run 无法越过计划里明确钉住的摘要。禁止相信输入自报的 PASS。
- 输出字段见 positive/expected.json，checks 按 plan 顺序列全，每项含 check_id、status、reason。全局格式错误不可恢复时 checks=[]、status=INCOMPLETE，另加 reason=INVALID_INPUT。无法读取的文件摘要填 null。绑定漂移含 plan_sha256 不符时整批 STALE，reason=BINDING_MISMATCH，已知检查项同态。全局无效输入优先于漂移，之后按项从重聚合 FAIL > INCOMPLETE > PASS。可追加不含原文的 diagnostics 数组，记录涉及的 check_id、文件名、期望/实际摘要或数量。禁止返回执行授权。稳定输入对应稳定结果，不含本机绝对路径、时间和随机值。
- vectors.json 每行依次为用例 ID、对全新正例副本的单次变换、期望总体、受检 check_id、期望原因。星号表示全局。字段增改只在临时副本，更新叶哈希不改 plan。原因码以向量为准，其他无法解析的输入 INVALID_INPUT，证据缺失 MISSING，非零退出或必测集失败 TEST_FAILED。

## 固定判定语义

1. suite。pytest-junit 支持 testsuite 与 testsuites，普通模块函数按 classname 点分模块转目录加 .py::name，保留参数名。只支持可唯一确定的模块级用例，类、歧义及无法映射的输出不得猜测。校验原始 testcase、声明计数、失败/错误/跳过/xfail 及重复项，失败和非零退出不得 PASS。rust-libtest 解析标准 test 路径与 ok/FAILED/ignored、尾行及退出码。截断、无尾行或不一致不得 PASS。两者必须逐名等于冻结 required，禁止只看行数或 rc。
2. new_ids。baseline 和 candidate 为同口径收集的 UTF-8 完整 ID 每行一个，不得重复。候选减基线必须非空且逐名等于 source 的实跑集合，同时保留旧集。本版无改名许可。收集差异、旧测冒充新增或新增遗漏 NEW_IDS_MISMATCH。新增也须全部通过。
3. integrity。除 run.files 复算外，与 plan.expected_sha256 独立比较，日志先关流再封存。任何叶子漂移 HASH_MISMATCH。只认本版平铺清单，嵌套清单不视为已验全部后代。
4. trace。数组以 seq 严格递增，事件 task_id、step_id、round 与 binding 一致，verdict_id 若非 null 则必须与 binding 一致。正链 verdict.pass、reviewer_pass、accepted、readback、apply、close 要求非空同一 verdict；验证必需有序子序列与禁止动作集合，正反对照均要实际输入。完整轨迹缺必需动作、错序、错域、禁用动作出现为 TRACE_MISMATCH。缺轨迹文件为 MISSING。只证明输入轨迹满足约束。
5. receipt。first 和 replay 同为对象，指定 fields 每个都应存在且按类型和值相等，extra_writes 必须为整数零。违反即 RECEIPT_MISMATCH。不得只比较 event_id。仅支持显式列出的顶层业务字段。

## 版本和后续

v1 全部观察结果只供差异核对。真实来源认证、正式状态阻断、任意业务语义和全量历史实跑分别留给之后的设计或 GATE-C/D。不得将模拟样本宣传为已完成真实全卡回放。合并前须由原主理人用 A 的正式资产和 B 的最终程序做交叉检查。
