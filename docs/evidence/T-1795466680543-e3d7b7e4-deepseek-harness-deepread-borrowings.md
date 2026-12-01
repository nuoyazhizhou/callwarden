# 证据 T-1795466680543-e3d7b7e4 · 步骤 S-1795466682205（step_index 1）：deepseek-harness 深读可借鉴点

- 任务：T-1795466680543-e3d7b7e4「深读 deepseek-harness：everything-is-a-plugin 插件治理实现」
- 步骤：step_index 1（action=逐个深读并提取可借鉴点）
- 认领身份：agent_id=deepseek-executor-r1，role=executor，session=sess-deepseek-executor-r1-resume-001（lease L-5614e02cfe9b6d08，fencing_counter=2）
- 分析对象：`testcode/deepseek-harness` HEAD `4b399c39a6d1479cd84ca591b4d7c88e24d38a96`（版本 0.2.3-alpha.2）
- 方法：对步骤 0 选定的 5 个核心文件逐个完整 Read（合计 4294 行），每条借鉴点带 `file:line`（本轮 Read 实测锚点，未依赖 step#0 旧记录）；按「可直接落地 / 需改造 / 不适用」三分类
- 三分类口径：**可直接落地** = callwarden 现有 Python daemon / task 治理链可近乎照搬的设计；**需改造** = 思路成立但要按 callwarden 单 daemon / 治理角色语义改造；**不适用/反例** = 名实不符或与 callwarden 假设冲突的设计，仅作诚实记录
- 编号：接续分析报告现有条目（当前最大 87），从 88 起

## 一、可借鉴清单（18 条，编号 88-105）

### A. 插件发现与启动侧分层合成（profile.ts）

88. **【可直接落地】失败跳过并显式报告，不炸启动**（`packages/boot/app-boot/src/profile.ts:689-713, 114-118`）
    - `loadProfileDirectory` 对每个 bundle 的解析/manifest/平台/兼容性/patch 加载逐个 try-catch（L690-707），失败 push 进 `skippedBundles`（含 packageName + reason）继续加载其余；`reportSkippedBundles` L114-118 由 launcher 在启动时一次性把每条 skipped 输出到 stderr（注释 L110："loading never prints, so launchers call this once per start"）。
    - **对 callwarden 的意义**：角色卡/技能/MCP 工具清单加载应遵循同一语义——单个能力损坏降级为「跳过 + 显式报告」，不阻塞 daemon 启动；且报告职责与加载职责分离（加载静默、launcher 统一汇报），避免日志重复。

89. **【可直接落地】幂等初始化 + 名称严格校验**（`profile.ts:165-172, 198-217`）
    - `initProfile` 对 manifest/patch 文件/workspace 文件逐个 `if (!existsSync)` 才写入（L204-216），注释 L194 "Existing files are never touched, so re-running is a no-op"；`resolveProfileDir` L166-168 拒绝空名/含斜杠/`.`/`..`/`node_modules`（注释 L167 "Node reserves this name for dependency lookup"）。
    - **对 callwarden 的意义**：callwarden 初始化工作区/任务目录可照搬「存在即不覆盖」幂等语义；资源名校验拒绝路径穿越是硬安全项，name 参数进入 join 前必须过滤。

90. **【需改造】声明式有序 patch 分层合成**（`profile.ts:1-14 文件头, 755-762`）
    - 树合成顺序 = 按 `dsh.profile.bundles` 序逐个应用 bundle patch 到空 entry 列表 → profile 自身 patch 层 → launcher 层（`--patch` 文件与 flag 派生 patch）；`composeEntries` L755-762 用与 boot include 完全相同的单次 `applyEntryPatches` 调用（注释 L748-750："so flag derivation and config dumps see exactly what mounts"）——同一合成函数服务启动与预览，杜绝两套实现漂移。
    - **对 callwarden 的意义**：callwarden 的角色配置层（daemon 权威 prompt + 用户覆盖 + 临时 flag）可借鉴「有序分层 + 单一合成函数」，尤其「预览与实际执行共用同一合成路径」保证 `task show` 展示的配置与 daemon 实际使用的一致；改造点：callwarden 无 YAML patch 体系，落地为 Python 侧 ordered overlay dict 合并。

