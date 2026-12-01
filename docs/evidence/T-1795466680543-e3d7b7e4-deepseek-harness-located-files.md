# 证据 T-1795466680543-e3d7b7e4 · 步骤 S-1795466680546-e403884c：deepseek-harness 关键实现文件定位

- 任务：T-1795466680543-e3d7b7e4「深读 deepseek-harness：everything-is-a-plugin 插件治理实现」
- 步骤：S-1795466680546-e403884c（step_index 0，action=定位关键实现文件（3-5 个））
- 认领身份：agent_id=deepseek-executor-r1，role=executor，session=sess-deepseek-exec-r1-202612012133（lease L-d95990c6723c5583，fencing_counter=1）
- 分析对象：`c:/git_work/callwarden/testcode/deepseek-harness`，HEAD `4b399c39a6d1479cd84ca591b4d7c88e24d38a96`（"Merge pull request #8961 from deepseek-harness/worktree-release-dsh-0.2.3-alpha.2"），相关包版本均 `0.2.3-alpha.2`
- 取证方式：源码 Read + Grep 逐字核验（deepseek-harness 在分析报告里属「架构与文档级」，本轮深读为源码级定位；所有行锚点均已用 Read/Grep 在本轮实际核对，未依赖目录名/README 猜测）

## 一、候选方向 → 文件映射（步骤检查项 1）

| 候选方向（任务卡给定） | 命中文件 | 证据形态 |
|---|---|---|
| 插件注册/发现/生命周期 | `packages/boot/app-boot/src/profile.ts`（profile 发现/初始化/patch 分层合成，bundlePatchFiles L54 / initProfile L198 / ProfileRuntimeResolution L432）、`packages/boot/plugin-manager/src/index.ts`（运行期插件管理器，PluginManager L325 / listBundles L506 / installBundle L977 / removeBundle L1156 / setPluginEnabled L937） | 已 Read/Grep 核验行锚点 |
| harness core 调度 | `packages/core/agent-loop/src/index.ts`（agent-loop 工厂插件：agent 创建/注册/有序拆除，FactoryOwnership L54） | 已 Read/Grep 核验行锚点 |
| 工具注入 | `packages/core/tools/src/index.ts`（ctx.tools 注册表：register/restrict/view/resolve/setExecutor，ToolsService L99）、`packages/core/tools/src/pipeline.ts`（共享工具执行管线：策略/审批/取消/结果落地） | 已 Read/Grep 核验行锚点 |

## 二、选定的 5 个核心实现文件（步骤检查项 2）

1. **`packages/boot/app-boot/src/profile.ts`（762 行）— profile 发现与插件树分层合成的启动侧机制**。文件头注释（L1-13）明确：profile 是 `$DSH_HOME/profiles/<name>` 下的目录，持有 `package.json`（manifest `dsh.profile` 带有序 `bundles` 列表）与 `cordis.patch.yml`（用户自己的 patch 层）；bundle 是 manifest 声明 `"dsh": { "bundle": { "patch": ... } }` 的 npm 包；树的合成方式是「按 `dsh.profile.bundles` 顺序把每个 bundle 的 patch 应用到空 entry 列表上，再应用 profile 自身 patch，最后是 launcher 层（`--patch` 文件与 flag 派生 patch）」。`bundlePatchFiles` L54-67 校验 patch 声明（字符串或字符串数组，否则抛错）；`resolveProfileDir` L165 解析 profile 目录；`initProfile` L198 初始化；`ProfileRuntimeResolution` L432 实现双锚点模块解析（bundle 名先从 dsh 安装解析、再从 profile 目录解析）。这是「插件发现」的启动侧实现：声明式、有序、可 patch 覆盖。

2. **`packages/boot/plugin-manager/src/index.ts`（1468 行）— 运行期插件生命周期管理器**。`PluginManager` 类 L325 继承 `TypertRemoteService`（RPC 服务化）。核心操作：`listBundles()` L506（列出当前 profile 的 bundles，含 display meta、update 可行性、availability）；`setPluginEnabled(id, enabled)` L937（改 profile 的 `cordis.patch.yml` 中 `disabled` 覆盖，或无匹配时追加——README 称「只记录偏离」）；`installBundle(spec, options)` L977（安装外部 bundle 并启用，带 `RESTORED_FILES = ['package.json', 'pnpm-lock.yaml']` L99 的失败回滚清单）；`removeBundle(name)` L1156；`updateBundle(name, version, options)` L746（先检查后移除再安装，失败时 `restore` 重装旧版，L804 restore 分支）。安装前有 `inspect`、平台检查 `assertBundlePlatform`、兼容性检查 `evaluatePluginCompatibility`（均自 `@deepseek-ai/dsh-app-boot` 导入，L20-27）。这是「插件生命周期」的运行期实现：安装/移除/更新/启停全部走 profile 文件而非内存注册表，且每步带失败恢复。

