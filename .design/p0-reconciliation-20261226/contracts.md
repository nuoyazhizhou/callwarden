# 按依赖执行的合同草案

共 31 个工作节点，节点数不等于新任务数。C 组全部复用原 ID。现有受保护动作必须服从实际合同和独立角色权限。其他节点为方案，不能直接导入 daemon。A1 是第一项，A5、A6 可独立，A11 最后汇总 B 组修改，B7 才是两组的共同出口。

每项角色为独立 Executor，审核、复验和裁决分别由独立实例承担。audit 只读，fix/test 仅可修改列出的目标文件，证据按节点隔离输出。C 组白名单完全沿用原合同。所有节点禁止修改其他文件、历史证据、任务状态捷径及生产数据库。写权限只在审批及合法租约后生效。未通过即停止该节点的下游，隔离保留失败原件、撤回对应候选，禁止清空主树或静默重生。幂等键为工作区、REQ、节点、目标和源版本的组合，正式 request_id 由各角色生成并记录。通过以同一 SHA 的验证、正式交接及有效裁决为准。共享发布仅经单独授权。

## A1 · 隔离构建

REQ-01 | must | audit | T-1798254669711-0d8f93c7 | 前置 无

- 范围 `rust_ext/Cargo.toml` · `cw-daemon`
- 正向 固定当前 SHA、工具链与 Cargo.lock，独立 target 产生 release、版本、路径及 SHA256，记录测试隔离目录和端点。
- 负向 共享路径、产物缺失或 hash 错均在启动前失败。
- 验证 tokenslim run cargo build --locked --release --manifest-path rust_ext/Cargo.toml --bin cw-daemon
- 证据 `evidence/A1/<run>/manifest.json`，须按 test-plan.md 补原件。

## A2 · MCP 采集

REQ-01 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/acceptance/inventory/mcp/extract_mcp_tools.py` · `extract`
- 正向 先校验候选真实哈希，清除生产端点继承，独立 HOME/registry/端口，仅 initialize + tools/list，全分页、重名与空 schema 检查。旧 TP-06 配置保留历史可复现性。
- 负向 错误候选、重复名、未耗尽 cursor 或空 schema 均不覆盖清单。
- 验证 tokenslim run python tests/acceptance/inventory/mcp/extract_mcp_tools.py
- 证据 `evidence/A2/<run>/manifest.json`，须按 test-plan.md 补原件。

## A3 · 采集契约

REQ-01 | must | test | 候选，未创建 | 前置 A2

- 范围 `tests/acceptance/inventory/mcp/test_mcp_tools.py` · `test_startup_isolation_pins_daemon_binary`
- 正向 独立验证 A1 的证据哈希与实际子进程候选及隔离根相等。保留旧 TP-06 契约。
- 负向 禁止把清单自述值同时作期望与实测，改哈希必红。
- 验证 tokenslim run python -m pytest --noconftest tests/acceptance/inventory/mcp/test_mcp_tools.py
- 证据 `evidence/A3/<run>/manifest.json`，须按 test-plan.md 补原件。

## A4 · 真实清单

REQ-01 | must | fix | 候选，未创建 | 前置 A3

- 范围 `docs/testing/manifests/mcp/mcp_tools.json` · `tools`
- 正向 用真实 stdio 采集结果更新，逐名、schema、页数、隔离信息和来源版本对账。当前 258，补 task_handoff。
- 负向 缺一增一总数不变也必须拒收。
- 验证 A2 + A3 及 scripts/verify_route_matrix.py
- 证据 `evidence/A4/<run>/manifest.json`，须按 test-plan.md 补原件。

## A5 · Rust 测试

REQ-01 | must | fix | T-1798254669712-9c7367bc | 前置 无

- 范围 `rust_ext/src/daemon/route_matrix.rs` · `tests::test_coverage_is_248 + tests::test_meta_tools_length`
- 正向 只动 cfg(test) 手写区，按独立矩阵核名称、计数与元数据。先核生成区边界。禁止改生成条目及运行行为。
- 负向 重复、漏项、错误 RPC 必须被检出，禁止用自身长度自证。
- 验证 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib route_matrix
- 证据 `evidence/A5/<run>/manifest.json`，须按 test-plan.md 补原件。

## A6 · CLI 文档

REQ-01 | must | fix | T-1798254669713-d5f873e3 | 前置 无

- 范围 `docs/architecture.md` · `21 主分类表`
- 正向 以 COMMAND_CATEGORIES 核 21 行，workspace_database 6→7，identity 1→2，总和87。保留历史事实，更新现态说明。
- 负向 禁止仅调整总计或误改 MCP 258。
- 验证 tokenslim run python -m pytest tests/test_architecture_doc.py tests/test_category_source.py
- 证据 `evidence/A6/<run>/manifest.json`，须按 test-plan.md 补原件。

## A7 · CLI 门禁

REQ-01 | must | test | 候选，未创建 | 前置 A6

- 范围 `tests/test_architecture_doc.py` · `_assert_doc_mcp_tool_count_consistent`
- 正向 新增 CLI 按分类名与总数双校验，保留 MCP 原有断言。
- 负向 构造同总数错行、漏行、重复行、声明突变。
- 验证 A6 同一测试集
- 证据 `evidence/A7/<run>/manifest.json`，须按 test-plan.md 补原件。

## A8 · MCP 文档

REQ-01 | must | fix | 候选，未创建 | 前置 A4

- 范围 `docs/mcp_tools.md` · `生成区与当前声明`
- 正向 按分类与映射生成，核非生成区声明和 task_handoff 描述，保持历史日期。
- 负向 缺工具、分类错误、旧声明必须报差异。
- 验证 tokenslim run python scripts/gen_category_overview.py --emit-mcp 和 --emit-mapping 分两次后 --check
- 证据 `evidence/A8/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9 · 候选基线

REQ-01 | must | audit | 候选，未创建 | 前置 A4

- 范围 `docs/testing/planning/inventory/CONTRACT.md` · `TP-01 变更单`
- 正向 只读核原245静态基线与258现行的13名差集，核 CLI、op_class、backend、skip 联动及所有消费者。形成版本化变更单，不覆盖历史。
- 负向 未批准新基线时停止重冻结，禁止放松 real_new 或哈希检查。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --self-check
- 证据 `evidence/A9/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9a · 静态清单

REQ-01 | must | fix | 候选，未创建 | 前置 A9 + B6 + 变更单

- 范围 `docs/testing/planning/inventory/candidate_entries.json` · `entries`
- 正向 以冻结输入版本重采静态候选，分开记录工具、分类、CLI 与 skip，不把实测 wire 值当静态来源。
- 负向 新工具缺注册、重复或旧名残留均拦截。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --candidate docs/testing/planning/inventory/candidate_entries.json
- 证据 `evidence/A9a/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9b · 静态校验

REQ-01 | must | fix | 候选，未创建 | 前置 A9a + 变更单

- 范围 `docs/testing/planning/inventory/validate.py` · `EXPECTED`
- 正向 从独立来源核验版本、分类与分布，保留旧版样例及拒绝路径。
- 负向 禁止直接将实际统计用作期望，禁止取消旧校验。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --self-check
- 证据 `evidence/A9b/<run>/manifest.json`，须按 test-plan.md 补原件。

## A10 · 冻结清单