91. **【需改造】双锚点解析 installation-first 防本地副本劫持**（`profile.ts:651-662, 629-637`）
    - `resolveBundleDir` 先从 dsh 安装锚点解析、再从 profile 目录解析（L654），注释 L641-644 明示合同："in-box bundle always comes from the same installation as the running dsh, never from a profile-local copy"；`packageDirFromAnchor` L629-637 按 Node 自己的 node_modules 查找顺序探测（与 Loader 结果一致，注释 L626-628）。
    - **对 callwarden 的意义**：daemon 内置能力（角色合同、治理脚本）应固定从「安装权威源」解析，用户工作区同名覆盖不得劫持内置语义；与 callwarden 已做的「prompt 字段 daemon 权威、客户端不 derive」同构。改造点：callwarden 是 path-based 而非 module-resolution，落地为固定搜索序。

92. **【不适用/反例】版本迁移兼容层成为永久负担**（`profile.ts:219-237`）
    - `removeLinkProjections` L219-237 专门清理 0.1.5 时代 link backend 留下的 `.dsh-module-fallback` 投影（`symlinksUnder` L240-254 处理顶层与 `@scope` 两层），每次 `loadProfile` L742 都无条件执行。这是发布演进留下的清理税：一次目录布局变更让后续所有版本都背着兼容代码。
    - **定性**：对 callwarden 的反面启示——内部状态目录布局（如 `.callwarden/`）一旦发布给用户，后续每次重排都要写清理代码；应在首次发布前锁定布局，或给内部目录带版本号（`layout-v1/`）使迁移可整体退役而非逐处清理。

### B. 运行期插件生命周期（plugin-manager/index.ts）

93. **【可直接落地】受影响文件快照回滚 + 原子写回**（`packages/boot/plugin-manager/src/index.ts:99-100, 1261-1276, 1099-1103`）
    - `RESTORED_FILES = ['package.json', 'pnpm-lock.yaml']` L100 是安装可能重写的文件清单；`readRestoredFiles` L1261-1268 在操作前读快照（缺失文件记 undefined），`restoreFiles` L1271-1276 用 `writeFileAtomic(path, content, { mode: 0o600 })` 原子写回或 `rm(force)` 恢复「原本不存在」状态；installBundle 的 catch L1099-1103 无条件回滚（"pnpm has exited by now, so the files it rewrote go back as they were"）。
    - **对 callwarden 的意义**：callwarden 的任务文件/证据文件批量写操作（如多文件 handoff、manifest 回填）可直接照搬「操作前快照 + 失败无条件原子恢复」，尤其「恢复『不存在』也要显式 rm」这一半常被遗漏。

94. **【可直接落地】跨进程文件锁 + 磁盘状态前后快照判定 changed**（`plugin-manager/index.ts:1385-1409, 1457-1465`）
    - 所有变更操作包在 `withFileLock(join(profile.dir, 'package.json'), ..., { waitMs: lockWaitMs })` L1385-1409 内（跨进程互斥）；`diskState()` L1457-1465 把 4 个治理文件读出后 `'\0'` join 成指纹，操作前后各取一次，`result.changed = before !== this.diskState()` L1406——「是否变更」以磁盘真实状态为准而非操作意图。
    - **对 callwarden 的意义**：daemon 已有 lease fencing，但「文件级变更检测」可照搬给 `.callwarden/` 台账写路径：报告 changed 用磁盘 diff 而非「我以为写了什么」，防静默无操作被记成已变更。注意：锁粒度是单文件而非全目录，与 callwarden task 级 lease 语义一致。

