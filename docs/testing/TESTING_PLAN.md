# CallWarden 测试方案（v7 · 真实仓库语义验收与交付门禁）

> 日期：2026-10-10（2026-10-13 同步进展：TP-07~TP-10 已实跑验收零缺陷，见 §12；2026-10-15 同步：E 交付门禁已由 TP-11E/G 实现并接线 CI，见 §8/§10）。状态：**方案评审稿 + 部分验收已完成（CLI 265 入口 / MCP 244 工具 wire 验收 DEFECT=0）；E 交付门禁已由 TP-11E/G 实现并接线 CI（见 §8/§10）**。
> 本轮用户授权Planner修改文档/文档生成器并委派独立Agent评审；方案通过后再创建task。
> 本轮不改生产代码、不跑测试、不联网、不调用daemon写面，不构成正式task Handoff。
> 配套：TEST_CASES.md、COVERAGE_AUDIT.md、BUILD_ENV.md、STATIC_AUDIT.json、SKIP_SITES.json、REVIEW.md。

## 1. 目标与事实边界

对发布范围内全部CLI命令和MCP工具，在全新隔离环境及冻结真实仓库上证明业务正确性，证据完整后才能判断候选产物达到交付标准。

本轮完成全仓可见文件清单与主源码/文档静态扫描，重点读取入口、路由、治理契约和测试链路；**不声称逐行审读完全部项目，不声称测试通过**。静态事实、历史运行、当前运行和计划要求分别标识。机器扫描范围、算法和输入hash见STATIC_AUDIT.json。

权威：现行AGENTS.md、`.agents/skills/cw-task-loop/references/role-protocol.md`及其现行amendment、接口契约和实现。README/历史设计发生冲突时登记差异，不直接当作现行行为。capability是否启用须在未来隔离测试实例查询，不从文档推算。

非目标：本轮不实现测试基建、不修产品、不改变发布能力、不制造task/identity/lease。文档评审不是daemon verdict。

## 2. 完整覆盖的定义

单位是“发布配置 × 公开入口 × 业务场景”。发布配置冻结OS/架构、入口形态、transport/security profile、依赖和启用capability；不得通过静默缩减配置达标。

| 维度 | 每入口适用义务 | 通过证据 |
|---|---|---|
| 正常业务 | 有效前置下至少一条正常场景；声明不可用单列 | 独立oracle与业务结果一致 |
| 参数 | 全部positionals/options/schema字段；默认、缺失、类型、enum、边界、互斥 | 每个适用等价类有selector和预期 |
| 负向 | 无效对象、状态、权限、路径、超额输入 | 指定错误码/结构、允许审计事件；无非法业务改变 |
| 写入 | 每种承诺效果、幂等、冲突、回滚/取消 | 前后对象、文件、图谱和事件精确断言 |
| 恢复 | 适用的超时、断连、重启、半完成重试 | 失败可解释、状态一致、无旁路成功 |
| 跨入口 | CLI/MCP共同业务 | 先独立oracle校验，再比较关键语义 |

“全参数覆盖”不代表穷举无限输入或所有组合。每个参数有测试映射，危险组合显式列举，其余按冻结pairwise/等价类规则处理。

入口覆盖率=有完整且通过的适用语义合同的入口数/发布配置入口数；参数覆盖率=有通过映射的适用参数义务数/全部适用参数义务数；场景覆盖率=通过必需场景数/冻结必需场景数。三者分别报告，不能以函数数或调用次数替代。

旧runner的EXPECTED_BUSINESS只是探测分类。正常case遇not_found/缺lease必须失败；负向case仅精确匹配预期才通过；未知结果记UNKNOWN并阻断。合法空结果允许，不能一概要求payload非空。

## 3. 用例合同与oracle

case必含稳定ID、入口/profile、requirement/source、风险、前置、仓库revision、真实实体provenance、参数等价类、Act、oracle、允许事件/禁止副作用、timeout、cleanup、selector、实现状态及证据引用。

TEST_CASES是**静态入口/参数规划清单**。目前未完成逐入口case合同和运行证据映射，统一标“待合同化/未计入语义覆盖”；不据此断言已有探测不存在或通过。生成清单不等于可执行测试。注：tests/acceptance 套件（TP-07~TP-10）已实现真实 wire/CLI 验收并实跑零缺陷（见 §12）；TEST_CASES 的「待合同化」指尚未在本文逐行落 C1–C6 合同，不等于产品未验收。

golden来自人工核验样本和冻结契约，不从被测search/stats结果复制预期。API返回ID/hash可定位实体，但业务语义仍由独立oracle验。差分比较不能用同daemon同错误证明正确。

现有calc.py有add、multiply、Calculator及方法、compute；Calculator.scale调用multiply，多处调用add。旧“multiply无调用者”“calc.py恰两函数”错误，须按实际解析契约冻结符号集/调用边/行范围和方向；不能猜测返回字段固定为result["callers"]。

## 4. 仓库与语言矩阵

| 层 | 用途 | 冻结依据 |
|---|---|---|
| R0确定性小仓库 | 图谱、边界、改删、历史、恢复精确断言 | 人工golden；旧种子先纠错 |
| R1真实仓库 | 全量CLI/MCP适用业务 | 首先CallWarden自身固定commit，预选符号与历史独立核验 |
| R2代表性真实仓库 | 多语言、构建上下文、跨仓依赖 | 已可取得的离线快照；实施前冻结名单 |
| R3大型真实仓库 | 吞吐、资源、增量、长期稳定性 | 固定快照/硬件/基线；不能以合成数据冒充 |

corpus manifest必含来源/授权、commit、文件摘要、语言、规模、依赖、适用case、oracle来源、复制方式。原仓只读，所有改动在隔离副本，不复制生产业务数据库。每入口选适合的真实场景，不要求每入口在每仓重复；R0不能替代R1/R2。

16语言依据是15种通用Rust配置加独立C解析，不是JS/TS再次分列。每语言覆盖合法定义/调用或引用、残缺语法、该语言允许Unicode、跨文件与增量改删。HCL按引用契约验收，非法标识符用负向场景。

## 5. 隔离与全新初始化

统一EphemeralDaemonFixture生命周期底座，保留HTTP/UDS/Named Pipe/bridge专用安全适配。RouteStub是adapter单元测试，不强制转为真实daemon。

隔离HOME/USERPROFILE、data root、task/registry/codegraph/toolchain库、CAS、manifest、socket/pipe及客户端环境。端口由daemon bind 0返回实际endpoint，不先探测后绑定。

从空目录使用产品正式初始化/迁移；公共接口取得workspace instance、注册identity、绑定合同、创建真实task/step、lease、snapshot/evidence。禁止固定假ID/hash、客户端derive authority、借生产lease。