REQ-01 | must | fix | 候选，未创建 | 前置 A9b + 变更单

- 范围 `docs/testing/manifests/frozen/inventory_frozen.json` · `version_binding + entries`
- 正向 在批准的新版 TP-01 候选与验证器分别交付后调用 merge_inventory.py，冻结 CLI/MCP 和各来源哈希，保留旧快照。
- 负向 任一绑定变化或未归因新工具必须失败。
- 验证 tokenslim run python docs/testing/manifests/frozen/validate_frozen.py --self-check 和 --verify-freeze 分两次
- 证据 `evidence/A10/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11 · 派生账本

REQ-01 | must | audit | 候选，未创建 | 前置 A4 A5 A7 A8 B6

- 范围 `docs/testing/gen_test_cases.py` · `generate`
- 正向 最后一个影响测试源的候选确定后在隔离副本用 --revision 完整 SHA 生成 TEST_CASES.md、STATIC_AUDIT.json、SKIP_SITES.json。逐文件核 diff，按批准的产物清单独立落档。生成器只读。
- 负向 不手调计数、哈希和 skip，缺一或源文件变化必须红。
- 验证 tokenslim run python docs/testing/gen_test_cases.py --check 及 tokenslim run python docs/testing/planning/skip/validate_skip.py --self-check
- 证据 `evidence/A11/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11a · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/TEST_CASES.md` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11a/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11b · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/STATIC_AUDIT.json` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11b/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11c · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/SKIP_SITES.json` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11c/<run>/manifest.json`，须按 test-plan.md 补原件。

## B1 · 注册测试

REQ-02 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/test_http_compat_read_cutover.py` · `_register_tools`
- 正向 对齐实际 mcp.tool 的 meta 签名，仅处理受支持参数，保留路由断言和失败关闭。
- 负向 四条历史红逐名通过，坏路由仍红，不允许无条件吞参。
- 验证 tokenslim run python -m pytest tests/test_http_compat_read_cutover.py
- 证据 `evidence/B1/<run>/manifest.json`，须按 test-plan.md 补原件。

## B2 · 启动隔离

REQ-02 | must | audit | 候选，未创建 | 前置 A1

- 范围 `tests/test_d3_real_process_spawn_guard.py` · `test_concurrent_spawn_two_real_processes_only_one_popen`
- 正向 按测试真实访问路径准备同版隔离产物，校验文件对象。双进程仅一次启动，已有存活实例为零。
- 负向 缺件阻止启动且不回落生产。条件齐备仍红才另定修复范围。
- 验证 tokenslim run python -m pytest tests/test_d3_real_process_spawn_guard.py
- 证据 `evidence/B2/<run>/manifest.json`，须按 test-plan.md 补原件。

## B3 · 并发诊断

REQ-02 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/test_d2_concurrent_read_during_long_write.py` · `_assert_unblocked`
- 正向 校正三处 PROBE_LABELS 对 _PROBE_LABELS 的引用，保留阈值、时序和断言。
- 负向 无样本、读失败、超时仍是原断言错误，不抛 NameError。
- 验证 tokenslim run python -m pytest tests/test_d2_concurrent_read_during_long_write.py
- 证据 `evidence/B3/<run>/manifest.json`，须按 test-plan.md 补原件。

## B4 · 历史证明

REQ-02 | must | audit | 候选，未创建 | 前置 A4

- 范围 `tests/test_mcp_tools_naming.py` · `test_mcp_audit_report_exists`
- 正向 追溯仓库根 .mcp_audit.md 历史 173/206 原件与出处。与当前 258 工具分开。无法追溯则由规划侧提交替代验收合同。
- 负向 禁止造旧报告、改成无条件通过或跳过。
- 验证 tokenslim run python -m pytest tests/test_mcp_tools_naming.py
- 证据 `evidence/B4/<run>/manifest.json`，须按 test-plan.md 补原件。

## B5 · Rust 归因

REQ-02 | must | audit | 候选，未创建 | 前置 A5

- 范围 `rust_ext/Cargo.toml` · `lib`
- 正向 受控同提交重建 lib 必跑集合，按历史六项逐名对账。两条 route 归 A5。其余建单字段 client_class、CAS 表数、迁移容差、无步骤退回各独立归属，只对实红按精确位置拆修复。
- 负向 无新增失败不能代替全绿；零命中、失败或忽略均逐名归因。
- 验证 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib
- 证据 `evidence/B5/<run>/manifest.json`，须按 test-plan.md 补原件。

## B6 · 统一复测

REQ-02 | must | audit | 候选，未创建 | 前置 B1 B2 B3 B4 B5 A7 A8

- 范围 `tests/test_http_compat_read_cutover.py` · `21 文件复核`
- 正向 重收集前轮21文件并纳入新增必要节点。原345例、F401关联110例逐名做差，附 Rust、ruff、JUnit 与版本。
- 负向 失败或必需节点 skip/xfail/deselect 均不放行。保留既有非范围 Ruff 债务，未清零不宣称全绿。
- 验证 按 test-plan.md 执行
- 证据 `evidence/B6/<run>/manifest.json`，须按 test-plan.md 补原件。

## B7 · 组合放行

REQ-02 | must | audit | 候选，未创建 | 前置 A11a A11b A11c A10 B6

- 范围 `docs/testing/gen_test_cases.py` · `generate`
- 正向 固定组合提交重验全部派生账本、冻结输入、CLI/MCP 口径和必要用例。
- 负向 任一缺件、哈希漂移、跳过、失败均阻断；缺失 site_reviews 另核来源。
- 验证 按 test-plan.md 复核所有门禁
- 证据 `evidence/B7/<run>/manifest.json`，须按 test-plan.md 补原件。

## C1 · 治理

REQ-03 | must | audit | T-1797300767880-a0067788 | 前置 无

- 范围 `HO` · `交接`
- 正向 核现有分支、候选与投影。只更新本卡交接证据。
- 负向 交接文本不可代替实际报告。
- 验证 读回 task.status、assignment、bundle
- 证据 `evidence/C1/<run>/manifest.json`，须按 test-plan.md 补原件。

## C2 · 治理

REQ-03 | must | audit | T-1797249165011-e559c380 | 前置 C1

- 范围 `SN-RD` · `合同恢复`
- 正向 先修提示词哈希与来源，核 SN/FI 同版差额。缺少合法角色合同修订时保持阻塞。
- 负向 无合法模板绝不生成替代提示或部署。
- 验证 task_get_role_prompt + task_governance_projection
- 证据 `evidence/C2/<run>/manifest.json`，须按 test-plan.md 补原件。

## C2a · 发布

REQ-03 | must | audit | T-1797249165011-e559c380 | 前置 C2 + 经核确有差额 + 独立授权

- 范围 `SN-RD` · `部署差额`
- 正向 若 DA 必需的 SN/FI 基础能力未在目标 runtime 生效，先走原卡验证合规部署。若已生效，先独立核验既有回执，按支持的合同路径处置，无需重复重启。
- 负向 版本或身份无法核定则阻塞，不能只凭历史 capture-diff 放行。
- 验证 原卡四步及回滚证据
- 证据 `evidence/C2a/<run>/manifest.json`，须按 test-plan.md 补原件。

## C3 · 治理

REQ-03 | must | audit | T-1797186538480-854078f0 | 前置 C1

