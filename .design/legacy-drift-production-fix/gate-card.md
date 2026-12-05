# REQ-PYTEST-BASELINE · gate-card.md（legacy-drift-production-fix）

- feature：legacy-drift-production-fix ｜ R 阶段：R3 设计门禁 ｜ 生成时间：2026-12-02 13:05 +0800 ｜ 依据 HEAD：`f17c6286ed5138a21d47cc5689376d5e044a40b2`

## 门禁四件套

### 1. 方案对比（≥2，含优缺点与失效模式）

**GAP #1（cli 纯净度违例）**
| 方案 | 优点 | 缺点 | 失效模式 |
|---|---|---|---|
| a) 门禁加 sanctioned 窗口 | 改动最小（+1 行白名单） | 为非权威旁路记录削弱门禁，违背「只减不加」；先例滑坡：后续新增 sqlite 用途均可援引 | 门禁逐步空心化，第三方会话再次注入 sqlite3 时无守卫 |
| b) journal 改 daemon RPC 写 | 权威单轨（ADR-002），彻底归位 | daemon 新增写端点 + 并发语义迁移，改动面大 | daemon 端点缺陷反噬 journal 可见性；超本单范围 |
| b') 持久层搬出 cli/（主选） | 门禁即时恢复；行为零变化；权威审计链零接触 | 写路径仍在客户端进程（非权威性不变——本就是非权威记录） | 搬移目标若仍在扫描面内则门禁仍红（open-01 实跑验证兜底） |

**GAP #2（facade 缺失）**
| 方案 | 优点 | 缺点 | 失效模式 |
|---|---|---|---|
| a) 补 python facade + 矩阵登记 + --emit-json 重生成（主选） | 沿 audit_verify_chain 同族模板；disk==build_matrix 幂等判据可机验 | 无实质缺点 | rust 侧 route_matrix.rs 行与 python 提取漂移（以 --emit-json 重生成收敛） |
| b) 从 rust route_matrix.rs 摘除该工具登记 | 一行删除即绿 | 回退已迁移读面，与 T-1795584884815-7777ebbc 交付意图相悖 | 功能面萎缩， revisit 成本更高 |

**GAP #3（i18n 回潮）**
| 方案 | 优点 | 缺点 | 失效模式 |
|---|---|---|---|
| a) t() 化 + 双 catalog 补 key + 撤豁免（主选） | 门禁恢复；双语一致 | 需选定 key 名（mcp.messages 命名空间内） | key 漏 en_US 侧致运行时 fallback 缺 key |
| b) 永久保留 baseline_exempt #7 | 零改动 | 生产面中文硬编码常态化，违背 i18n 立法 | 回潮面扩大 |

### 2. 被否决方案及理由

- GAP #1 方案 a：否决——为旁路可见性记录削弱硬立法，违背「只减不加」，先例滑坡风险。
- GAP #1 方案 b：不在本单否决而是**降级为后续演进 open 项**（assumption-01）——正确终态但超最小修复范围。
- GAP #2 方案 b：否决——摘除登记等于回退已交付读面，与第三方单交付意图相悖。
- GAP #3 方案 b：否决——豁免是挂账不是修复，本单的立项理由即撤销挂账。

### 3. 异常场景矩阵（8 类）

| # | 场景 | 处置 |
|---|---|---|
| 1 | journal 搬移后 check_client_purity 仍红 | 停手上报主理人（不得改门禁脚本，除非主理人授权修订） |
| 2 | facade 补齐后 mirror⊆M 仍红（rust 行元数据与 python 提取不一致） | 用 --emit-json 重生成对齐；若 rust 行本身元数据错，停手上报（rust 零改动约束） |
| 3 | i18n 双 catalog 只补一侧 | 门禁测试应红；补齐另一侧，不得再走豁免 |
| 4 | step#0/#1/#2 实施时 HEAD 已前移，锚点行号漂移 | 以符号名定位（import sqlite3 / query_write_audit_events / daemon_http_autostart_failed error 实参），漂移不改范围 |
| 5 | 并行单在改同文件（tools_task.py / mcp_server.py） | 开工核对 task list 在途单与 git log 近邻提交；发现交叉停手上报 |
| 6 | 权威审计链行为受 GAP #2 修复影响 | 只读面新增不改写链路；若发现写路径触及，停手上报 |
| 7 | 撤豁免后 baseline_exempt collect-only 与 exemptions.md 不一致 | 以清单与 marker 双侧同步修订为准（本单仅删 #7 与对应参数化） |
| 8 | pytest 全量存在与本单无关的第三方红 | 收口 step 只对本单涉及测试与门禁判绿负责，无关红项登记不处置 |

### 4. 未决项三态

- confirmed：三项缺陷锚点（已在 HEAD f17c628 源码核验，见 requirements-brief.md §2）；单执行单 4 step；b' 为主选修法。
- assumption：assumption-01（daemon RPC 写为后续演进，留 parking lot）。
- open：open-01（b' 搬移目标须实跑门禁验证，阻塞 step#0）；open-02（test_cli_journal 适配面，阻塞 step#0）。

## 范围冻结

- **允许**：cli/journal.py 及搬移产生的持久层新模块、scripts/check_client_purity.py **不改**（本单不改门禁脚本）；server/tools/tools_task.py、scripts/gen_route_matrix.py、deliverables/software-company/tool_migration_matrix.json（--emit-json 产物）、server/mcp_server.py、i18n/zh_CN.json、i18n/en_US.json、tests/test_cli_journal.py、tests/test_mcp_i18n_messages.py、.design/pytest-baseline-reconciliation/exemptions.md、.design/legacy-drift-production-fix/**。
- **排除**：rust_ext/** 零改动；db/db_audit_chain.py 及权威审计链零改动；tests/test_route_matrix_generation.py、tests/convergence/test_m1_route_matrix.py、tests/convergence/test_m2_client_purity.py 断言本体不改（应自然转绿）。
- 回滚：全部为单文件级 git revert 可回退；envelope 见 contract-r1-envelope.json。
- 后续 owner：收口后主理人复盘 GAP #1 是否升级方案 b（daemon RPC 写）。