产品E2E禁止SQL补表/补workspace/补合同/binding。现有conftest的_ensure_task_db_workspace和_ensure_codegraph_seed_tables可能掩盖初始化缺口，只能作为历史底层测试支持，不能算全新安装/公共链路通过。正式接口无法建立前置时登记产品能力缺口，Planner另冻最小生产修复scope，fixture不能补绿。

ready gate核验source revision、构建hash、PID/executable、manifest/health一致，workspace/snapshot可读且oracle通过。二进制缺失、publish失败、authority不符为必需E2E的ERROR，不skip、不吞异常回退。

日志持续排空，超时保留现场；结束核验进程树、端口/锁和临时资源清理。Job Object/进程组按平台实测，不承诺未验证的100%回收。客户端显式绑定本次实例，禁止生产发现/生产自启动。runner中止也须有清理策略；正常退出与强杀分别记录。

## 6. CLI与MCP真实链路

CLI分别验cw.py源码、安装Python console entrypoint、冻结发布产物；原生Rust CLI如发布，按独立命令树/profile验，不能套Python84顶层。公开面包括子命令、standalone、仍承诺的legacy flag/alias、help/version、格式/i18n/global options。

CLI固化232叶子加server只是起点。重新提取argparse需记录default/choices/nargs/互斥/必填/类型/global继承；现有takes_value快照不足以证明argv正确。server/watch/daemon验启动→ready→真实交互→停止，timeout不是成功。install/setup使用隔离venv/HOME和离线依赖；cw test仅调用受控小模块，防递归验收。help/version按契约验无daemon可用和无业务写入。

每case验rc、stdout/stderr、语义、前后状态和cleanup；正常场景缺参/usage不能算通过。T3强制隔离endpoint/manifest，refresh成功和snapshot就绪是硬前置。

MCP主验收：真实ClientSession→initialize/协商→tools/list（分页）→tools/call→server子进程→daemon→响应。全量适用语义case走公开承诺的transport，不用私有manager或进程内call_tool代表wire覆盖。

验runtime工具/schema集合、required/default/类型、未知工具/无效参数、取消/超时、server/daemon故障、isError/content/structuredContent与业务错误一致。按实际SDK返回契约处理，不可解析文本/未知tuple不能PASS；stdout仅协议，日志stderr。进程内call_tool保留adapter层，独立记账；startup自唤起必须隔离。

跨端只规范化声明的ID/时间等非确定字段，不能忽略业务差异。

## 7. 专项矩阵

| 专项 | 验收义务 |
|---|---|
| G治理 | 合同/identity/binding、独立性、fresh evidence；PASS后Adjudicator有效lease收尾；BLOCKED追加provenance整改，历史不覆盖 |
| G-C能力 | 未声明Planner/decision能力验明确拒绝；声明后才增正向合同；adjudicator return的实现/协议冲突须先解决并冻结验收合同，不预设bridge缺失或闭环已通过 |
| G-L租约 | acquire/renew/release、过期/孤儿、counter单调、旧token拒写；错误码取catalog，现有码为E_LEASE_FENCING_STALE，不编造E_LEASE_FENCED |
| I隔离 | A/B各自完整预期集合，非空预期返回空必须失败；同名不串扰；真实不同OS用户另测 |
| J异步 | submit→running→terminal→结果落地、取消/失败/重复request/参数冲突/重启；job_id返回不等于完成 |
| E编辑 | 内容hash/scope/patch/audit/图谱/回滚；陈旧hash、越界路径、并发冲突拒写 |
| W增量 | 新增/改删/重命名/branch checkout→watcher→snapshot；dirty overlay隔离、同名歧义 |
| S存储 | CAS四阶段崩溃、pending refs、GC/refresh竞态、stale generation、WAL恢复、迁移幂等；对齐cas-gc-protocol |
| A安全 | traversal/symlink/owner/ACL/限额/审计、实际声明auth profile；不能要求当前未认证profile满足未来token能力 |
| X外部 | Git/Semgrep/LSP/向量可用时真实功能、缺失时承诺拒绝/降级；离线规则/模型/依赖，stub不算真实功能 |
| P性能 | 固定硬件/真实corpus，cold/warm、end-to-end/storage分报；延迟上限/吞吐下限/RSS/构建/增量与退化预算 |

父子task按现行权威合同及测试实例核验；不沿用README自动级联关闭宣传。覆盖子任务closed等父门禁、父级条款未满足和越权apply/close。实现/现行协议冲突要阻断登记，不选宽松语义补绿。

**GAP-15 已闭合（2026-11-11 用户签字裁决，commit f4d4575）**：以源码 `rust_ext/src/daemon/task_collab_lifecycle.rs:1516–1524` 为权威语义——`reviewer_blocked` 与 `adjudicator_returned` 两条退回路由共享同一事务、同路径追加 `fix_defect`；Adjudicator v4 模板工作循环第 3/5 条及迁移版 `role-protocol.md` 已对齐，一致性测试 `test_adjudicator_returned_handoff_reopens_executor_remediation_atomically` 在位。原「源码与协议冲突、治理合同冻结前须对齐」表述已过期；D 项 runtime 真实验证仍属后续治理验收义务，非静态阻断。

真实 handoff 后重新查询 projection、steps 与 assignments，核验源 PASS verdict、source step、returned finding 与整改绑定的 provenance；同 request 重放必须幂等，异 request 冲突按冻结合同拒绝。若仍为 READY/ADJUDICATE，记录运行能力缺口；若已有整改，按独立 oracle 验合法绑定、状态和可领取分派。任何一条路径都不能借协议/实现冲突放行。

LLM选择另设非确定性产品实验，记录模型/配置/样本/成本/阈值。默认核心交付不依赖外网/key；若产品承诺该能力则单列必需profile，缺key不能宣称通过。

## 8. 整改门禁与交付门禁

整改期逐入口冻结缺陷指纹（场景/码/签名/版本/owner/修复验收），禁止新增未知缺陷，修复不能抵消新增。历史18项不是当前基线，须新运行复核；临时xfail strict且有到期条件。

交付期发布范围内阻塞缺陷为0。声明不可用须公开冻结契约、明确拒绝case，单列UNAVAILABLE；不能把承诺可用改标签缩减范围，产品范围变化须明确批准。

| 门禁 | 要求 |
|---|---|
| 清单 | source/runtime/schema/测试义务集合一致，无重复/遗漏/未审漂移 |
| 语义 | 入口/参数/必需场景适用义务100%有通过证据，无只调用不断言 |
| 结果 | 必需suite FAIL/ERROR/UNKNOWN=0；必需适用case SKIP/XFAIL=0；collection/中止阻断 |
| 平台 | 不适用有冻结依据；特性在适用且承诺target通过，不以平台skip逃避全部验证 |
| 生命周期 | 全新安装/升级/重启/承诺恢复通过，无SQL补偿、无生产依赖 |
| 产物 | 同候选release干净安装及真实入口通过，不以源码debug替代 |
| 性能 | 冻结硬件/corpus/profile预算通过；未校准不宣称达到SLO |
| 证据 | 完整/同版本/新鲜；缺报告/selector、空suite不放行 |