- 范围 `R4v4` · `只读绑定`
- 正向 核 workspace、assignment、错误路径。将现有绑定与写路由分别归因。
- 负向 不新建重复 assignment，不补写 binding。
- 验证 task_assignment_status + task_status
- 证据 `evidence/C3/<run>/manifest.json`，须按 test-plan.md 补原件。

## C4 · 治理

REQ-03 | must | fix_defect | T-1797188374438-fcdaa4ec | 前置 C3 B5 + 若依赖 SN/FI 则先完成 C2a

- 范围 `DA` · `本单整改`
- 正向 复用既有步骤，按原白名单与快照复验，核成功与两条失败解决事件。
- 负向 不得将外部六红塞进 DA 或未经授权操作 live。
- 验证 原合同全套 cargo test 与合规写路径验收
- 证据 `evidence/C4/<run>/manifest.json`，须按 test-plan.md 补原件。

## C5 · 发布

REQ-03 | must | audit | T-1797186538480-854078f0 | 前置 C2a C4 B7 + 独立窗口授权

- 范围 `R4v4` · `原卡部署`
- 正向 按 R4v4 受控启用 enforce、验证拒写并重新起算，旧库迁移不在此范围。
- 负向 守卫或回退事件异常停止，按批准方案恢复，旧库文件保留。
- 验证 原卡预检、部署、拒写与基线证据
- 证据 `evidence/C5/<run>/manifest.json`，须按 test-plan.md 补原件。

## C6 · 历史核证

REQ-03 | must | audit | T-1796809247954-b97d410c | 前置 无

- 范围 `盘点原单` · `无步骤恢复`
- 正向 核原始目录盘点及附录证据，按无步骤路径处理。
- 负向 禁止按新产品规格重复建旧任务。
- 验证 task_status_tree + task_governance_projection
- 证据 `evidence/C6/<run>/manifest.json`，须按 test-plan.md 补原件。

## C7 · 历史核证

REQ-03 | must | audit | T-1796865992543-9a871154 | 前置 无

- 范围 `遗留父单` · `无步骤恢复`
- 正向 核子单全闭、历史复核证据、合法裁决入口。
- 负向 新回归独立归属，不覆盖历史。
- 验证 task_status_tree + task_governance_projection
- 证据 `evidence/C7/<run>/manifest.json`，须按 test-plan.md 补原件。

## CT-01 第二批冻结合同（优先于上方同名候选）

代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c，独立干净工作树。A1 release 取 C:/Users/wanpi/cw-build/a1-0d8f93c7-20261226-r1/target/release/cw-daemon.exe，SHA256 2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f。只在每卡隔离树中使用经校验的独立副本。D2/D3 与 w3_live 须核对实际解析位置，收集前放到该树 rust_ext/target/release/cw-daemon.exe。禁止共享发现。独立 HOME、USERPROFILE、CALLWARDEN_HOME、DB、registry、端口和日志，清除继承端点。Python 测试设置 CW_TEST_MODE=1、PYTHONPATH=隔离树父目录，树名 callwarden。 每卡一个独立交付目标，沿原卡处理退回。回滚只撤回本卡未集成候选，保留所有历史与首败。步骤及三角色约束见 second-wave.json。

### CT-01 B5 · Rust 全量基线与历史六项归因

REQ-02 · AC-B5 · audit · A5 T-1798254669712-9c7367bc 已关闭 · 预分配 T-1798280087729-f6feb98e

文件 rust_ext/Cargo.toml，入口 lib。仅取证，不改仓内文件，不作空提交。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) callwarden_core [lib]、Cargo.lock、Rust 1.96.0，独占空 CARGO_TARGET_DIR。以 -- --list 对照实际全量运行，按完整测试名记录集合、计数、rc、诊断和首败，不过滤。

2) 将旧 test_coverage_is_248、test_meta_tools_length 对应到 test_coverage_matches_matrix、test_meta_tools_matches_matrix。逐项定位 client_class、CAS 表数、迁移容差、无步骤退回，按版本差异解释消失或改名。输出每项文件、符号、归属、关联任务与最小复现。

3) 模拟空列表、漏跑、ignored、失败和同数异名清单应被识别。任何实红保留原状，不将诊断完成等同基线通过，不以无新增失败放行 DA。仅提报实红，另行去重拆修，禁止改源码或更新快照。

4) tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib。B6 与 C4 需另核其他前置。

5) evidence/B5/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 A2 · 隔离 MCP 采集及写入前校验

REQ-01 · AC-A2 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087754-6ccaffb7

文件 tests/acceptance/inventory/mcp/extract_mcp_tools.py，入口 extract。仅允许修改 tests/acceptance/inventory/mcp/extract_mcp_tools.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 复用 isolated_env、extract、main。为本轮提供显式离线候选路径、受信摘要与树外输出，保留 TP-06 原路径配置和冻结摘要可回放。清除继承的共享端点、凭据与发现路径，独占 HOME、registry、loopback 和子进程。

2) 启动前验实际二进制路径及字节。仅 initialize 与 tools/list，遍历到 cursor 耗尽，逐名验证非空唯一名称及非空对象 inputSchema。报告页数、实际数量与矩阵 258 差集。成功才原子提交到本轮树外输出，清理自有进程。

3) 缺件、共享路径、摘要不符不得启动。空结果、重名、空 schema、cursor 循环、超限、断连均非零退出，旧输出字节不变。保留故障注入记录，禁止业务 RPC、覆盖正式清单或更改 TP-06 期望。

4) tokenslim run python tests/acceptance/inventory/mcp/extract_mcp_tools.py。仅在显式隔离参数就绪后执行并记录实参。独立测试归 A3，正式采集和入库归 A4。

5) evidence/A2/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B1 · 修复 HTTP 兼容测试的 meta 注册替身

REQ-02 · AC-B1 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087755-42563be8

文件 tests/test_http_compat_read_cutover.py，入口 _register_tools。仅允许修改 tests/test_http_compat_read_cutover.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 以 tools_summary、tools_semantic 的真实装饰器调用为输入，仅调整 _register_tools 内 tool_capture，显式兼容 name 与 meta，保留函数名映射和已有路由断言。

2) 先复现 TypeError。逐名复验 test_all_tools_route_to_daemon[tools_summary]、test_no_daemon_rpc_pseudo_route、test_every_tool_uses_route_thin_shell、test_tool_fails_closed_without_daemon[tools_summary]。全文件运行，含 w3_live 三项。

3) 未知关键字仍拒绝，不得 **kwargs 吞参。注入错误路由、伪路由、daemon 缺失时仍能检出或失败关闭，禁止 SQLite 回落、跳过真实进程或修改产品注册。

4) tokenslim run python -m pytest tests/test_http_compat_read_cutover.py --import-mode=importlib。进入 B6，额外生产故障单独报告。

5) evidence/B1/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B2 · D3 双进程启动隔离复验

REQ-02 · AC-B2 · audit · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087756-f3a408af

文件 tests/test_d3_real_process_spawn_guard.py，入口 test_concurrent_spawn_two_real_processes_only_one_popen。仅取证，不改仓内文件，不作空提交。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 只读现有四个用例。收集前在独立树 rust_ext/target/release/cw-daemon.exe 放置 A1 字节副本，核 realpath、文件类型、摘要、父子进程实际解析路径与独占 manifest。不接受只设环境变量。

