# ADR-005: repo / snapshot / blob / workspace / project 图谱模型

> 任务：T-1796109168740-d49b904c Step #10（tasks.md 1.11）
> 状态：已决策（D-S2）
> 日期：2026-12-01
> 来源：`.kiro/specs/architecture-adr-convergence/design.md` §2 ADR-005（需求 ADR-003）

## 背景

- 用户场景：固件等产品由多个仓库组成，需要跨仓库调用关系；同一 repo 的不同分支可能是不同产品；一人可能对每个分支开一个本地工作区；主仓库与 worktree 必须共享数据，不能因为 checkout 不同而复制。
- 现状以「路径」为 workspace 身份：路径写法不同即新身份（M-07 中一个 root 11 行）；嵌套目录各自登记（`rust_ext`、`rust_ext/src/daemon`）；测试目录登记进生产库（M-07、M-08）。
- 已有的 `file_contents` / `symbol_contents` 按内容哈希去重，CAS 按 `cas_key` 缓存解析结果（F-07），说明「按内容解析一次」的方向已经存在，只是 `symbols` 与 `calls` 仍挂在 `file_instances`（workspace + 路径）上，导致同一内容在每个 checkout 下各存一份符号行。

## 决策

采用五个实体：

| 实体 | 身份 | 拥有的数据 | 是否可再生 |
| --- | --- | --- | --- |
| repo | `realpath(git common dir)` 规范化后的路径；非 git 目录为 `plain` 类型，身份为规范化 root | 无图谱数据，只是分组键 | 身份记录不可再生（在治理库） |
| snapshot | `(repo_id, commit_sha, tree_sha)`；工作区未提交改动表现为 overlay | 路径 → blob 的清单 | 可再生 |
| blob | 规范化内容的 SHA-256 + 语言 | 解析结果：本地符号、原始调用、import | 可再生 |
| workspace | 本地检出路径（规范化 realpath） | 不拥有图谱数据，只指向 `repo + 基准 snapshot + overlay` | 身份记录不可再生（在治理库） |
| project | 用户命名的 repo 集合（可选） | 跨 repo 的调用解析范围 | 定义不可再生（在治理库），解析结果可再生 |

规则：

1. 主仓库与它的所有 worktree 属于同一个 repo（git common dir 相同），各自是一个 workspace。
2. 未改动的文件在所有分支、所有 worktree 中指向同一个 blob，只解析一次，符号共享。
3. 调用边的解析范围是「snapshot」或「project 的一组 snapshot」，不是 workspace。
4. 嵌套：一个目录如果属于某个已登记 repo 的工作树内部（且不是独立 git 仓库或子模块），不能登记为新 repo；登记请求被解析为对父 repo 的**作用域视图**（scope filter），不产生新数据（§6.3）。
5. 测试不得写入生产数据根，daemon 在启动和注册两个点上强制执行（§6.4）。

## 被否决方案

| 方案 | 否决理由 |
| --- | --- |
| 按 workspace 分库 | 用户否决：跨仓库调用需要同一图谱；worktree 与主仓会重复存储。 |
| 以 git remote URL 作为 repo 身份 | daemon 现行 `compute_workspace_instance_id` 采用 remote 优先（REQ-01 方案 A）。用于**治理绑定**时它有价值（同一远端的多个 clone 共享任务）；但作为**图谱分组键**有两个问题：无 remote 的本地仓库无法识别；fork 与上游、同一远端的两个独立 clone 被强行合并，而它们的对象库与分支状态互不相关。图谱侧用 git common dir，remote 作为 repo 的属性（`origin_key`）保留，用于把多个 clone 归到同一 project 或供治理侧查询。两种身份并存的映射见 §5.2。 |
| 以 git blob OID 作为 blob 身份 | git OID 是对象库内容的 SHA-1，工作区文件经过 autocrlf、filter、未暂存修改后与 OID 不一致，且 SHA-1 与仓库哈希算法（sha1/sha256）绑定。采用自己的规范化内容 SHA-256 作为身份，git OID 只作为「免读文件」的查找缓存（§6.2）。 |

## 后果

- 正面：数据量与「不同内容的文件数」成正比，而不是与「checkout 数 × 文件数」成正比；worktree、分支切换几乎不产生新解析；跨仓库解析有明确的范围对象。
- 负面：符号的模块路径与文件路径相关，必须在视图层由「路径 + blob 内本地限定名」派生，不能存进 blob（§6.2 规则 B3）；查询需要先确定 snapshot 再查符号，多一层间接。
- 迁移：现有 `symbols`/`calls` 不逐行迁移，图谱在新模型下重新索引；只有不可从源码再生的派生数据（§4.1 的 H 层）按内容键迁移。

## 实施映射

- 阶段 3（tasks.md 12–18）：`graph.db` schema 与 blob 层、snapshot 与 overlay、workspace/project 接入、跨仓库调用解析、H 层迁移与重新索引、RPC/CLI/MCP 适配。
- 阶段 0 的 workspace 分布表（`diagnostics::workspace_distribution`）已按 §3.3 的八类分类度量现状越界收录率，作为本 ADR 迁移前的基线证据。