95. **【可直接落地】多 registry 依次 fallback，只对「registry 类失败」降级**（`plugin-manager/index.ts:897-929, 1064-1066`）
    - `askRegistries` 按 plan 顺序问每个 registry（L901），失败时先 `classifyInstallFailure` 分类（L910），仅 `attributeFailure(...) === 'registry'`（不可达/超时/无此包）才 `continue` 下一个（L914），包自身的兼容性拒绝（`incompatible-version`）不换 registry 重试（installBundle L1052-1053 注释 "A compatibility refusal is the package's own answer, so no other registry is asked"）；每次尝试记入 `attempts` 数组随结果返回（L900, L913, L919）。
    - **对 callwarden 的意义**：任务派发/网络重试应区分「基础设施失败」（换节点重试）与「对象自身失败」（拒绝是终态答案）——正是 team-lead 指示里「网络间歇故障重试 vs E_REQUEST_ID_REUSE_MISMATCH 换新 id」的机制化版本；每次尝试的完整 attempts 审计链可照搬进 report 证据。

96. **【可直接落地】取消语义三态 + applying 阶段不可取消**（`plugin-manager/index.ts:1128-1148, 127-133`）
    - `cancelInstall` 返回三态：`not-running`（无此 id）/`too-late`（已进入 applying：pnpm 已退出、bundle 正被选中加载，"cannot be stopped" L129）/`cancelled`；`waitForInstall` L1128-1131 允许丢失响应的客户端凭 requestId 恢复结果（注释 L131 "shared with clients recovering a lost response"）。
    - **对 callwarden 的意义**：长操作（如 build_graph 异步化、handoff 重试）取消接口应显式区分「没在跑/太晚/已取消」而非一律接受；凭 requestId 幂等取回结果对接 callwarden 已有的 dedupe 记录语义。

97. **【可直接落地】操作审计三相上报 + 损坏元数据不阻塞主操作**（`plugin-manager/index.ts:1382-1423, 1443-1455, 313-315`）
    - `change()` 在操作开始报 `started`、结算报 `settled`（含 application/changed/errorCode/restartReason）、锁异常报 `unknown`（L1382, L1411, L1418-1423）——三相俱全，无「只报成功」；`operationVersion` L1443-1455 读取诊断元数据失败只返回 undefined（注释 L1452 "Disabling or removing a broken package must not depend on diagnostic metadata being readable"），`diagnosticVersion` L313-315 拒收超 128 字符的异常版本值。
    - **对 callwarden 的意义**：治理事件（claim/report/handoff）审计可借鉴 started/settled/unknown 三相而非只记终态；「诊断信息损坏不得阻塞治理动作本身」直接对标 callwarden 的原则——证据读取失败不应阻止 task 关闭。

98. **【需改造】管理组件自保护，防自我卸载**（`plugin-manager/index.ts:344-345, 1308-1318, 187-206`）
    - `managementBundles` 集合 L345 缓存携带插件管理能力的 bundle；`protectsManager` L1308-1318 扫描 bundle rows 命中 `PROTECTED_PLUGINS` 或自身 ownerEntryId 则加入保护集；`updateRefusal` L194 对管理 bundle 拒绝更新（"carries plugin management and cannot be removed"），`listPlugins` L487 给这些行标 `readOnlyReason: 'management-required'`。
    - **对 callwarden 的意义**：治理环自身的任务（如 daemon 升级、adjudicator 配置变更）需要「谁在管它就保护它」的显式保护语义，防止 executor 通过治理流程把自己拆掉；改造点：callwarden 无 bundle 概念，落地为任务标记 + handoff 门禁拒绝。

99. **【需改造】更新 = 先检查 → 移除 → 安装 → 失败恢复旧版；网络预检先行**（`plugin-manager/index.ts:745-808, 781-790`）
    - `updateBundle` 流程：check（目标版本必须 semver 更新且 registry 上存在、声明 bundle、兼容，L760-762, L860-875）→ remove → install → 失败时 restore 旧版（L799-807，registry 版从原 registry 装、Git 版从保存的 spec 装，注释 L802 "cancelling the update cannot leave the package removed"）；Git 更新先做 host 可达预检（L781，注释 L780 "would fail the target and the reinstallation alike, so nothing is removed"）。
    - **对 callwarden 的意义**：破坏性替换（如角色合同改版、daemon 配置迁移）的「先检查新→再移除旧→失败自动回装旧」三段式与「预检失败不动手」可直接对齐；改造点：callwarden 的替换对象是文件/配置而非 npm 包，restore 需要配合可借鉴 93 的文件快照。