2) 两个真实子进程均就绪、无异常，Popen 合计恰好 1。存活实例时 0 次启动，PID 与 manifest 一致。第二实例被拒，原实例仍存活。无权威 bind 时失败关闭。

3) 缺件、错件必须在启动前阻止且无共享回落。0 次与多次均不能通过并发场景。保留进程树、结果、时间线及退出证据。条件齐备仍失败则归因后另定修改范围，禁止改锁和断言。

4) tokenslim run python -m pytest tests/test_d3_real_process_spawn_guard.py --import-mode=importlib。进入 B6，审计无空提交。

5) evidence/B2/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B3 · 修复 D2 失败分支标签引用

REQ-02 · AC-B3 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087757-895dbc3e

文件 tests/test_d2_concurrent_read_during_long_write.py，入口 _assert_unblocked。仅允许修改 tests/test_d2_concurrent_read_during_long_write.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 输入为 phase 与各探针的 fail、ok、lat 统计。只改 _assert_unblocked 三处 PROBE_LABELS 引用为 _PROBE_LABELS。成功路径返回的 maxima、_MIN_PROBES、_D2_BOUND_SECS、事务时序均保持不变。

2) 先用隔离合成统计复现 NameError。验证合法输入 maxima 不变，逐项运行 registry 长写、任务库长写、提交可见性三个真实用例，保留各探针样本与最大延迟。

3) 分别注入读失败、样本不足含零样本、延迟等于或超过 2 秒，均应触发带阶段及正确标签的 AssertionError，不得 NameError。真实超时必须保留，不调阈值。

4) tokenslim run python -m pytest tests/test_d2_concurrent_read_during_long_write.py --import-mode=importlib。进入 B6。在 B5 等重负载结束后运行计时验收。

5) evidence/B3/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 A7 · 新增 CLI 分类表逐名一致性门禁

REQ-01 · AC-A7 · test · A6 T-1798254669713-d5f873e3 已关闭 · 预分配 T-1798280087759-9ebb7489

文件 tests/test_architecture_doc.py，入口 test_doc_mcp_tool_count_consistent。仅允许修改 tests/test_architecture_doc.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 以 cli/categories.py 的 COMMAND_CATEGORIES 为独立期望，复用同文件读文档方式，新增 CLI 断言和正负用例，保留原 MCP 校验。仅测试文件，不改文档与分类源。

2) 按分类键逐项核 21 行及总声明 87，含 workspace_database=7、identity=2。检查唯一性、键集合、每行与总计，MCP 258 原约束不变。原 42 项加新增用例均通过。

3) 内存变异同总数错行、缺行、重复、未知分类、声明突变、非数字及历史 85 表，均需明确拒绝，禁止用总数或自身解析结果自证。

4) tokenslim run python -m pytest tests/test_architecture_doc.py tests/test_category_source.py --import-mode=importlib。进入 B6/A11。原文件 877 行，按规则 47 本次不拆分以保留同一解析边界，净增超过 200 行先给拆分建议。

5) evidence/A7/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

## CT-02 第三批冻结合同

每卡单独领取，回滚时撤回本卡候选并保留原始证据和历史。修复退回用原任务。

### CT-02 B5a · AC-B5a

rust_ext/src/daemon/task_collab_lifecycle.rs:handle_task_handoff fix B5a 修复有步骤任务的裁决交接校验

REQ-02 · B5 T-1798280087729-f6feb98e 已关闭。代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。预分配 T-1798334273140-ce92b12e。

1) 白名单仅 rust_ext/src/daemon/task_collab_lifecycle.rs。仅限 handle_task_handoff 的 adjudicator_accepted 事务校验和陈旧注释。输入为当前任务步骤数及 step_id。复现有步骤任务传 null 被错误接受。 规则 47 原文件 2512 行，本轮限定局部修复并显式豁免同卡拆分。报告记录前后行数和按职责拆分方案。

2) 同一事务判定。有步骤须绑定真实步骤，无步骤允许 null。拒绝时核对零新增事件、无分配完成、无状态漂移。保留成功重放、角色、租约及 fencing 检查。

3) 两个方向错配均应报 E_HANDOFF_STEP_REQUIRED。adjudicator_returned 引用带步骤 verdict 却传 null 仍报 E_REMEDIATION_VERDICT_STEP_MISMATCH。禁止全局禁止 null 或改测试。

4) 独立命名分支及干净工作树，独占 HOME、registry、DB、端点和 CARGO_TARGET_DIR。先收集必测集合，再同版运行，逐名核对，零命中、漏跑、失败或必测跳过均阻断。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless

5) evidence/B5a/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

### CT-02 A3 · AC-A3

tests/acceptance/inventory/mcp/test_mcp_tools.py:test_startup_isolation_pins_daemon_binary test A3 独立验证 A2 隔离采集契约

REQ-01 · A2 T-1798280087754-6ccaffb7 已关闭。代码基线 6ac75ece70efe527628f389dbd2e27570fec3d84。预分配 T-1798334273160-d2dfba4f。

1) 白名单仅 tests/acceptance/inventory/mcp/test_mcp_tools.py。限定测试文件。基于 A2 代码提交新建独立树。A1 产物 C:/Users/wanpi/cw-build/a1-0d8f93c7-20261226-r1/target/release/cw-daemon.exe，受信 SHA256 2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f。启动前现场复算并复制到独立树，继承端点清零，显式设置 CW_A2_DAEMON_EXE、CW_A2_DAEMON_SHA256、CW_A2_OUT、CW_A2_RUN_ROOT、CW_A2_MATRIX。

2) 独立观测真实子进程路径、摘要和隔离根，核 initialize 与 tools/list 翻页、258 名称集合和非空 schema。清单取本轮树外输出，保留 TP-06 历史契约测试。用独立前后快照证明共享 manifest 未触动。

3) 改摘要或越界路径必须在启动前失败。伪造清单期望和实测同值、重名、空 schema、cursor 循环或中断必须检出，失败保留旧输出。禁止改提取器、正式清单、运行时，禁用自述值自证或跳过缺件。

4) 独立命名分支及干净工作树，独占 HOME、registry、DB、端点和 CARGO_TARGET_DIR。先收集必测集合，再同版运行，逐名核对，零命中、漏跑、失败或必测跳过均阻断。 使用树外报告，命令中路径替换为本轮实际值。
tokenslim run python -m pytest --noconftest tests/acceptance/inventory/mcp/test_mcp_tools.py -p no:cacheprovider -v --junitxml=<独立证据目录>/a3.xml

5) evidence/A3/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

### CT-02 B5b · AC-B5b

rust_ext/src/daemon/dispatch.rs:test_task_create_strict_field_registration_is_thin_and_frozen test B5b 同步建单严格字段测试的 client_class

REQ-02 · B5 T-1798280087729-f6feb98e 已关闭。代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。预分配 T-1798334273161-c2ec0ba7。

1) 白名单仅 rust_ext/src/daemon/dispatch.rs。仅改指定测试的独立期望清单。核对 task_collab_shared.rs 的 TASK_CREATE_FROZEN_FIELDS 和客户端注入来源。复现 12 对 11 的差额。 规则 47 原文件 6080 行，本轮限定局部修复并显式豁免同卡拆分。报告记录前后行数和按职责拆分方案。拆分规划独立登记 D1。