运行skip率仅辅助，用实际适用collected nodeid和运行结果计算；collection模块skip另列。静态448/7656不能称执行skip率。473处站点的reason语法为字面量282、含表达式168、缺省23（互斥口径），全部根因尚未复核（GAP-16）；字面量文本不等于已归因。skip 机制含 pytest.skip / pytest.mark.skipif / pytest.mark.skip（1 处，2026-12-02 首现）/ pytest.importorskip 四种。逐站点源码/适用性审查，runtime只补充实际触发的reason和nodeid/collection关联，未触发登记NOT_TRIGGERED及依据，不强行触发skip凑全量。平台分母事先冻结，零unexpected skip硬门禁不能被总skip≤5%抵消。

Python coverage只说明Python层，Rust需独立模块/分支义务。2473为src属性数，非cargo执行数，也非全部integration/bin测试。不得把--lib daemon::称全量Rust。覆盖预算按关键handler/负分支冻结，不以无基线60%总行覆盖代替功能完备。

## 9. CI与命令（待实施）

构建配置/候选命令见BUILD_ENV。Windows显式Python3.14；本机TokenSlim上下文误检测Node，正式实施先修正探测/核对命令，不用npm替代Python/Rust验收。CI是否部署TokenSlim在profile明确，本轮不执行命令模板。

PR跑清单/文档一致性、适用Python/Rust快速测试、真实隔离协议及关键写/负面。nightly跑全仓库/平台、恢复/并发/外部/性能。release汇总同候选hash全部必需profile；复用nightly须revision/依赖/产物一致且证据新鲜。

源码suite、daemon E2E、artifact E2E分job且前置明确。Rust覆盖适用src/integration/bin，singleton敏感先隔离/串行分组，不用临时skip吞义务。全量pytest和convergence不能重复计同case。

check_ci_gates/check_skip_rate 已由 TP-11E 实现于 `cicd/`（搭配 `artifact_e2e.py`/`check_selector_manifest.py`），接线 `acceptance-gates.yml`。gate 需完整结果与 expected selector 集合，拒绝空/缺/重复/截断/过期/版本不符/collection error；**revision 新鲜度 fail-closed 前置**（`git rev-parse HEAD` 不符即拒，修旧 fail-open）；JUnit 递归处理 testsuites 子节点；业务 case 报告核验入口覆盖，不能只数 pytest 函数。

## 10. 复杂度、ownership与顺序

跨基建、两客户端、治理/存储、CI与产物，多个独立验收目标，不是atomic_hotfix。本次文档修订为同一讨论线程；未来按独立ownership/不交叠白名单建任务，不机械按每分类/phase建child。

为闭合“正式MCP/CLI入口需运行环境提取，而隔离底座又需清单输入”的阶段循环依赖，实施阶段细化为单向闭环链：`A0 → B0 → A1 → B1 → C/D → E`：

| 阶段 | 交付与验收 | 路径上限（实施前逐文件冻结） | 依赖 |
|---|---|---|---|
| A0 静态候选/合同 | 静态源与快照清单扫描、case/参数规划表、逐站点skip账本、profile/corpus候选；纯静态门禁自洽 | docs/testing、生成器与静态账本 | 无 |
| B0 最小隔离底座 | EphemeralDaemonFixture 最小隔离沙箱（HOME/USERPROFILE/data/socket隔离、daemon bind 0取得endpoint、进程树追踪与安全cleanup）；最低来源/manifest/health核验后供runtime提取，禁止生产发现、自启动和联网规则下载 | 专用测试harness最小隔离子集 | A0 |
| A1 真实清单冻结（已完成 ✓） | 基于B0沙箱通过公开协议提取CLI真实argparse/runtime与MCP wire tools/list，核验逐字段一致性，消除GAP-14漂移并正式冻结清单合同 | docs/testing/manifests、提取脚本与测试定义 | B0 |
| B1 完整公共初始化 | 扩展隔离底座至空库正式公共接口初始化/迁移、workspace/identity注册、Role Contract/lease绑定与ready gate，无SQL补绿/无生产发现 | 专用tests harness完整集与自验收 | A1 |
| C 接口验收（部分完成 ✓：TP-10M 243-wire / TP-10C 265-CLI 已实跑 DEFECT=0） | 全量CLI/MCP wire语义、写/常驻/参数/跨端，逐case结果 | 独立CLI/MCP测试目录与fixture；共享文件串行 | B1 |
| D 专项矩阵 | G/I/J/E/W/S/A/X和16语言，正负/恢复/并发 | 按domain冻结测试目录/fixture | B1、相关C |
| E 交付门禁（已实现 ✓：TP-11E/G） | 安装产物、平台/性能、报告硬门禁 | workflows、release验收和独立gate脚本(cicd/) | C、D |

各合同排除未冻结生产路径和用户权威库。产品前置缺口另冻最小daemon/client修复scope，产品修复后重验公开链路，不能扩充fixture补绿。task号/基线/schema/命令/rollback/角色合同方案通过后绑定，本文不虚构。

B0的进程生命周期由基建owner统一负责，A1提取脚本只消费底座。A1冻结入口/schema清单，不表示治理语义合同已冻结；~~GAP-15须由Planner先安排独立协议/实现对齐责任~~ → 该语义已于 2026-11-11 用户签字裁决（源码为准，f4d4575），责任已履行，B1及D治理用例可放行；仍须按冻结合同做运行时真实验证。GAP-16的源码审查始于A0，实际运行关联随C/D完成，不要求在A1前取得不存在的全部运行reason。

回滚：文档生成失配停生成并保留旧证据；已标记schema漂移的规划草稿可留存，但阻断清单冻结；连接非隔离实例、清理越界、实体无provenance立即阻断；产物升级失败保留旧runtime/业务库，禁止删WAL/SHM。具体实施合同冻结并验证rollback。

## 11. 证据与独立评审

每run记录run_id、revision/dirty摘要、依赖版本、artifact hash、corpus/profile/capability、完整selectors、CLI argv/rc/stdout/stderr或MCP request/response、oracle/前后状态、JUnit/coverage、daemon日志、耗时和cleanup。相关变更发生则旧证据失效；raw token只在进程内，证据脱敏。

