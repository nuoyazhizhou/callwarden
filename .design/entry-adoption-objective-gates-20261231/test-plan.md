# 验证计划

执行侧读取本目录 ac-map.md，基于钉定证据、测试源及收集结果反查节点。每卡按步骤取证，执行前冻结非空 required 集及正负例，区分本卡与累计回归。先核工具、版本及资源隔离。无权、缺测、缺实际回执时阻塞。禁止操作真实业务旧卡 T-1798445329676-af598c58、T-1798445333948-adf65980 和 T-1798383702661-bf92bff1。E04-D 和 B5e-GOV 仅作只读历史参照。

## ADOPT

1. 用 tokenslim run git rev-parse refs/heads/master、ls-tree、diff-tree、cat-file 对齐 inputs.json。核父树、候选树、本地 ref 三方的 mode、blob 和原始字节 SHA256。三方合成仅在临时副本用 git merge-file -p，输入顺序为审定版本、旧 HEAD、原本地，按 LF 预演并核 localLoopPreviewLF。落地恢复原换行约定、原有三个修改块，不将其纳入提交。核其他脏文件、全部未跟踪项及历史台账内容保全。验证少一项、只写账本、同名错对象、模拟 ref 变化、三方冲突均不能放行。
2. 继承 .design/p0-parallel-20261230/test-plan.md 的 INT 测试全集和模板两项命令，引用 inputs.json 所列 INT 证据。去重后 448 个原必测节点逐名复核，另列原有一项 baseline_exempt 原因及现状，不得新增豁免或覆盖其他必测。新增节点另计。预演及最终 master 导出的干净副本各跑完整集合，本地叠加副本另跑入口与模板验证。实际加载路径限本卡。创建后停止、询问零写、执行仅指定单、旧入口、未授权和粘贴内容负例全部留痕。禁止启动 E06 客户端。
3. tokenslim run python -B -m pytest <目标> --import-mode=importlib -p no:cacheprovider，先 --collect-only -q 后 -v --junitxml=<本轮文件>。前后两次证明 master 命中相同已审对象，最终核全部路径、提交范围、工作区差异与台账。只提交独立 ledger-delta，既有 cw_task_commit_ledger.json 不得覆盖或回退。

## 治理矩阵

- G1 用 tokenslim run python -B 从文档提取 JSON 样例并解析，生成样例与预期判定对照。只认模板交付，不推断代码已具备能力。
- K1 初始化。旧版兼容、审计、合法结果、错误类型、未知版本、重复、空、超界、自指环、未授权工作区、真实创建及 bootstrap 往返、失败无残留。
- K2 修订。合法追加、旧版升级、删除或替换条件、旧哈希、并发写入、重放和原版可读性。
- K3 结果。使用审计 step2/fixture-harness 的 A/C/D 为参照构造隔离副本。无关系、反向、换后继、同名跨区、缺凭据、后继未闭或重开、旧叶未关、部分满足和全部满足。不得仅凭文字或令牌存在作结论。
- K4 评审。任务级 pass 与 block 两臂，首次和 amendment，原本步骤级、同人、异版及幂等约束，拒绝前后核 verdict 与事件。
- K5 执行与关闭。直接 close、apply 后 close、判定后状态变化、waiver、无步骤、聚合父卡与开放子卡、旧合同和纯审计。证明失败不推进。
- K6 级联。仅授权节点可写。覆盖缺身份、错角色、过期租约、旧 fencing、跨工作区、无权祖先、关系错配、未闭后继、合法旧叶、普通 pending、未解决失败、循环父链和安全重入。保留明确拒绝或部分完成清单。
- G2 仅在私有验证副本注入临时模块声明，禁提交脚手架。G3 后须在未修改候选中运行。G6 正例迁移先保持旧语义，缺陷前态另作受控负探针。G7 新拒绝断言由自动测试或隔离驱动执行，不能仅用静态检索。

## 通用证据

控制面仅用规范仓 daemon 及当前官方身份。测试面独占 HOME、证书、数据库、端点、日志、临时目录和 CARGO_TARGET_DIR。G2–G7 使用 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib，先 -- --list，按涉及符号与既有测试选择，逐例 -- --exact，G7 加跑完整 --lib 和审计 step2/rust-test-results.json 原 30 节点，核去重集合和测试二进制。JUnit 及 Rust 原始日志由项目工具解析。required、collected、executed 和 passed 逐名一致，退出 0，无 skip、xfail、deselect、缺失或重复，历史例外单列。任何失败留首败、原因和新轮次，不刷绿。

每轮新建 contracts.json 指定的证据目录，按 AC 保存命令、输入版本、输出、SHA256、JUnit、独立身份的脱敏回执、失败快照、风险和恢复步骤。manifest 冻结后不覆盖，复核和裁决原件分别追加，禁止记录原始秘密。每卡独立 ledger-delta 逐条记录 task、step、commit、来源、差异和证据。保护 E06、cw-alm、已有证据和其他候选，不回收、不刷新共享环境、不推送或部署。