2) 补齐末位 client_class，保留独立有序 12 字段、严格相等以及 dispatch 薄转发和 parent 业务逻辑隔离断言。生产字段集合与校验入口不变。

3) 隔离变异漏项、未知项、字段换序、同数异名均须检出。禁止直接复制运行期被测常量作期望。

4) 独立命名分支及干净工作树，独占 HOME、registry、DB、端点和 CARGO_TARGET_DIR。先收集必测集合，再同版运行，逐名核对，零命中、漏跑、失败或必测跳过均阻断。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::dispatch::tests::test_task_create_strict_field_registration_is_thin_and_frozen -- --exact
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib task_create_strict

5) evidence/B5b/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

### CT-02 B5c · AC-B5c

rust_ext/src/daemon/cas.rs:graph_backed_creates_cas_and_graph_tables test B5c 修复 graph 与 CAS 共库表集合断言

REQ-02 · B5 T-1798280087729-f6feb98e 已关闭。代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。预分配 T-1798334273166-a07ae03f。

1) 白名单仅 rust_ext/src/daemon/cas.rs。仅改目标测试与紧邻说明。按独立 schema 定义核图表、CAS 七表、file_instance_map、graph_fts_state、FTS 虚表和影子表，复现 37 对 30。 规则 47 原文件 2693 行，本轮限定局部修复并显式豁免同卡拆分。报告记录前后行数和按职责拆分方案。

2) 以独立期望按表名和职责核对逻辑表集合，区分 SQLite 内部表和 FTS 影子表，报告 37 的实际组成。保留零外键与共库读写测试。

3) 漏必需表、同数替换、意外业务表须失败。禁止只改魔数、放宽为下限、全局排除 FTS 或修改生产 DDL。

4) 独立命名分支及干净工作树，独占 HOME、registry、DB、端点和 CARGO_TARGET_DIR。先收集必测集合，再同版运行，逐名核对，零命中、漏跑、失败或必测跳过均阻断。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::cas::tests::graph_backed_creates_cas_and_graph_tables -- --exact
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib graph_backed_

5) evidence/B5c/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

### CT-02 B5d · AC-B5d

rust_ext/src/daemon/handlers/graph_model_migration.rs:compare_uses_governance_baseline_and_tolerance test B5d 按相对路径修正迁移容差测试

REQ-02 · B5 T-1798280087729-f6feb98e 已关闭。代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。预分配 T-1798334273167-a7d27783。

1) 白名单仅 rust_ext/src/daemon/handlers/graph_model_migration.rs。仅改目标测试及同文件必要夹具。按 migration/reindex_compare.rs 共用相对路径语义复现仅旧库有 src/a.rs 时的 true。

2) 构造有共用路径且符号差超限的真实夹具，核 repo、两侧计数、默认容差及 exceeded。另验同路径一致、无交集及单边路径披露，保留 governance_path 缺失拒绝。

3) 相同总量但路径不同不得混配。超限不能算通过，单侧路径不得混入可比计数。禁止只翻转布尔断言、调整容差或改生产比较逻辑。

4) 独立命名分支及干净工作树，独占 HOME、registry、DB、端点和 CARGO_TARGET_DIR。先收集必测集合，再同版运行，逐名核对，零命中、漏跑、失败或必测跳过均阻断。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance -- --exact
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib handlers::graph_model_migration::tests::

5) evidence/B5d/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

### CT-02 D1 · AC-D1

rust_ext/src/daemon/dispatch.rs:dispatch audit D1 dispatch.rs 职责拆分技术债规划

REQ-02 · B5 T-1798280087729-f6feb98e 已关闭。代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。预分配 T-1798334273168-c29cfc76。

1) 只读取证。规则 47 独立技术债。只读 dispatch.rs 的 dispatch、dispatch_rpc、dispatch_inner 与现有 handlers。固定原基线，和 B5b 使用不同树。

2) 按注册、身份与权限、路由、测试建立符号清单、依赖、迁移顺序和每批目标路径。给出至少两案、可审核差异、回滚点、行数预算及原调用入口与测试名映射。覆盖 B5b 后续合并的同文件冲突。

3) 用漏路由、重复归属、鉴权顺序漂移、测试选择器失配验证清单能发现缺口。禁止机械切行、直接搬代码、创建空提交或改共享图谱。

4) 独立只读工作树，记录命令、路由清单及两案对照结果。仅交拆分方案与验证证据。
tokenslim run python scripts/verify_route_matrix.py

5) evidence/D1/<run>/manifest.json，分轮保存基线、候选 SHA、命令、原始日志、结果集合、首败、负例、脱敏回执及摘要。交接前校验清单为普通文件且哈希相符，独立审查、复验与裁决须同版。

## CT-03 A4 · REQ-01 · AC-A4

docs/testing/manifests/mcp/mcp_tools.json:tools fix A4 真实 stdio 清单逐名与 schema 对账

前置 T-1798334273160-d2dfba4f 已关单。预分配 T-1798379995655-741a98ca。失败撤回本卡隔离候选并保留首败和原输出，退回沿本卡整改。

1) 唯一写入路径 docs/testing/manifests/mcp/mcp_tools.json。以 A3 实现提交 2e5df9477aaca6dd3630e05d64acb2252539b55e 建独立干净具名工作树，路径如 C:/git_work/cw-a4-iso/callwarden。禁止使用共享仓、cw-build 或 cw-acceptance 作执行树。规范仓只读取设计与证据。A1 来源 C:/Users/wanpi/cw-build/a1-0d8f93c7-20261226-r1/target/release/cw-daemon.exe，独立核验 56653312 字节及 SHA256 2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f，复制至隔离树 rust_ext/target/release/cw-daemon.exe 再验。清除共享端点，隔离 HOME、USERPROFILE、.callwarden、registry、DB 和端口。显式设置 CW_A3_RUN_ROOT 为每轮全新树外根，避免写入 A3 历史证据。

2) 先运行完整 A3 套件，由 a3_run 调用 A2 真实子进程，仅 initialize 与 tools/list 至 cursor 耗尽。原件 out/mcp_tools_a2.json 固定哈希并留存，核 source_revision 等于采集 HEAD、工具名与 tool_migration_matrix.json 精确相等、258 唯一且相对旧版只增 task_handoff，逐名核 schema、摘要、初始化、隔离与页数。

3) 保留树外原件 card=TP-08M-A2。正式清单按既有 mcp-tools/v1 合同使用 card=TP-08M，保留 mode、真实来源和采集数据。只允许该 card 字段差异及 UTF-8 LF 序列化，做结构化差异断言。未经验证或含凭据则停止。原子替换后用新树外根复跑 A3（24 项）及路由校验。禁止改测试、提取器、矩阵、冻结账本和共享运行时。

4) 用树外副本变异同数换名、漏项、重名、空 schema、假摘要、未耗尽 cursor 均须检出，失败不覆盖原件。保留 TP-06 回放，不手填缺失工具。
tokenslim run python -m pytest --noconftest tests/acceptance/inventory/mcp/test_mcp_tools.py -p no:cacheprovider -v --junitxml=<本轮树外路径>/a4.xml
tokenslim run python scripts/verify_route_matrix.py