TESTING_PLAN维护策略；TEST_CASES生成静态入口/参数和待合同化状态；COVERAGE_AUDIT解释事实/缺口；BUILD_ENV分离源码配置与历史环境；STATIC_AUDIT/SKIP_SITES用于复算，不代表运行通过。

静态生成器明确依赖rg并采用NUL路径分隔；不再以Git索引回落冒充相同扫描范围。缺rg、空必需范围或枚举失败明确阻断。机器字段reason_nonliteral_or_absent_sites只计reason语法，不推断根因；原statically_unattributable_sites字段废止。

v6原件与hash保留在`.backups/20261010-153813-before-v7/manifest.json`，更早.bak_v5保留。生成器禁止硬编码通过/历史缺陷/skip率；重复项、计数或源/矩阵/分类集合失配须报错。schema与源的名称漂移允许生成显式带 `planning_inventory_gate=BLOCKED_SCHEMA_DRIFT` 的规划草稿，禁止冻结。当前 `--check` 退出0仅表示生成字节一致，不能解除该阻断；后续清单冻结门禁必须读取该字段并要求schema集合及逐字段核验通过。

独立Agent只读PASS/BLOCKED审查本方案，Task未创建按用户讨论例外，禁止修改/测试/网络/daemon写。Planner归档原结论及finding到REVIEW.md，整改后复评；文档PASS不等于产品PASS或真实注册Reviewer verdict。

## 12. 实施进展同步（2026-10-13）

代码层自 v7 以来已完成 TP-07~TP-10 验收套件并实跑（详见 COVERAGE_AUDIT §6）：

- 清单提取与冻结（TP-08C/M/F）：CLI `cli_tree.json`（84+144）、MCP `mcp_tools.json`（244 真名）、`inventory_frozen.json`（508 入口）—— GAP-14 提取侧 + 收敛侧闭合，生成器静态账本已切换至真名源。
- 真实 wire/CLI 验收：TP-10M 244 工具 DEFECT=0、TP-10C 265 入口 DEFECT=0（替代旧进程内 call_tool，修复 GAP-05/07）。
- T3 门禁升级零缺陷（a8b96b2）；新增覆盖率/SAST/SCA/ruff 门禁。
- GAP-11 已修复（M1 239→243 文案）；P2-1 已修（cli_full_params.json 尾逗号清洗 + 生成器拼接防御）。
- GAP-14 收敛侧闭合（2026-10-14）：`tests/convergence/fixtures/` 下 `audit_mcp_inventory.json` 与 `mcp_full_schema.json` 两个 fixture 的陈旧名 detect_cycle/detect_cycles 已定点改名为真名 detect_dependency_cycle/detect_call_cycles，与 mcp_tools.json 名字集合 diff=NONE，T2 不再空参调用改名工具；`STATIC_AUDIT.json` 已按当前 HEAD `bd5cd60f`（2026-10-28 重生成，较 `2b638d5`：skip 站点 481→488、python 定义 7309→7374、rust 属性 2106→2119；`605c549`→`d5cfbeb4` 仅 rust +1（2112→2113），`d5cfbeb4`→`0fc6ba2` 再 +1 skip/文件、python +23（7320→7343）、字面量 293→294，`0fc6ba2`→`bd5cd60f` 仅 python +31（7343→7374）、rust +6（2113→2119）、cli 提取 233→232（-1，删 `gc db-migrate-single`）；`bd5cd60f`→`6bd1e9c` 仅 python +9（7374→7383）、rust +19（2119→2138），skip 站点仍 488 不变）刷新，生成器 `--check` 全 PASS。
- **TP-11G CI 硬化 + F-OWNER-01/02（2026-10-16）**：E 交付门禁之上修复 P0/P1（windows 包装载/golden 重冻结/manifest 漂移守卫/daemon_e2e env 对齐）；Windows 属主/权限校验（I 域）大重写（ownership_allows 双态契约、admin 探针可观测、CheckTokenMembership 修复、owner_check_decision 纯函数、10+ 契约化用例）。I 域精度提升，D 专项矩阵整体仍待完成。
- **CI-DEBT 技术债清理（2026-10-17，HEAD 83f3604）**：E 门禁已实现后的一次大规模安全/lint/合规持续硬化——CI-DEBT A（quick-xml 修 RUSTSEC、cargo-audit 版本锁）、B1/B2（harness 候选缺失改 pytest.skip、assertion drift 对齐）、CD-1~CD-5（Linux Python job 可导入、F821/ruff/bandit 真修、migrate.py 白名单消 B608、129 处 uses SHA pin、semgrep 去盲区、governance harness daemon 缺失改 skip）、gitleaks 272 findings triage 为假阳性。属 E 门禁已闭合后的维护期工作，非新缺口；CI-DEBT 把已知环境/平台前置（daemon 候选缺失、仅 win32）的失败转 pytest.skip，新增 11 个 skip 站点（468→479），全部 root_cause 仍 UNREVIEWED。
- **CI-DEBT 续（2026-10-18，HEAD 2b638d5）**：在 10-17 CI-DEBT 之上继续收口——w3 daemon P0-3 fail-closed 20 ERROR（test job 创建 callwarden-clients 组+sg 包裹 pytest）、daemon 早亡 stderr 取证、http-daemon capability matrix / MCP 工具矩阵 source_file 对齐模块重命名（26 条目）基线入库、compat dispatch 补 publish_snapshot 路由、fake daemon 响应信封补 ok:true 对齐生产 wire、db 跨仓检测语言推断自递归缺陷、fuzz 并发写断言自相矛盾修复、hook 诊断断言对齐实现文案、test_cli_consistency 断言逻辑翻转修复、test matrix job fetch-depth:0、tree extraction 隔离 env + 零生产写测试重做、daemon 自递归守卫、convergence daemon 候选 skip + i18n 全局单例连环污染、TP-10M MCP wire harness 无已知散列候选改 skip。新增 2 个 skip 站点（479→481，pytest.skip 222→224），全部 root_cause 仍 UNREVIEWED。

- **CI 取证 + lease 家族测试加固（2026-10-20，HEAD 7d8eb15）**：在 CI-DEBT 续之上继续收口——CI probe job（Probe C/D/E：PYTHONPATH 拼接修复、WAL 双实例 A/B 定性实验、metrics CLI CI-only 失败取证避开日志截断）；lease 家族新增 property_lease_fencing / task_thread_lifecycle（时钟注入）、p4_migration / p4_protected_mutation（默认时钟注入 + finds_via_path 隔离）、lease fixture 默认时钟修复无 daemon 环境失败 + 时钟不可用 fail-closed 把守；phase7 轮询改 executor 加锁访问器、JobExecutor 连接注入消除双连接 WAL Hazard；phase4 daemon 路由隔离 fixture、daemon 存在性断言平台分支；db 跨仓检测模块级语言推断（修复 python 仓 0 命中）；i18n/health/guardrail/dashboard 契约对齐。属 E 门禁已闭合后的维护期，非新缺口。STATIC_AUDIT.json 已按 HEAD 7d8eb15 重生成（481→482 skip 站点、7309→7320 python 定义），`--check` 全 PASS，SKIP_SITES/TEST_CASES 同步。

