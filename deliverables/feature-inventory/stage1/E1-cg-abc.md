# Stage1 提取：E1-cg-abc

处理文件数：19

> 范围说明：按 `cg-a*.md` / `cg-b*.md` / `cg-c*.md` 三个模式枚举，实际命中 19 个（cg-a 2、cg-b 14、cg-c 3），少于预期约 25。目录中不存在 cg-a1/cg-a3/cg-c1/cg-c2 连字符文件；另有 `cgc1-*`/`cgc2-*`（无连字符拼写，共 9 个）不在本批模式内，需上游确认是否属本批任务命名范围。状态判定仅依据证据文档内部标记与结论性陈述（implementation-status.md 中无本批 CG 卡相关记录）。

## 已处理文件

- .design/architecture-adr-convergence/evidence/cg-a0-view-api-evidence.md
- .design/architecture-adr-convergence/evidence/cg-a2-exclusion.md
- .design/architecture-adr-convergence/evidence/cg-b0-precheck.md
- .design/architecture-adr-convergence/evidence/cg-b0-build.md
- .design/architecture-adr-convergence/evidence/cg-b0-verify.md
- .design/architecture-adr-convergence/evidence/cg-b0-checkpoint.md
- .design/architecture-adr-convergence/evidence/cg-b1-precheck.md
- .design/architecture-adr-convergence/evidence/cg-b1-parity.md
- .design/architecture-adr-convergence/evidence/cg-b2-precheck.md
- .design/architecture-adr-convergence/evidence/cg-b2-test.md
- .design/architecture-adr-convergence/evidence/cg-b2-audit.md
- .design/architecture-adr-convergence/evidence/cg-b2-evidence-manifest.md
- .design/architecture-adr-convergence/evidence/cg-b3-precheck.md
- .design/architecture-adr-convergence/evidence/cg-b3-test.md
- .design/architecture-adr-convergence/evidence/cg-b3-audit.md
- .design/architecture-adr-convergence/evidence/cg-b3-evidence-manifest.md
- .design/architecture-adr-convergence/evidence/cg-c3-precheck.md
- .design/architecture-adr-convergence/evidence/cg-c3-test.md
- .design/architecture-adr-convergence/evidence/cg-c3-audit.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| CG-A0 K-native 只读视图 API `view_files()`（path_id → blob_id → parse_id，base snapshot ⊕ overlay） | 已实现 | .design/architecture-adr-convergence/evidence/cg-a0-view-api-evidence.md | 提交 b2d704b（2026-12-04）；5 个单测 + graph_store 91 个单测全过；fail-closed 失败语义（snapshot 不存在/scope 非法/反查缺失不静默） |
| K 层未解析调用读路径 `view_api::raw_calls(path)` | 已实现 | .design/architecture-adr-convergence/evidence/cg-a2-exclusion.md | 随提交 40cae55（EPIC sub-1）落地，含 5 个单测；保留供后续 E 组 RPC 接线复用 |
| `query.raw_calls` 公开 RPC 契约（CG-A2 原方案） | 废弃 | .design/architecture-adr-convergence/evidence/cg-a2-exclusion.md | 用户 2026-12-09 决策「从 D1 对拍矩阵剔除」（G-D1-6 标记已剔除）；保留 3 个复开条件（新建 CG-A2-RPC 卡）；B1 对拍曾预期「真实调用数据待 A2 RPC 接线」，剔除后该预期转由 G-D1-3 重索引承接 |
| `file_instance_map` 映射表库能力（DDL + 幂等回填 + 100% 不变量 fail-closed 校验，CG-B0/G1） | 已实现 | .design/architecture-adr-convergence/evidence/cg-b0-build.md；.design/architecture-adr-convergence/evidence/cg-b0-verify.md | 7 个单测全绿（TEST PASS）；AUDIT PASS（4/4 steps done）；DDL 与 cutover-plan §9 决策 1 逐字一致；不扩 file_versions schema |
| `file_instance_map` 生产建表与数据回填执行 | 未开发 | .design/architecture-adr-convergence/evidence/cg-b0-checkpoint.md；.design/architecture-adr-convergence/evidence/cg-b3-precheck.md | 运行态操作移交 G-D1-3 全量重索引卡（daemon 重启仅自动建表）；cg-b3-precheck 实测本机 graph.db 尚无该表（G-B3-5） |
| `query.symbol`（cw symbol）切 K 层（symbol_detail + legacy QN 派生） | 已实现 | .design/architecture-adr-convergence/evidence/cg-b1-precheck.md；.design/architecture-adr-convergence/evidence/cg-b1-parity.md | 92 单测通过；21091 个 common QN 上 name/kind/module_path/file_path 零差异，行号类差异定量归因快照版本偏差；生产默认仍走 legacy（灰度开关 CW_CODEGRAPH_SOURCE 未开） |
| `query.callers`（cw callers）切 K 层（symbol_callers） | 已实现 | .design/architecture-adr-convergence/evidence/cg-b1-precheck.md；.design/architecture-adr-convergence/evidence/cg-b1-parity.md | 切面+单测已落地；生产 K 层 resolved_edges=0 ⇒ Ok(None) 回退 legacy（服务连续），生产生效待 G-D1-3 补数据 |
| `query.impact`（cw impact）切 K 层（BFS + legacy 身份映射） | 已实现 | .design/architecture-adr-convergence/evidence/cg-b2-precheck.md；.design/architecture-adr-convergence/evidence/cg-b2-test.md | 合成夹具逐字段对齐（7 单测）；生产 K 无边时回落 legacy，切换风险 0；temp copy 物化边后的全量 RPC 对拍未执行（归 G-D1-3） |
| `query.tests`（cw tests 三 mode）切 K 层 | 已实现 | .design/architecture-adr-convergence/evidence/cg-b2-precheck.md；.design/architecture-adr-convergence/evidence/cg-b2-test.md | 两边恒空等价（K test_runs=0、test_case_relations 表不存在）；空表读单测通过；K 层关系表建表归后续 schema 卡 |
| `query.evolution --defects` / `query.churn` 切 K 层 | 已实现 | .design/architecture-adr-convergence/evidence/cg-b2-precheck.md；.design/architecture-adr-convergence/evidence/cg-b2-test.md | defect_correlation/churn 视图+切面落地；K 无版本行回落 legacy；churn 仅复刻 legacy fallback 语义（git_file_changes 首分支不可复刻，已披露） |
| B3 五族查询（top_callers/call_heatmap/orphan_symbols/deepest_functions/comment_coverage）切 K 层（fail-closed 回落） | 已实现 | .design/architecture-adr-convergence/evidence/cg-b3-precheck.md；.design/architecture-adr-convergence/evidence/cg-b3-test.md | 105 单测通过（新增 6 例）；生产探针五族全部回落 ⇒ 构造性对拍差异 0；5 个命令未登记 GRAPH_CAPABLE_COMMANDS，生产默认 legacy |
| comment-coverage K 原生口径（解析期注释列） | 未开发 | .design/architecture-adr-convergence/evidence/cg-b3-precheck.md；.design/architecture-adr-convergence/evidence/cg-b3-test.md | G-B3-3：K 无 has_comment/comment_content 列，恒 Ok(None) 回落；归 CG-C3/schema 扩展另卡 |
| `resolved_edges`/`resolution_scopes` 物化与 `blob_symbols.depth` 计算（B1/B2/B3 K 层生产生效前置） | 未开发 | .design/architecture-adr-convergence/evidence/cg-b1-parity.md；.design/architecture-adr-convergence/evidence/cg-b2-test.md；.design/architecture-adr-convergence/evidence/cg-b3-precheck.md | G-B3-1/G-B3-2，归 G-D1-3 全量重索引卡；查询路径内 lazy 物化违反「读不锁」原则 |
| CG-C3 符号身份契约（symbol_id==symbol_hash + locator、1 版本 deprecation、locator 反查） | 已实现 | .design/architecture-adr-convergence/evidence/cg-c3-precheck.md；.design/architecture-adr-convergence/evidence/cg-c3-test.md | 111 单测通过（新增 6 例）；决策 4 四条全落地（AUDIT 确认）；`docs/design/abi-error-code-contract.md` §2.6 同步 |
| 生产态 K 载荷实机观测（CW_CODEGRAPH_SOURCE=graph） | 未开发 | .design/architecture-adr-convergence/evidence/cg-c3-test.md；.design/architecture-adr-convergence/evidence/cg-c3-audit.md | 需重启 daemon 注入环境变量，超出只读探针边界；归灰度切流任务（C/D 组） |
| legacy-only 3 处 int `symbol_id` 站点改造（clone_group_detail / semgrep findings / edit.propose 回显） | 未开发 | .design/architecture-adr-convergence/evidence/cg-c3-precheck.md；.design/architecture-adr-convergence/evidence/cg-c3-audit.md | 登记 legacy ABI 后续卡（改值会破坏 legacy 对拍与既有 ABI） |
| `view_api.rs` 单文件拆分（超行数门禁） | 未开发 | .design/architecture-adr-convergence/evidence/cg-b2-audit.md | 拆分方案已冻结（view_impact/view_evolution/view_tests），提交后续卡执行（2513 行 > 800 行软阈值） |
| B 组切面生产灰度放量（GRAPH_CAPABLE_COMMANDS 登记 + CW_CODEGRAPH_SOURCE 切换） | 未开发 | .design/architecture-adr-convergence/evidence/cg-b1-parity.md；.design/architecture-adr-convergence/evidence/cg-b3-audit.md；.design/architecture-adr-convergence/evidence/cg-c3-test.md | 各卡均为代码落地+回落验证，生产默认 legacy（门控恒 false）；灰度放量归后续灰度卡统一登记 |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/cg-b0-precheck.md | B0 precheck：设计基线核对 + 现状 0 落地确认，PRECHECK PASS 进入 implement |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/cg-b2-evidence-manifest.md | B2 证据清单：4 证据文件 + 4 探针脚本 sha256、门禁结果与 reviewer 复核要点（a-i）披露 |
| （执行/验证记录，无独立功能点） | - | .design/architecture-adr-convergence/evidence/cg-b3-evidence-manifest.md | B3 证据清单：7 文件 sha256、交付摘要与复现命令（105 passed / 探针 verdict=PASS） |