### C. harness core 调度（agent-loop/index.ts）

100. **【可直接落地】工厂所有权集中追踪 + 失败聚合不静默**（`packages/core/agent-loop/src/index.ts:54-109, 47-51`）
     - `FactoryOwnership` L54-109：`accepting` 标志 + `teardown` AbortController L55-58；`track()` L73-76 登记每个 live agent 的拆除函数、`trackStartup()` L79-83 收纳先于 agent 存在的启动任务；`dispose()` L95-108 顺序 = 先 `accepting=false` → abort → resolve inactive → `Promise.allSettled` 等全部结算 → 收集失败；`throwCollectedFailures` L48-51 单失败原样重抛、多失败包 `AggregateError`。
     - **对 callwarden 的意义**：daemon 停机/会话回收时对多个活动任务（lease 心跳、后台扫描、报告写盘）的有序拆除可直接照搬：先拒绝新工作、再广播取消、等全部结算、失败聚合上报而非首个失败吞掉其余。

101. **【可直接落地】拆除 memoized：多 owner 竞争共享同一拆除**（`agent-loop/index.ts:491-496, 494`）
     - `const teardown = (): Promise<void> => (disposing ??= (async () => {...})())`——多个 owner（caller、factory、scope fiber）同时要求拆除时，全部等待同一个 memoized promise；注释 L491-492 "memoized so every racing owner awaits one quiescence"。
     - **对 callwarden 的意义**：与 lease fencing 同构——同一任务的多次取消/关闭请求应收敛到同一次拆除执行而非并发重复执行；落地为「拆除 promise 缓存 + 身份校验」。

102. **【可直接落地】取消后到达的值显式释放**（`agent-loop/index.ts:128-149, 734-741, 796-801`）
     - `raceAbortCall` L128-149：操作完成但竞速已因 abort 抛错时，`releaseAbandoned` 回调释放「迟到」的资源（L144-146）；createAgent 用它关闭迟到的 session handle（L740）、resume 用它关闭迟到的 persistence handle（L800）。
     - **对 callwarden 的意义**：RPC 超时/取消后后台仍在完成的写操作（report、commit）需要显式释放/落盘路径，防止「取消了但文件句柄/半成品文件泄漏」；与 daemon 已有的 handoff 后补遗（29630ea 实测的「被拒 handoff 亦写 dedupe 记录」）语义一致，可作为普遍模式。

103. **【可直接落地】仅「确实不存在」才降级，损坏保持响亮失败**（`agent-loop/index.ts:424-431`）
     - `restoreOrCreateConfigured` 恢复失败时仅 `SessionPersistenceNotFoundError` 降级为首次创建（L428-430，注释 L426-427 "Only a genuinely absent stored session falls back to first creation; corruption, ownership conflicts, and backend failures stay loud"）。
     - **对 callwarden 的意义**：任务状态恢复（如 daemon 重启后重建 in-memory 投影）应只对「记录不存在」降级创建；文件损坏/锁冲突/后端故障必须抛错而非静默重建（重建会掩盖数据丢失）。

104. **【需改造】中断生命周期合成 closer 修复**（`agent-loop/index.ts:802-810`）
     - resume 读取持久化日志后，`interruptedTurnClosers(persisted)` L809 为被打断的 final turn 合成缺失的 closers（missing tool errors、step/end、turn/end），通过同一 handle 以普通 batch 追加（注释 L803-805 "persistence hands back the physically valid log; an interrupted final turn receives synthetic closers"）。
     - **对 callwarden 的意义**：任务被中断后恢复时，可将「缺失的终态记录」（如 executor 中断未 report）合成为显式 synthetic 终态（`interrupted`）而非永远 pending；改造点：合成记录必须带标记区分于真实执行记录，避免审计失真。

### D. 工具注入与执行守护（tools/index.ts、tools/pipeline.ts）