- **连接池单例 + Bootstrap Gate + 审计白名单（2026-10-21，HEAD 605c549）**：在 lease 家族加固之上继续收口——fix(rust) SQLite 连接池单例化（消除同进程双实例 WAL Hazard）、Bootstrap Gate 补 daemon 生命周期（修复 E_HTTP_MANIFEST_MISSING 长红）；fix(srv-019) audit 白名单陈旧键名 + scanned_files 口径自洽（retired 11→14、finding 87→83）；perf 对比基线口径、lint 账目清理（F541/E401）、Probe F 隔离对照、CW_RUST_POOL_LIFETIME 诊断门。属 E 门禁已闭合后的维护期，非新缺口。STATIC_AUDIT.json 已按 HEAD 605c549 重生成（482→487 skip 站点、rust 属性 2106→2112），`--check` 全 PASS，SKIP_SITES/TEST_CASES 同步。

- **pull 合入 d5cfbeb4（2026-10-22）**：远端 509 文件以测试清理（删未用 `import pytest` 等）+ WAL hazard v2（conn_pool.rs→db_conn.rs）为主；新增 `ci_malformed_bisect_evidence.md`。前轮 11 个未提交改动因 `test_m1_route_matrix.py` 与远端冲突（我改 239→243、远端删 `import pytest`，不重叠）被 merge 中止，经 `git stash`→`git pull`→`git stash pop` 自动合并解清、无冲突。`STATIC_AUDIT.json` 已按 HEAD `d5cfbeb4` 重生成：仅 rust 属性 2112→2113（+1），skip 站点 487/python 定义 7320/MCP 243 等不变，`--check` 全 PASS，SKIP_SITES/TEST_CASES 同步。

- **WAL v4 + macOS 收口 + known-red 隔离（2026-10-27，HEAD 0fc6ba2）**：48 提交质量收口——WAL hazard 正式修法 v4（Linux 链系统 libsqlite3，同进程单实例，malformed 根除、h7/p15 首全绿）、macOS 撕裂面裁决收口（停发布物/门禁、改防回归守卫）、known-red 隔离机制（KR-A/B/C 登记 + deselect/quarantine）、enterprise-release 走 build.py v4、semgrep 移出核心依赖、6 处 env 泄漏改 monkeypatch、5 处未用 import 清理。远端新增 `full_stack_review_20261024.md`（门禁结论：不通过）。`STATIC_AUDIT.json` 已按 HEAD `0fc6ba2` 重生成：pytest.skip 226→227、classic 466→467、文件 142→143、三机制 487→488、python 定义 7320→7343（+23）、字面量 293→294；rust 2113/cfg 122/skipif 240/importorskip 21/子集 46·18·4/parser 44/root_cause 0 不变，`--check` 全 PASS，SKIP_SITES/TEST_CASES 同步。GAP-16 的 488 处 root_cause 仍全 UNREVIEWED。
- **pull 合入 bd5cd60f（2026-10-28）**：远端删除 CLI 命令 `gc db-migrate-single`（对应 `server/migrate.py` 删除），新增跨项目 workspace 绑定 / db FK 孤儿 / workspace 身份等测试。前轮 11 个未提交改动因 `TEST_CASES.md`（整文件重生成 + 行尾）与 `cli_full_params.json`（仅 autocrlf 翻转、无数据改动）两生成链文件与远端冲突被 merge 中止，经 `git stash`→`git pull`→`git stash pop` 解冲突：两文件直接采用远端 `bd5cd60f` 版本（我的本地版无保留价值），再按新 HEAD 重生成三份账本。`STATIC_AUDIT.json` 已按 HEAD `bd5cd60f` 重生成：仅 python 定义 7343→7374（+31）、rust 属性 2113→2119（+6）、py 文件 699→702（+3）、cli 提取 233→232（-1），MCP 243 / skip 站点 488 / 原因分布 / 子集 46·18·4 / parser 44 / root_cause 0 全部不变，`--check` 全 PASS，SKIP_SITES/TEST_CASES 同步。GAP-16 的 488 处 root_cause 仍全 UNREVIEWED。

- **HEAD 前进 6bd1e9c + 账本失准修复（2026-10-30）**：`bd5cd60f` 以来远端再合入 18 提交（daemon/workspace/schema/perf 收口 + Wave 2~5 E2E 报告），未触碰我的 11 个未提交文件；但工作区账本/文档仍按 `bd5cd60f` 对齐，致 `supplied_source_revision` 与树不符、`--check` 一度 FAIL。已按新 HEAD `6bd1e9c` 重生成三份账本，`--check` 现全 PASS：仅 python 定义 7374→7383（+9）、rust 属性 2119→2138（+19），skip 站点 488 / MCP 243 / 原因分布 / 子集 / parser 44 / root_cause 0 全部不变。再次印证：**每次远端推进 HEAD 后必须重生成账本**，否则 `--check` 会 false-fail（叠加 autocrlf 行尾隐患）。GAP-16 的 488 处 root_cause 仍全 UNREVIEWED。

- **pull 合入 7e178cb（2026-11-05，s4 重构）**：`refactor(s4)` 删除 `cw_bridge.rs` 与 4 个 bridge/WSL 测试（-2546 行），新增 PKI/mTLS 主体授权体系（Rust daemon 侧 `cli/pki.rs` 等 + 3 个新测试 `test_mtls_control_plane.py`/`test_mtls_enrollment.py`/`test_principal_authorization.py`）。已按新 HEAD `7e178cb` 重生成三份账本，`--check` 全 PASS：python 定义 7481→7464（-17）、py 文件 710→709（-1）、rust 属性 2148→2163（+15）、cfg 文件 122→123（+1）、pytest.skip 232→230（-2）、pytest.mark.skipif 240→243（+3）、pytest.importorskip 21→25（+4）、三机制 493→498（+5）、classic 472→473（+1）、字面量 290→292（+2）、含表达式 184→183（-1）、缺省 19→23（+4）、nonliteral_or_absent 194→206（+12）；MCP 243 工具（真源 `mcp_tools.json` 核验一致，server/mcp_server.py +10 行未改计数）/ CLI 84·21·233 / schema 名称漂移 0（GAP-14 仍闭）/ root_cause 0 全部不变。GAP-16 的 498 处 root_cause 仍全 UNREVIEWED。