5) evidence/A4/<run>/manifest.json，分轮归档输入、源码及产物 SHA、原始 JSON 与正式清单差异、实际命令、日志、JUnit、24 项收集与结果集合、首败及脱敏回执。缺测/跳过/失败阻断。交接前复核清单文件与摘要，独立审查、复验与裁决均绑定同版。

## CT-04 · 2026-12-27 · 并行只读取证

本节替代原 A9、B4 候选条目的时序和范围。精确条款与角色模板绑定见 parallel-audits.json。两张卡各 1 步，代码固定 a8f399c8eb983658307a4a5bdad6a50b35a1a1d7，编辑白名单为空。证据写树外，交接引用路径与摘要。撤销时停止本轮并保留所有证据。

### A9 · T-1798381093958-59975bc3 · AC-A9

REQ-01 | must | A9 | blocked-by: none (CT-04)
只读独立工作树，固定代码 a8f399c8eb983658307a4a5bdad6a50b35a1a1d7。在规范仓查 contracts.md CT-04、test-plan.md 的 AC-A9。不依赖或读取 A4 候选产物，最终对账仍须 A4 关单。
从静态源与注册代码独立枚举历史和当前名称，逐名双向比较 MCP 245/258 与 CLI 84/87，解释增删改名、重复项与分类偏差。核对 op_class、backend、skip、矩阵、哈希和消费者。提交版本化变更提案、影响与回滚清单。
数字仅作历史参照。证明同数换名和哈希漂移可检测。不得放松 real_new、改历史基线、批准或重生成冻结数据。
运行 self_check，逐个保存漂移文件、期望与实际摘要，区分已知五处和新差异。异常或来源不完整须标明阻断项。
只交审计结果。缺证或必需测试未过须明确阻断对应验收。禁止改仓、空提交、合并、推送、共享数据写入、全量刷新或部署。

1) 只读独立工作树，固定代码 a8f399c8eb983658307a4a5bdad6a50b35a1a1d7。在规范仓查 contracts.md CT-04、test-plan.md 的 AC-A9。不依赖或读取 A4 候选产物，最终对账仍须 A4 关单。
2) 从静态源与注册代码独立枚举历史和当前名称，逐名双向比较 MCP 245/258 与 CLI 84/87，解释增删改名、重复项与分类偏差。核对 op_class、backend、skip、矩阵、哈希和消费者。提交版本化变更提案、影响与回滚清单。
3) 数字仅作历史参照。证明同数换名和哈希漂移可检测。不得放松 real_new、改历史基线、批准或重生成冻结数据。
4) 运行 self_check，逐个保存漂移文件、期望与实际摘要，区分已知五处和新差异。异常或来源不完整须标明阻断项。
tokenslim run python docs/testing/planning/inventory/validate.py --self-check
5) 树外独立 evidence/A9/<run>/manifest.json。记录 SHA、环境、命令、原始日志、逐项结果、首败、负例、脱敏来源与散列。交接前核普通文件及摘要，审查、复验与裁决须同版。只交审计结果。缺证或必需测试未过须明确阻断对应验收。禁止改仓、空提交、合并、推送、共享数据写入、全量刷新或部署。


### B4 · T-1798381093990-377ace9d · AC-B4

REQ-02 | must | B4 | blocked-by: none (CT-04)
只读独立工作树，固定代码 a8f399c8eb983658307a4a5bdad6a50b35a1a1d7。在规范仓查 contracts.md CT-04、test-plan.md 的 AC-B4。不依赖或读取 A4 候选产物，最终对账仍须 A4 关单。
核查根 .mcp_audit.md、忽略规则、本地 Git 全部可见引用、获准的项目归档和历史证据。逐源记录检索范围、命令、命中和不可访问项。核 173/206 原件来源、版本、内容与 SHA256。找不到可信原件时交缺口清单和替代验收建议，交规划侧审批。分开记录当前注册与历史证据。
以仅含数字的伪阳性和缺件场景核对断言边界。禁造报告、用当前 258 替代、改测试或把 skip 算通过。未解决则阻断 B6。
先收集必需节点，再运行命名测试并保留树外 JUnit，逐名核对失败、skip、xfail 与未执行项。将 <out> 替换为树外本轮目录。
只交审计结果。缺证或必需测试未过须明确阻断对应验收。禁止改仓、空提交、合并、推送、共享数据写入、全量刷新或部署。

1) 只读独立工作树，固定代码 a8f399c8eb983658307a4a5bdad6a50b35a1a1d7。在规范仓查 contracts.md CT-04、test-plan.md 的 AC-B4。不依赖或读取 A4 候选产物，最终对账仍须 A4 关单。
2) 核查根 .mcp_audit.md、忽略规则、本地 Git 全部可见引用、获准的项目归档和历史证据。逐源记录检索范围、命令、命中和不可访问项。核 173/206 原件来源、版本、内容与 SHA256。找不到可信原件时交缺口清单和替代验收建议，交规划侧审批。分开记录当前注册与历史证据。
3) 以仅含数字的伪阳性和缺件场景核对断言边界。禁造报告、用当前 258 替代、改测试或把 skip 算通过。未解决则阻断 B6。
4) 先收集必需节点，再运行命名测试并保留树外 JUnit，逐名核对失败、skip、xfail 与未执行项。将 <out> 替换为树外本轮目录。
tokenslim run git rev-list --objects --all; tokenslim run python -m pytest tests/test_mcp_tools_naming.py -p no:cacheprovider --import-mode=importlib -v --junitxml=<out>/naming.xml
5) 树外独立 evidence/B4/<run>/manifest.json。记录 SHA、环境、命令、原始日志、逐项结果、首败、负例、脱敏来源与散列。交接前核普通文件及摘要，审查、复验与裁决须同版。只交审计结果。缺证或必需测试未过须明确阻断对应验收。禁止改仓、空提交、合并、推送、共享数据写入、全量刷新或部署。

## CT-05 · 2026-12-27 · REQ-02 B5e

T-1798383702661-bf92bff1 · AC-B5e · audit · 步骤 1 · Owner Executor。精确角色、输入来源、四个文件的 Git blob 与锁文件见 rust-integration.json。唯一产物为隔离组合候选及证据。无需改写任何源文件。撤回只停止该轮候选，保存历史。

1) 仅在树外独立克隆的干净具名分支，以 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c 为父基线，按 a→b→c→d 原样集成已批准提交，留存可复验候选 SHA、分支及树。规范仓读取 .design/p0-reconciliation-20261226/rust-integration.json 的 inputs 和 test-plan.md CT-05。B5b 从 C:/Users/wanpi/cw-build/b5b-c2ec0ba7-20261226-r1/callwarden 取，另三项从规范仓取。核每项 parent、唯一文件与 blob，组合差异恰为四文件，冲突或取件缺失停止。禁止手改源码、断言、快照、锁文件及共享分支。
B5a aaaa673e33e80383813d67f85badda0cc9864914 rust_ext/src/daemon/task_collab_lifecycle.rs
B5b 2966ca22000ba13c562c5af8bd82dd765e95f0f1 rust_ext/src/daemon/dispatch.rs
B5c 0456c723a3adfd20aa083b0ddba1c5edbc9da6a6 rust_ext/src/daemon/cas.rs
B5d 88011fb4a799313ebc70483ef89d3a6b9b9ab899 rust_ext/src/daemon/handlers/graph_model_migration.rs