3. **`packages/core/agent-loop/src/index.ts`（844 行）— harness core 调度的 agent 生命周期工厂**。文件头注释（L1-6）：「Concrete agent-loop plugin: creates scoped ReactLoopAgents, publishes them through the agent/session registries, and owns their ordered teardown」。`FactoryOwnership` L54-109 是工厂级所有权：`accepting` 标志 + `teardown` AbortController L56-58，`track()` L73 登记每个 live agent 的共享拆除，`trackStartup()` L79 收纳先于 agent 存在的 config 启动任务，`dispose()` L95-108 先 `accepting=false`、`teardown.abort`、`inactive.resolve()`，再 `Promise.allSettled([...liveAgents 拆除, ...startupTasks])` 并聚合失败抛出（`throwCollectedFailures` L48-51）。`INACTIVE_STATES` L41-45 定义不能拥有新生命周期的 fiber 状态（UNLOADING/DISPOSED/FAILED）。`raceAbort` L112 / `raceAbortCall` L128 处理创建过程中的取消与「取消后才到达的值」释放（L142-147 releaseAbandoned）。这是 core 调度的入口：所有 agent 生命周期都被工厂所有权追踪，拆除有序且失败聚合不静默。

4. **`packages/core/tools/src/index.ts`（413 行）— 工具注入的注册表与作用域分派**。`ToolsService` L99 继承 Cordis `Service`，`static inject = ['systemPrompt']` L100（服务依赖声明即插件组合的体现）。核心：`register(definition, options)` L128-153（校验 output 声明 L131-135、timeoutMs L137-141、保留名 `run_code` L145-147，然后 `this.layers.effect(...)` L148-152 返回精确 disposer）；`restrict(filter)` L162-189（只允许 scoped 上下文调用——L164-166 全局 restrict 直接抛错并给出替代方案「deny the tool for the intended agent instead」；空 filter 拒绝 L169-171；未知名拒绝 L180-183）；私有 `view(scope)` L199-227 沿 scope 链合并继承层、每层 `admits(name)` L79-85 过滤 allow/deny 限制、自身层注册豁免于限制（L219-225）；`resolve(context)` L264-297 把 step 级工具准入（`when` 条件）解析成冻结的 `ResolvedToolSet`，`view()` L284-296 只在「当前可见定义与注册均未变」时返回已准入工具（L288-294，防注册变化后陈旧准入）；`setExecutor(executor)` L326-351 用 Cordis generator effect 注册 executor 并挂 system-prompt section，卸载时 L346-349 置空但保留 record（「Keep an unavailable selection so a program cannot fall through to a different executor」）；`selectExecutor(scope)` L358-368 沿 scope 链取最近 provider 否则用部署默认；`guard(guard)` L385-387 与 `checkGuards(exec)` L394-402 实现全局+继承 guard 链。工具注入 = 注册即可见（README：「Registering a tool is enough to make it visible — the registry feeds its schemas into the system-prompt assembly automatically」，构造器 L113-117 挂接 `ctx.systemPrompt.tools(...)`）。

5. **`packages/core/tools/src/pipeline.ts`（807 行）— 工具执行前的共享守护管线**。文件头（L1）：「Shared tool invocation policy, cancellation, and result settlement」。`ToolExecutionSource` L13-25 定义 executor 自有的 lookup/reject 钩子（在可扩展执行策略之前应用）；`ScheduledToolPreparation` L27-30 区分 `dispatch` / `post-result` / `final-result`（post-result 接收 post-execute，final-result 绕过）；`ToolAskResolution` L44-46 把审批决定与「审批通道报告的取消」分开；`ToolCancellationState` L49-52 与 `FusedToolSignal` L55-58 处理调用者取消与 dispatch 作用域的融合信号。该文件被 batch 与 program 两类调度器共享（注释 L60-62「Shared invocation stages for batch and program schedulers. Schedulers order prepare and complete calls while dispatch may overlap」），即「策略（pre/post 钩子、审批、guard）与调度（串行/并行/嵌套）分离」的机制实现。

### 辅助读取（不计入 5 个核心文件）