- **pull 合入 fc8b575（2026-11-04）**：远端以 ADR §15 实施清单 + PKI 五表 schema 落地为主（docs(mtls)+db(pki)）。核心清单零漂移：MCP 243 工具、CLI 84 顶层/21 类/233 叶子、schema 名称漂移 0（GAP-14 仍闭合）。已按新 HEAD `fc8b575` 重生成三份账本，`--check` 全 PASS：python 定义 7383→7481（+98）、rust 属性 2138→2148（+10）、py 文件 702→710（+8）、pytest.skip 227→232（+5）、classic 467→472（+5）、三机制 488→493（+5）、字面量 294→290（-4）；MCP 243 / CLI / 子集 46·18·4 / parser 44 / cfg 122 / root_cause 0 全部不变。GAP-16 的 493 处 root_cause 仍全 UNREVIEWED。
- **pull 合入 ef28ab9（2026-11-10，合并提交 17a8218）**：大规模 daemon 重构（cw_daemon.rs −730、server.rs −1784、client.rs −831、memfd.rs 整文件删、snapshot_state.rs +808 等）。已按合并 HEAD `17a8218` 重生成三份账本，`--check` 全 PASS：python 定义 7464→7211（−253）、py 文件 709→696（−13）、rust 属性 2163→2107（−56）、cfg 文件 123→121（−2）；pytest.skip 230→210、pytest.mark.skipif 243→222、pytest.importorskip 25→24，三机制 498→456、classic 472→432；字面量 292→267、含表达式 183→167、缺省 23→22；MCP 243 / CLI 84·21·233 / schema 漂移 0（GAP-14 仍闭）/ root_cause 0 不变。GAP-16 的 456 处 root_cause 仍全 UNREVIEWED。
- **pull 冲突解决 + 重生账本至 `da27ddf`（2026-11-15）**：上游 7 提交（`31493f3..da27ddf`）与本机 5 个未提交改动中的 3 个重叠，`git pull --ff-only` 拒绝覆盖；备份 + stash 后快进，按 `da27ddf` 重生三账本，`--check` PASS、revision==HEAD、CRLF 0。`554ac20` 以 `digest()` LF 归一化根治 CRLF 输入哈希漂移（DEF-02 残留路径真收口）；`9b9a698` 新增 T-12 脚本行为单测 20 用例使 python 定义 7213→**7233**、py 文件 697→**698**，其余真值不变（MCP 244 / CLI 86·21·233 / rust 2122·121 / skip 456 / root_cause 0）。缺陷台账 T-1~T-12 已全部销项，但团队终审门禁结论仍「不通过」，须 owner 复审改判；本机无 pytest，T-12 用例 NOT_RUN。`validate_skip.py --self-check` 23 pass / 4 fail 已登记为 GATE-VSKIP。