2) Rust 1.96.0，--locked，隔离空 target、HOME、DB、端点、证书和日志。先列全再实跑默认特性 lib、bin、集成测试及 doctest。以目标和完整名核 B5 旧 2937 项与现有集合、增删改名、四项回归、A5 两项矩阵测试与具名分支 git_probe。逐批 ≤300，保留原始日志、机器生成 JUnit 和汇总。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list

3) 单列所有 ignored。r2_full_build_probe 必须用实际完整名 --ignored --exact 单跑，R2_PROBE_PHASE=full，R2_PROBE_ROOT 指向授权隔离源码，R2_PROBE_DB 仅可用本轮全新私有临时目录下不存在的路径，先验证无链接和越界，探针会删库。其余忽略项逐名证明范围，必测跳过即阻断。

4) 核候选与输入完全一致、required 集等于实跑集且全部通过、退出码为零。验证空集、同数换名、遗漏、重复、失败、必测跳过均能拦截。未通过保留首败及最小复现和归属，禁止重跑刷绿、改测、自动放行 DA、推送、发布、全量刷新或写共享库。

5) 树外 evidence/B5e/<run>/manifest.json，含版本、输入及组合摘要、分支和提交、实际命令、原始收集和执行日志、退出码、JUnit、集合差异、探针隔离证明与脱敏回执。交接前验普通文件和 SHA256。独立 Reviewer 与 Adjudicator 须同版核验。

## CT-06 · REQ-01 · A8 · 2026-12-27

T-1798435858671-9501a617 · AC-A8 · 取代 A8 候选条目。独立 Executor 对 docs/mcp_tools.md 一步交付，源文件只读，版本及角色绑定见 a8-reference.json。失败保留证据，停止交付本卡候选，禁止动共享分支。

1) 唯一写入 docs/mcp_tools.md。从 A4 ef5d8c7dc11cba76602a23f14491b6600b7b02c1 创建独立干净具名分支，核 docs/testing/manifests/mcp/mcp_tools.json 的 Git blob 06288da1a97d33fabf8b6f2090b79c9480eb31e3。规范仓读取 .design/p0-reconciliation-20261226/contracts.md 与 test-plan.md CT-06。禁止在上游工作树或共享分支直接写入。

2) 核 A4 清单、注册、路由矩阵、TOOL_CATEGORIES 和 TOOL_CLI_MAPPING 的名称集合与唯一性，预期 258 工具、17 类、rust_native 214、task_rpc 44、python_compat 0，以同版来源核实。分别执行 --emit-mcp 和 --emit-mapping，验证三段生成内容与二次生成幂等。更新非生成区当前声明及 task_handoff 参数、结果、失败边界和 task handoff 映射，核真实接口，不复制凭证。保留日期、历史事实、锚点和其他手写说明。

3) 在树外副本验证缺失、同数换名、重复、错分类、旧计数、错误映射或旧交接说明均被检出。--check 不覆盖非生成区，须另附逐项来源对照。上游不一致即停止，禁止改脚本、测试、矩阵、历史报告、A4 或静态冻结数据。

4) 保留基线 --check 首败，再按顺序分别运行，<out> 替换为树外本轮目录。先收集必需节点，JUnit 集合与实跑逐名一致、全通过、无漏项或 skip/xfail；单文件 diff，检查生成区和手写区。禁止合并、推送、部署、共享数据写入或全量刷新。
tokenslim run python scripts/gen_category_overview.py --emit-mcp
tokenslim run python scripts/gen_category_overview.py --emit-mapping
tokenslim run python scripts/gen_category_overview.py --check
tokenslim run python scripts/verify_route_matrix.py
tokenslim run python -m pytest tests/test_category_source.py -p no:cacheprovider --import-mode=importlib -v --junitxml=<out>/category.xml

5) 树外 evidence/A8/<run>/manifest.json。保留输入与候选 SHA、命令、退出码、原始日志、集合、JUnit、非生成区对照、负例、幂等摘要及脱敏回执。交接核普通文件及 SHA256，独立审查与裁决绑定同版。

## CT-07 · 2026-12-28 · 合入后回归与独立命名审计开发

A8R 只读。B4a 仅授权开发和验证替代候选，规划侧采用 B4 审计建议 ALT-B4-1 作为本版验证目标，不追认 173/206 报告已存在。旧 AC 的缺证与旧测试首个 skip 原样保留。新旧 nodeid 差集、历史边界、验收有效性须在独立审查与裁决中明确；未认可前 B6 不放行。每项独立工作树、证据和派工，失败只停止本卡，保留首败，不改共享分支。精确输入见 post-merge-cards.json。

### A8R · T-1798456371906-5ea116e1 · AC-A8R

REQ-01 | must | A8R | blocked-by: T-1798280087754-6ccaffb7 A2 closed, T-1798334273160-d2dfba4f A3 closed, T-1798379995655-741a98ca A4 closed, T-1798435858671-9501a617 A8 closed

1) 从规范仓合并提交 69bddb3d002798b190b9f3e86394457f696e8a39 建独立干净具名树，核 tree 467914eba46fd20bda70f1507a102e4b44e9f463，禁止浮动 HEAD 或复用并行候选。规范仓读 .design/p0-reconciliation-20261226/contracts.md、test-plan.md CT-07 A8R。只读回归，不改跟踪文件、不生成空提交。核双亲 84ad095b、041a806f 及五个差异路径。台账按 JSON 键值核父一 402 与父二 399、共有 398 且无值冲突、并集 403 无遗漏，四个交付文件 blob 均与父二一致。禁止复用合并前报告代替实跑。
2) 用已核 A1 产物副本和全新 CW_A3_RUN_ROOT 实跑 24 个隔离采集节点、17 个分类节点，两套分开。--check 与路由验证均通过。核 258 个唯一工具、17 类、214/44/0、task_handoff 及 schema、非生成区说明。A4 正式 JSON 与其他交付文件前后哈希不变。
3) 必测不得 skip/xfail/deselect。仅树外副本验证同数换名、台账漏键和同键异值可被检出。禁止覆盖历史运行根、共享 daemon 或静态冻结产物。若失败保留原始记录、按归属阻断，不改测试、不重跑刷绿。
4) 先逐套 --collect-only 核完整必测集合，再对照 JUnit 与实际运行逐名相等、全过、rc=0。<out> 为本轮树外目录，二进制和隔离参数见 CT-07。不得混入 B4a。
tokenslim run python scripts/gen_category_overview.py --check
tokenslim run python scripts/verify_route_matrix.py
tokenslim run python -m pytest tests/acceptance/inventory/mcp/test_mcp_tools.py --noconftest -p no:cacheprovider -v --junitxml=<out>/A3.xml
tokenslim run python -m pytest tests/test_category_source.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/A8.xml
5) 树外独立 evidence/A8R/<run>/manifest.json，含版本、命令、退出码、输入、首败、收集列表、JUnit、逐名结果与反例、脱敏回执和 SHA256。冻结后不可覆盖，后续回执另存。交接、独立审查与裁决同版核普通文件及摘要。禁止推送、部署、合并、共享刷新、修改历史证据或其他工作树。


### B4a · T-1798456371938-19aa1bad · AC-B4a

REQ-02 | must | B4a | blocked-by: T-1798381093990-377ace9d B4 closed, T-1798379995655-741a98ca A4 closed, T-1798435858671-9501a617 A8 closed