- `packages/core/scope/src/store.ts`（267 行）：`ScopedLayers`/`NamedEntries`/`AnonymousEntries` 的共享插入有序存储与 effect 所有权（`NamedEntries` L23 起，每个成功插入返回幂等 undo）。tools 注册表直接构建其上（tools/src/index.ts L4 导入），是「按 agent 隔离注入」的地基。
- `packages/core/agent-loop/src/agent.ts`（735 行）：`ReactLoopAgent` 具体实现（loop 主循环本体），属 core 调度的执行侧，本轮作辅读。
- `packages/boot/app-boot/src/index.ts`（1335 行）：启动胶水（.env 加载、Loader 守卫、cordis.yml 驱动），与 profile.ts 配合，本轮作辅读。

### 负向选择（为什么不选）

- `packages/client/*`、`packages/web/*`：UI 层，非机制实现。
- `packages/core/tools/src/json-schema.ts`（656 行）/`schema.ts`（646 行）：JSON Schema 校验与投影，纯校验逻辑，与插件治理主链关联弱。
- `packages/experimental/*`、`packages/bundle/*` 的具体 bundle 声明：配置/实验性内容，非核心机制。
- 大量 `tests/`：测试件，非实现文件。
- `python/sdk/`：Python SDK 客户端（`api.py`/`client.py`），是 harness 的消费方而非 harness 本体；其插件管理仅通过 `dsh plugin` CLI 间接实现。

## 三、工具/CLI 往返证据（daemon round-trip）

- **daemon RPC 往返（成功，本轮实测）**：
  - `task.assignment-status T-1795466680543-e3d7b7e4` → 旧 assignment A-3cdb1ad8deb9293cb2112480（holder sess-6aff54f23913，2026-11-24 07:19:25 后无心跳）；`task next-action` 判定 READY/CLAIM，`task next` 以新身份成功认领 step S-1795466680546-e403884c。
  - `agent.register` → `{"status":"registered","agent_id":"deepseek-executor-r1","agent_instance_id":"deepseek-executor-r1-inst","model_id":"hunyuan-hy","session_id":"sess-deepseek-exec-r1-202612012133","role":"executor"}`。
  - `lease.acquire` → `{"lease_id":"L-d95990c6723c5583","token":"a4d383cf...","fencing_counter":1,"ttl_seconds":3600}`。
- **源码工具链（本轮实测）**：`git -C testcode/deepseek-harness rev-parse HEAD` → `4b399c39a6d1479cd84ca591b4d7c88e24d38a96`；`wc -l` 核对 5 个核心文件行数（762/1468/413/807/844，合计 4294 行）与结论一致；`grep -n` 复核关键锚点（PluginManager L325、listBundles L506、installBundle L977、removeBundle L1156、setPluginEnabled L937、ToolsService L99、register L128、restrict L162、view L199、resolve L264、setExecutor L326、selectExecutor L358、FactoryOwnership L54、dispose L95、bundlePatchFiles L54、initProfile L198、ProfileRuntimeResolution L432）全部命中。

## 四、后续步骤实施计划

1. 逐个深读 5 个核心文件，按「可直接落地 / 需改造 / 不适用」三分类提取借鉴点，每条带 `file:line` 证据；重点对齐 deepseek-harness 三大方向：everything-is-a-plugin 的插件注册/发现/生命周期（profile 分层合成 + 运行期管理器 + 失败回滚）、harness core 调度（agent-loop 工厂所有权 + 有序拆除 + 取消传播）、工具注入（作用域注册表 + 遮蔽/限制 + step 级准入 + 守护管线）。
2. 回填 `docs/reports/testcode-11-repo-analysis-2026-11-23.md`：分析深度分级表把 deepseek-harness 从「架构与文档级」升到「实现级」；「二·补」段收录可借鉴点（编号接续现有条目）；第四节定位更新（补深读要点）。
3. 负向验证：抽查每条引用在源码中逐字核对（防 file:line 漂移类缺陷）；确认无「未读文件下结论」；诚实标注未实现/名实不符的反例（如文档宣称但代码未落地之处）；自检三分类覆盖。
4. 每步完成后 `task.report`（带 evidence 三元组）+ git commit；全部完成后 handoff 到 reviewer。

## 五、本轮环境记录

- deepseek-harness 源目录为只读分析对象，本轮未修改其中任何文件；交付物仅写入 callwarden 仓库 `docs/evidence/`（后续步骤再写 `docs/reports/`）。
- 行锚点全部来自本轮对源目录的实际 Read/Grep 输出。