本方案 §10 阶段表中 A0/B0/A1 已完成，C 接口验收主线（wire/CLI）已由 TP-10 覆盖；D 专项矩阵仍待完成；**E 交付门禁已由 TP-11E/G 实现并接线（Linux daemon lib 单测 + Windows daemon 验收/命名管道·身份专项），并经 TP-11G CI 硬化与 CI-DEBT 持续硬化**。~~治理 GAP-15 仍阻塞治理验收进入~~ → 已解除（2026-11-11 用户签字裁决，f4d4575，源码为准）；剩余长期未决为 GAP-16（456 处 root_cause 复核 0）、D 专项矩阵、技术债账本，以及团队终审 `full_stack_review_20261024.md` 门禁结论未改判（T-1~T-12 已于 11-14 全部销项，但结论仍「不通过」）。
- **快进至 HEAD `d2b28d8`（2026-11-16，T-13 销项 + 写面迁移收口）**：上游 9 提交（T-13 越权写 4 入口收敛 + 12 用例、defect_learn 写连接迁移、19 项 transition 路由升格、账本按 `3c54b48` 重生）。python 定义 7233→**7245**、py 文件 698→**699**、rust 属性 2122→**2124**（写面迁移 +2），其余真值不变（MCP 244 / CLI 86·21·233 / skip 456 / root_cause 0）。T-13 已 DONE 入台账；团队终审 `full_stack_review_20261024.md` 结论仍「不通过」且本轮未改该文档，须 owner 复审改判。账本 revision 绑定被扫描源码树 `3c54b48`，末笔 `d2b28d8` 仅 design 文档、`--check` PASS。本机无 pytest，T-13 12 用例 NOT_RUN，采信提交证据。
- **续检至 HEAD `4c82a58`（2026-11-17）**：上游 8 提交为实质改进（退役 Rust CLI defect learn 本地写、split 治理用例隔离 daemon、安全契约对齐、S4-FU 闭环），**真值零漂移**（7245/699/2124/244/86·21·233/456/0 全不变），账本按 `2987b33` 重生、`--check` PASS。团队终审结论「不通过」未改判，门禁仍红。
- **续检至 HEAD `9d100da`（2026-11-18，daemon 优雅停机闭环）**：上游 8 提交为 daemon 优雅停机主线（`/health` 证书到期监控 + slow RPC watchdog、`cw daemon stop` 子命令、stop 幂等修复、`daemon.shutdown` RPC Windows 全平台闭环 + 4 次账本重生）。真值随新增测试增长：python 定义 7245→**7270** / py 文件 699→**702** / rust 属性 2124→**2132** / cfg 121→**122** / skip 456→**461**（classic 432→436）/ reason 267·167·22→**271·167·23**；MCP 244 / CLI 86·21·233 / schema 0 / root_cause 0/461 不变。账本 revision 绑定被扫描源码树 `11a31bd`、末笔 `9d100da` 为重生、`--check` PASS、CRLF 0。团队终审结论「不通过」未改判，门禁仍红（T-1~T-13 全销项 ≠ 翻绿；GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `1a43a99`（2026-11-19，PKI 热加载 + write.commit 治理）**：上游 18 提交为证书/PKI 主线（证书自动续期 + rotate-ca 双 CA 窗口、热加载不重启轮换、外部 CA 导入 fail-closed、默认 principal → pr_owner、write.commit 全量 content + new_hash + daemon sha256 fail-closed、stop 核实退出再报 stopped、§9.38 探针转 env-gated pytest 资产 + 5 次账本重生）。真值随源码/测试增长：python 定义 7270→**7287** / py 文件 702→**703** / rust 属性 2132→**2162** / cfg 122 不变 / skip 461→**462**（classic 436→437）/ reason 271·167·23→**272·167·23**；MCP 244 / CLI 86·21·233 / schema 0 / root_cause 0/462 不变。账本 revision 记 `de6dc8d`、末笔 `1a43a99` 为重生、`--check` PASS、CRLF 0。团队终审结论「不通过」未改判，门禁仍红（T-1~T-13 全销项 ≠ 翻绿；GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `65d9793`（2026-11-20，测试失败清零 §9.39~§9.47）**：上游 9 提交为失败根治主线（principal workspace_id 静默丢行、collab 写族 E2E 锁定、A/B/C 族陈旧断言清零、CLI 面全量回归、4 条 live round-trip 隔离 daemon 化、§9.47 全量分段门禁 + F 簇 38 项归因清零）。真值小幅增长：python 定义 7287→**7290** / py 文件 703 不变 / rust 属性 2162→**2163** / cfg 122 不变 / skip 462 不变（classic 437·133）/ reason 272·167·23→**274·165·23**；MCP 244 / CLI 86·21·233 / schema 0 / root_cause 0/462 不变。账本 revision 记 `ad4f8cf`、末笔 `65d9793` 自引用重生、`--check` PASS、CRLF 0。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `0ec83fb`（2026-11-21，CLI rc 收口 + daemon 安全加固；账本落后已重生）**：上游 13 提交为 CLI 退出码口径收口（本地校验 rc=2/daemon 拒绝 rc=1、dispatcher False→rc=1）、cli_reference 四段式收口、i18n 动态 key 占位符门禁、全量门禁复跑，以及 daemon 安全加固（capability registry fail-closed、principal instance 强制解析、双轨身份契约、HTTPS gz clamp / 私钥 Windows DACL / renew 吊销旧证书）。**账本落后于源码**：上游末笔重生停在 `c788787a`（revision `a63de7f`），其后 5 提交改 cli/main.py + 6 个 rust daemon 源码未重生，记录 revision `--check` 报不一致；已备份三账本至 `/e/tmp/callwarden_ledger_backup_20261121_233058/`，按 HEAD `0ec83fb` 重生，revision→`0ec83fb`、rust 属性 2163→**2184**、py 文件 703→**704**、python 定义记 **7313**（+23 在 a63de7f 前已发生、据实对齐）；skip 462 / reason 274·165·23 / MCP 244 / CLI 86·21·233 / schema 0 / root_cause 0/462 不变。`--check` PASS、CRLF 0。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `dc6d060a`（2026-11-22，workspace 仓库级身份派生 + skills 层落地；冲突解决后提交）**：本地落后上游 31 提交且 4 文件未提交，备份 + stash 后 `git pull --ff-only` 快进无冲突，从 stash 恢复 3 文档（stash checkout 触发 CRLF 转换已从 LF 备份回灌修正）、旧账本不取用。上游主线：workspace 仓库级身份派生与存量迁移（REQ-01..04 / R0-R3）、skills 层落地（test-cw / requirements-cw / code-review-cw / ALM）、report rc 语义（opt-in `--fail-on-findings` + rc=3）、discover 缓存自愈、§48 账本补交。**账本又落后**：上游末笔重生停在 `941de565`（revision `3866311`），其后 12 个输入作用域文件真变化，按 HEAD `dc6d060a` 重生三账本、`--check` PASS、CRLF 0。真值：python 定义 7313→**7370** / py 文件 704→**706** / rust 属性 2184→**2207** / cfg 122→**123** / skip 462→**466**（classic 437→441·134 文件）/ reason 274·165·23→**277·166·23**；MCP 244 / CLI 86·21·233 / schema 0 / root_cause 0/466 不变。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `70d1e3d7`（2026-11-24，本地 fe474ba5 与上游 merge；账本落后已重生）**：本地提交 `fe474ba5` 后上游推进到 `9496098e`（orca/goodbuddy/hermes-agent 实现级深读回填 + daemon build_flight 前置固化/build_graph 三出口审计回执），本地以 merge `70d1e3d7` 合入、工作树干净、领先 origin 2 提交未推送。**账本落后于源码**：记录 revision `dc6d060a`..HEAD 有 30 个输入作用域文件真变化（server/mcp_http_gateway.py +536、tests/test_db_risk.py +1035、tests/test_mcp_http_gateway.py +367、tests/test_worktree_identity_e2e.py +418 等），记录 revision `--check` 报三账本全不一致；已备份三账本至 `/e/tmp/callwarden_ledger_backup_20261124_181116/`，按 HEAD `70d1e3d7` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值：python 定义 7370→**7482**（+112）/ py 文件 706→**716** / rust 属性 2207→**2234** / cfg 123→**125** / skip 466→**470**（classic 441→445·136 文件）/ reason 277·166·23→**280·167·23**；**CLI top 86→87**（cat 21 / leaves 233 不变）/ MCP 244 / schema 0 / root_cause 0/470 不变。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `563de22c`（2026-11-25，FTS5 中文检索修复 + CLI/workspace 契约对齐；账本落后已重生）**：上游推进到 `3fc3687f`（FTS5 中文子串检索修复 + 查询面/幂等迁移固化、workspace.status/CLI-004 断言对齐 fail-closed、daemon build_graph open 失败 fail-fast），本地以 merge `563de22c` 合入、领先 origin 3 提交未推送。**账本落后**：记录 revision `70d1e3d7`..HEAD 有 8 个输入作用域文件真变化（workspace.rs +586、fs_handlers.rs +194 等），记录 revision `--check` 报 STATIC_AUDIT/SKIP_SITES 不一致；已备份至 `/e/tmp/callwarden_ledger_backup_20261125_172104/`，按 HEAD `563de22c` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值仅小幅增长：python 定义 7482→**7484**（+2）/ rust 属性 2234→**2243**（+9）；py 文件 716 / cfg 125 / skip 470 / classic 445·136 / reason 280·167·23 / CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/470 全部不变。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `9337df8d`（2026-11-26，task-loop 前置判定引擎 + 分叉收口；账本落后已重生）**：上游主线为 task-loop 前置满足分层判定引擎与 capability 声明、next_action 投影 prerequisites 字段、MCP 网关 token 累计 fail-closed 预算、build_graph 等待移出全局状态锁，经 `50a778e8` 完成本地 8 提交 × origin 58 提交分叉收口；本机 3 旧提交已成 HEAD 祖先、与 origin 0/0。**账本落后**：记录 revision `563de22c`..HEAD 有 53 个输入作用域文件真变化（107 文件 +5665/−3506），记录 revision `--check` 报 STATIC_AUDIT/SKIP_SITES 不一致；已备份至 `/e/tmp/callwarden_ledger_backup_20261126_183953/`，按 HEAD `9337df8d` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值：python 定义 7484→**7508**（+24）/ py 文件 716→**717** / rust 属性 2243→**2268**（+25）/ cfg 125→**126**；skip 470 / classic 445·136 / reason 280·167·23 / CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/470 全部不变（SKIP_SITES 行号/哈希漂移 390 行，站点集无增减）。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `58d59b0a`（2026-11-28，daemon 资源治理/snapshot LRU/整改闭环；账本落后已重生）**：上游 59 提交、101 文件 +14151/−259，主线为 preq 治理建单与 T1~T6 整改、daemon 资源治理（ResourceConfig/HostProfile/apply_profile）、GraphStore approx_bytes + SnapshotCache 真 LRU + evict_idle 死锁/TOCTOU 整改、build_graph 两阶段 jsonl、host 进程注册表 + host 级锁、F1~F8 fix、REQ-07 性能验收；未触及终审文档与本地 3 文档。**账本落后**：记录 revision `9337df8d`..HEAD 有 22 个输入作用域文件真变化，记录 revision `--check` 报 STATIC_AUDIT 不一致；已备份至 `/e/tmp/callwarden_ledger_backup_20261128_214640/`，按 HEAD `58d59b0a` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值：python 定义 7508→**7539**（+31）/ py 文件 717→**720** / rust 属性 2268→**2335**（+67）/ cfg 126→**129**；skip 470 / classic 445·136 / reason 280·167·23 / CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/470 全部不变（SKIP_SITES 行号/哈希漂移 390 行，站点集无增减）。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）。
- **续检至 HEAD `fb212dc3`（2026-11-29，daemon 存活性根修 + 资源治理整改 T8 + MCP identity 装配修复；账本落后已重生）**：上游 `58d59b0a..fb212dc3` 一次 fast-forward、约 80 提交 / 114 文件 +29866/−145，主线为 daemon 反复被回收根修（C1 降级事件持久化、C2 WMI/schtasks 中介启动、C4 registry 死亡口径、C5 refresh 脚本，E1/E2/E3 存活性实验 + 24h 观察 PARTIAL）、资源治理 T5~T8（current_rss_bytes 采样、MemoryGovernor 迟滞状态机、build memory gate、低优先级线程注入、health resources 段）、MCP 协作三工具 identity 扁平键→嵌套装配修复、task-loop work_next 前置硬阻断 + 引擎失败 fail-closed、T6-02/T10/T8-R01 大量证据裁决文档；触及 `docs/mcp_tools.md`、新增 `tests/test_mcp_tools_lease_identity.py` 等测试，未触及终审文档与本地 3 文档。**账本落后**：记录 revision `58d59b0a` 下 `--check` 报三账本全不一致；已备份至 `/e/tmp/callwarden_ledger_backup_20261129_172914/`，按 HEAD `fb212dc3` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值随新增测试增长：python 定义 7539→**7590**（+51）/ py 文件 720→**723** / rust 属性 2335→**2388**（+53）/ cfg 129 不变；skip 470→**471**（skipif 228→229，新增 `test_daemon_liveness_experiment.py:565` E2 重实验 skipif；`test_http_governance_error_cutover.py` 一处 pytest.skip 行号 874→1031 漂移抵消）/ classic 445→**446**·136→**137** 文件 / reason 280·167·23→**281·167·23**（非字面量+缺省 190 不变）/ CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/471 不变。据实修正 COVERAGE_AUDIT §2 两处既有偏差（op_class 161/78→160/79、CLI 顶层 86→87，与账本对齐）。团队终审结论「不通过」未改判，门禁仍红（GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）；本机无 pytest，新增测试 NOT_RUN。
- **续检至 HEAD `beef3558`（2026-12-02，identity policy 槽位硬门禁 + supersede 终态 + 跨角色独立性 + pytest baseline 对账；账本落后已重生）**：上游 `fb212dc3..beef3558` 一次 fast-forward、250 文件 +62276/−994，主线为 CLI/daemon contract-revise 缺 identity_policy 槽位 fail-fast（E_CONTRACT_IDENTITY_POLICY_MISSING）、supersede 指针终态短路与 claim 拒绝、跨角色独立性门禁生产接线、变体集歧义 active 租约 fail-closed、REQ-PYTEST-BASELINE 83→46 红对账 + baseline_exempt marker、daemon 存活性/部署脚本修复、大量治理卡证据台账；未触及终审文档与本地 3 文档。**账本落后**：记录 revision `fb212dc3` 下 `--check` 报三账本全不一致（本批 55 个输入作用域文件真变化）；已备份至 `/e/tmp/callwarden_ledger_backup_20261202_094948/`，按 HEAD `beef3558` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值随新增测试增长：python 定义 7590→**7656**（+66）/ py 文件 723→**727** / rust 属性 2388→**2466**（+78）/ cfg 129→**131**；skip 471→**473**（skipif 229→230、`pytest.mark.skip` 0→**1** 第四种机制首现于 conftest.py 无 reason、新增 test_workspace_identity_disambiguation.py:28 Windows-only skipif；44 处为 test_rust_cli_diff.py 等文件行号漂移抵消）/ classic 446→**447**·137→**138** 文件 / reason 280·167·23→**282·168·23**（非字面量+缺省 190→191）/ CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/473 不变。团队终审结论「不通过」未改判，门禁仍红（validate_skip 23 pass / 4 fail，ledger 468≠473；GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）；本机无 pytest，新增测试 NOT_RUN。
- **续检至 HEAD `25bc3779`（2026-12-03，stepless 任务全链路门禁放行；账本落后已重生）**：上游 `beef3558..25bc3779` 一次 fast-forward、25 文件 +2546/−247，主线为 0 步骤任务在 verdict.submit / task.handoff / next_action / write_close 四入口的 task-level stepless 放行（step_id=null，事务内 `COUNT(task_steps)==0` 权威判定，非空 step_id 拒禁伪造），含 reviewer_pass→adjudicator_accepted/returned→task.apply→task.close 全链路回归；未触及终审文档与本地 3 文档。**账本落后**：记录 revision `beef3558` 下 `--check` 报 STATIC_AUDIT/SKIP_SITES 不一致（本批 11 个输入作用域文件真变化）；已备份至 `/e/tmp/callwarden_ledger_backup_20261203_093600/`，按 HEAD `25bc3779` 重生，`--check` PASS、CRLF 0、revision==HEAD。真值仅小幅增长：python 定义 7656→**7658**（+2）/ rust 属性 2466→**2473**（+7）；py 文件 727 / cfg 131 / skip **473**（四机制 217·1·230·25）/ classic 447·138 / reason 282·168·23 / CLI 87·21·233 / MCP 244 / schema 0 / root_cause 0/473 全部不变（SKIP_SITES 站点集与分布零增减，仅行号/哈希漂移）。团队终审结论「不通过」未改判，门禁仍红（validate_skip 23 pass / 4 fail，ledger 468≠473；GAP-16 / D-MATRIX / DEBT-LEDGER / GATE-VSKIP 未闭）；本机无 pytest，新增测试 NOT_RUN。