1) 从规范仓合并提交 69bddb3d002798b190b9f3e86394457f696e8a39 建独立干净具名树，核 tree 467914eba46fd20bda70f1507a102e4b44e9f463，禁止浮动 HEAD 或复用并行候选。规范仓读 .design/p0-reconciliation-20261226/contracts.md、test-plan.md CT-07 B4a。仅改 tests/test_mcp_tools_naming.py。按 CT-07 ALT-B4-1 开发替代验收候选，旧测试名到新节点逐项映射。历史 173/206 原件缺失仍如实记录，禁止造旧报告、把当前清单当作历史证明或自动放行 B6。
2) 复现旧版缺件 skip 与裸数字伪阳性。在单文件内用有实质断言的当前命名审计测试替换可选存在性检查。复用 _parse_mcp_server 和 _extract_mcp_tools 独立提取注册名，多源对照正式 TP-08M tools 与工具迁移矩阵，先验结构、类型和唯一性，再逐名双向比较；核 task_handoff、tool_count 与非空 inputSchema。保留其他九个节点与既有 RPC、分类和文档断言。
3) 新增树外临时夹具或内存参数化用例，验证缺件、损坏、错误 card、重复/漏项、同数异名、无 schema、伪造总数和纯数字报告明确失败，输出具体差异。禁止 skip/xfail、降低既有门槛、用计数代替集合、读共享环境或依赖未跟踪原件。
4) 分别在原版与候选收集运行整个命名文件，旧版记录 9+1 来源与 nodeid 迁移，候选全部通过无跳过。复跑分类测试与路由校验。<out> 按轮次替换，必须保留首败，独立复核前不得认定替代验收完成。
tokenslim run python -m pytest tests/test_mcp_tools_naming.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/naming.xml
tokenslim run python -m pytest tests/test_category_source.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/category.xml
tokenslim run python scripts/verify_route_matrix.py
5) 树外独立 evidence/B4a/<run>/manifest.json，含版本、命令、退出码、输入、首败、收集列表、JUnit、逐名结果与反例、脱敏回执和 SHA256。冻结后不可覆盖，后续回执另存。交接、独立审查与裁决同版核普通文件及摘要。禁止推送、部署、合并、共享刷新、修改历史证据或其他工作树。

## CT-08 · 2026-12-28 · 步骤绑定回归和复测集预检

每项一个步骤、独立版本、独立责任人和证据。固定输入源见 next-wave-inputs.json，精确角色及验收条款见 next-wave.json。失败仅撤回隔离候选，不改历史证据。

### B5a-T · T-1798472673246-eda140a2 · AC-B5a-T

REQ-02 | must | B5a-T | blocked-by: T-1798334273140-ce92b12e (B5a closed)

1) 以 aaaa673e33e80383813d67f85badda0cc9864914（tree eeb5bd47b67fcc70007740d538265b40fcd50163）建独立干净具名树，规范仓读 .design/p0-reconciliation-20261226/contracts.md 和 test-plan.md CT-08。禁止复用其他工作树、浮动 HEAD 或改共享分支。承接 B5a Reviewer F1。仅在 task_collab_tests.rs 追加独立内联测试模块 handoff_step_guard，复用现有测试支持与隔离临时库。禁止改生产逻辑、其他模块、Cargo、锁文件、既有断言及超线 governance 文件。本卡验证已关单 B5a 候选，不以 master 或 B5g 替代。
2) 经真实 handle_task_handoff 路径，在其余前置均合法时验证有步骤任务传 null、不存在步骤、其他任务真实步骤，无步骤任务传非空，均精确返回 E_HANDOFF_STEP_REQUIRED。每个拒绝比对前后任务、步骤、交接事件、派工完成和整改记录不变。正例覆盖有步骤合法步骤和无步骤 null，成功重放零增量。
3) 禁止靠缺失权限、租约、verdict 或输入字段伪造负例，禁止只检查错误字符串或源文本。保留原 adjudicator_returned 错配语义。仅在隔离临时副本把新增测试移植到修复前 020d8a49，实证原缺陷与修复版行为差异，编译失败不算复现。
4) 固定 Rust 1.96.0、--locked，独占空 target、HOME、端点、DB。先列出全名，核新增用例及所有既有 stepless 关联节点，再同版运行。必测全过无漏项、重复或 ignored，机器生成 JUnit，保留首败。
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::handoff_step_guard::
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless
5) 树外独占 evidence/B5a-T/<run>/manifest.json。先 claim 再写入。记录版本、输入 SHA、命令、退出码、收集与结果集合、原始日志、负例及脱敏回执，文件关闭后冻结。排除动态日志与后续回执，冻结后禁止覆盖。独立审查、验收、裁决核同版文件和 SHA256。禁止主干合入、推送、部署、全量刷新、共享库写入及改历史证据。


### B6-P · T-1798472673248-e0d39df1 · AC-B6-P

REQ-02 | must | B6-P | blocked-by: T-1798456371938-19aa1bad (B4a closed)

1) 以 4f1f8616bef783e585fd0db5bdb65e2435aa59ac（tree 933fdd40763726cef28e34367902efd2d4c90772）建独立干净具名树，规范仓读 .design/p0-reconciliation-20261226/contracts.md 和 test-plan.md CT-08。禁止复用其他工作树、浮动 HEAD 或改共享分支。只读预检。以 B4a 已关闭候选为 Python 采集输入，来源 C:/git_work/cw-b4a-iso/callwarden。基线 69bddb3d，差异仅 tests/test_mcp_tools_naming.py。仅交可复用的 B6 选择清单、差异和阻塞报告，禁止改代码、启动共享 daemon、执行 B6 全量验收或放行下游。
2) 依 test-plan.md 起始 21 文件和旧 345 例 JUnit 逐名重收集。单列 TP-08M、frozen、F401 关联集，核历史 110 说法与原卡 101+4 的版本和来源，列实际重叠和去重后全集。对照 B4a 保留 9、退役 1、新增正式审计 1 和负例 9，记录每一增删改名、选择理由、所需二进制和隔离参数。
3) 以树外清单副本证明同数换名、重复、漏收集、空集和缺来源可检出。不得用文件行数冒充节点数，禁止把历史缺件当通过、杜撰 110 例或复用旧结果。无法复原的集合逐一标缺证并保留为 B6 阻塞。
4) 先核旧证据摘要，再 --collect-only 收集完整 nodeid。提交机器可读 required.json、delta.json、批次命令和来源摘要，给出失败与未核范围。最终组合版本须重新收集，预检不等于 B6 通过。<files> 按 CT-08 展开。
tokenslim run python -m pytest --collect-only -vv --import-mode=importlib -p no:cacheprovider <files>
tokenslim run python -m pytest --collect-only -vv --noconftest -p no:cacheprovider tests/acceptance/inventory/mcp/test_mcp_tools.py
5) 树外独占 evidence/B6-P/<run>/manifest.json。先 claim 再写入。记录版本、输入 SHA、命令、退出码、收集与结果集合、原始日志、负例及脱敏回执，文件关闭后冻结。排除动态日志与后续回执，冻结后禁止覆盖。独立审查、验收、裁决核同版文件和 SHA256。禁止主干合入、推送、部署、全量刷新、共享库写入及改历史证据。