105. **【可直接落地】注册时严格校验 + 保留名无条件保留**（`packages/core/tools/src/index.ts:128-153, 145-147`）
     - `register` 校验 output 声明（L131-135）、timeoutMs 正有限（L137-141）、重复名抛错（ToolLayer L68-70）；保留名 `run_code` 无条件拒绝注册（L145-147，注释 L142-144："any agent may select a code mode for itself, so a name free to take under the deployment default would become a collision the moment a preset mounted"）——即「默认配置下空闲的名字在 preset 挂载后也会冲突」，保留名判定与当前部署无关。
     - **对 callwarden 的意义**：MCP 工具名/任务 step 动词注册应带保留名表（如 `report`/`handoff`/`claim` 治理动词不开放给插件工具），且保留判定不随当前配置变化；错误信息区分「global 冲突」与「scope 冲突」并给出精确指导（L69-70）可照搬。

106. **【可直接落地】危险 API 在调用点拒绝并教学**（`tools/index.ts:162-189`）
     - `restrict` 对全局 context 调用直接抛错并给出替代方案（L165 "a context-global restriction would mask every agent — deny the tool for the intended agent instead"）；空 filter 抛错（L170 "an empty filter is almost always a materialized-empty-config bug"）；未知名抛错并列出全部已知名（L180-183）。
     - **对 callwarden 的意义**：三类拒绝信息都是「错误 + 为什么 + 怎么做对」的教学式设计，callwarden 的 CLI/治理错误信息（如 E_LEASE_REQUIRED）可对齐——尤其「空 filter 很可能是配置物化 bug」这类把常见根因写进错误的模式，能显著降低排障成本。

107. **【可直接落地】fail-closed 调度分类与降级语义显式区分**（`packages/core/tools/src/pipeline.ts:106-115, 452-494`）
     - `executionMode` L106-115：并发分类器未知/隐藏/抛错一律 `exclusive`（注释 L104 "the fail-closed scheduling mode"）；审批降级 L452-494：approval 服务缺失、agent 缺失、rejected、cancelled、unavailable 五种情况各有**不同 error code**（APPROVAL_REJECTED / CANCELLED / UNAVAILABLE，注释 L448-450 "so the model can tell a human 'no' from an absent approval channel"）。
     - **对 callwarden 的意义**：人审 gate 缺失时的降级必须可区分「人明确拒绝」与「审批通道不在」——callwarden 的 reviewer BLOCKED/裁决不可用语义可照搬此三分法；调度安全分类 fail-closed 与 callwarden 「存疑即不通过」一致。

108. **【可直接落地】错误边界 total 函数 + 执行器卸载 fail-closed**（`pipeline.ts:669-683`、`tools/index.ts:346-349`）
     - `toolErrorMessage` L669-683 对 hostile thrown value（getter 抛错、coercion 抛错）也 total（注释 L679-680 "Error normalization is the outermost safety boundary, so its fallback must itself be total"）；`setExecutor` 卸载时置空 executor 但保留 record（tools/index.ts L346-349 "Keep an unavailable selection so a program cannot fall through to a different executor"）。
     - **对 callwarden 的意义**：daemon 事件上报（agent 心跳、verdict 回调）处理 agent 抛出的任意值时需要 total 错误格式化；「能力卸载后保持 unavailable 记录、不得静默落到别的执行器」可照搬给 role fallback——角色缺失报错而非降级到别的角色执行。

109. **【需改造】step 级准入快照防陈旧**（`tools/index.ts:264-297`）
     - `resolve` 把 step 级 `when` 条件解析成冻结的 `ResolvedToolSet`；`view()` L284-296 只在「当前可见定义与注册均未变」（`current.visible.get(name) === definition && current.registrations.get(name) === view.registrations.get(name)` L289-290）时返回已准入工具——注册变化后陈旧准入自动失效（注释 L259 "Removed registrations cannot be restored by a late condition result"）。
     - **对 callwarden 的意义**：executor 拿到的工具清单（如 claim 时快照的 MCP 工具面）在执行中途因配置变更失效后，调用应显式失败而非用旧清单；改造点：callwarden 无 step 对象，落地为「报告校验执行时工具集指纹」。

110. **【需改造】策略与调度分离：三阶段管线**（`pipeline.ts:58-62, 191-234, 306-336, 356-384`）
     - `ToolExecutionPipeline` 拆为 `prepare`（快照参数+冻结+pre-execute 策略+审批+guard，L191-234）/ `dispatch`（around-wrapper 策略+工具体，L306-336）/ `complete`（post-execute+内容 finalizer+观察者通知，L356-384）；文件头注释 L59-61："Schedulers order prepare and complete calls while dispatch may overlap"——策略阶段串行保序，执行阶段可并行。
     - **对 callwarden 的意义**：治理动作（派发→执行→结算上报）同样应拆「授权/审计串行段」与「执行并行段」；callwarden task.report 的「先校验证据 hash 再落盘」即 prepare 语义。改造点：callwarden 无 waterfall 事件总线，落地为显式钩子列表。

## 二、诚实反例与名实关系记录

111. **【反例】安装回滚不覆盖 node_modules，文档如实声明**（`plugin-manager/index.ts:968-970, 1270-1276`）
     - installBundle 文档 L968-970 明写 "restores `package.json` and `pnpm-lock.yaml` as they were; downloaded files can stay"——失败回滚只恢复 manifest/lockfile，node_modules 里已解包的新包内容**不回滚**，处于半新半旧状态，依赖后续操作修正。文档没有夸大（诚实），但机制本身是不完整回滚。
     - **对 callwarden 的启示**：claim 快照/回滚设计要么完整恢复、要么像它一样在文档与结果里明示「什么没恢复」；隐含的半完成状态必须显式暴露，不能默认读者知道。

112. **【反例】无 HMR 更新时新旧版本共存运行**（`plugin-manager/index.ts:1112-1113`）
     - 无 HMR 时 installBundle 替换已存在包后直接 return（注释 L1112 "the replaced package's plugins keep running until the restart the result already reports"）——磁盘已是新包、内存还在跑旧插件，结果里只报 restart-required；若调用方忽略 restartReason，治理状态与运行态长期分叉。
     - **对 callwarden 的启示**：callwarden 的「已保存未生效」状态（配置改了但 daemon 未重载）必须带可查询的显式标记并支持超时告警，不能只靠一次性 result 字段；这与 callwarden 已有的 lifecycle_status/workflow_status 双轴设计互相印证。

113. **【正面模式】API 退场用 never 类型显式拒绝**（`tools/index.ts:101-104`）
     - 已移除的配置项声明为 `z.never().description('Removed. Mount a native or PTC tool executor instead.')`——任何传值都校验失败且错误信息指向替代方案，比静默忽略或直接删字段（用户无感知报错）都好。
     - **对 callwarden 的启示**：CLI/RPC 参数退役时可照搬「保留参数位 + 显式拒绝 + 指出迁移路径」。

## 三、三分类分布核对

- **可直接落地**：88, 89, 93, 94, 95, 96, 97, 100, 101, 102, 103, 105, 106, 107, 108（15 条）
- **需改造**：90, 91, 98, 99, 104, 109, 110（7 条）
- **不适用/反例**：92, 111, 112（3 条，其中 111/112 为诚实反例，113 为正面模式记录不计入借鉴条目）
- 合计 25 条编号（88-113），其中可操作借鉴 22 条 + 反例/模式 3 条；比预期精简：deepseek-harness 的机制密度高于 orca（orca 14 条），主要来自生命周期治理的细节设计。

## 四、取证据方式自查

- 5 个核心文件全部完整 Read（非抽查）：profile.ts 762 行、plugin-manager/index.ts 1468 行、agent-loop/index.ts 844 行、tools/index.ts 413 行、pipeline.ts 807 行。
- 所有 file:line 锚点来自本轮 Read 输出逐条摘录，未复用 step#0 的旧记录（step#0 记录用于选文件，不用于锚点引用）。
- 反例 111/112 的行为确认均基于注释与代码双源（RESTORED_FILES 常量 L100 + restoreFiles 实现 L1271-1276；无 HMR 分支 L1112-1113），非仅凭文档。
