# REQ-GATE-OBS-2A · gate-card.md（设计门禁四件套）

- feature：cli-gate-direct-tests ｜ R 阶段：R3 门禁 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 门禁判定：**四件套齐**（方案对比 3 候选、否决 2、异常矩阵 8 类、未决项三态）→ 可进 R4 建单。

## 1. 方案对比表（≥2，含失效模式）

| 维度 | **A（推荐）复用既有替身基建补直接单测** | B（CLI 子进程端到端用例） | C（补 Rust daemon claim 单测一并做） |
|---|---|---|---|
| 做法 | 在 tests/test_cli_governance_gate.py 内新增 3-4 个用例，复用 `_stub_daemon_client` 直接调 `cli_main._governance_gate` | 用 subprocess 构造 `cw.py task report / lease acquire` 全命令调用，断言退出码与 stderr 错误码 | 在 rust_ext/src/daemon 侧补 claim 指针防线单测 |
| 命中面 | 直接命中 `_governance_gate`（:16029-16085）纯函数级 | 命中全链路（argparse→gate→路由） | 命中 daemon 权威防线 |
| daemon 依赖 | 无（替身） | 无（stub 网络）但进程级开销大 | 无（Rust 单测） |
| 成本 | 最低，风格与文件既有 11 用例一致 | 高：需要身份/workspace 参数齐全的合法调用构型，脆弱 | 中：T-1796 AC-6 已覆盖 daemon claim 单测，重复 |
| 失效模式 | 若未来 gate 引入新 RPC 依赖，替身需同步（既有风险，非本单新增） | 退出码/文案漂移即碎；慢（每用例一次进程） | 范围蔓延，超出关单遗留口径 |
| 结论 | ✅ **选它**：派工口径明确「可 import 或构造 CLI 调用，不依赖 daemon 端到端」，A 最小且贴合既有测试基建 | ❌ 否决，见 §2 | ❌ 否决，见 §2 |

## 2. 被否决项及理由

- **否决 B（子进程端到端）**：关单遗留口径只要求「直接命中 gate 逻辑」；子进程方案要伪造合法 workspace/lease 参数构型，脆弱且慢，验收收益为零。**重新考虑的条件**：若未来 gate 从纯函数变为带副作用的命令编排层，则另立单做端到端防线。
- **否决 C（Rust claim 单测）**：REQ-SUPERSEDE-TERMINAL AC-6 的 daemon 权威防线单测已随 2e8d991 交付；本单范围严格限定为「CLI gate 直接单测」，跨栈会稀释纯测试单的低风险定位。**重新考虑的条件**：reviewer 在评审中发现 daemon 侧 superseded 臂同样缺测。

## 3. 异常场景矩阵（8 类逐一过）

| # | 场景 | 结论 |
|---|---|---|
| 1 | 空值 / 缺省 | role 缺省（None）+ superseded 投影 → 必须拒绝（executor 默认路径）；`blocking_reason` 缺省时 reason.detail 仍可构造（源码 :16080-16085 已兜底 `or ""`） |
| 2 | 无权限 | 纯测试单不新增任何权限面；替身只替换 daemon 客户端与本模块 get_daemon_mode，不触碰真实凭据 |
| 3 | 重复请求 | 测试幂等：同参数重复运行结果稳定，无共享状态（monkeypatch 每用例隔离） |
| 4 | 冲突 | 不改生产代码 → 与并行提交零冲突；实施 diff 限 tests/test_cli_governance_gate.py |
| 5 | 依赖失败 | supervisor 场景即 fail-open：既有 `test_gate_fails_open_on_daemon_unreachable` 保持绿即覆盖 |
| 6 | 重试 | pytest 重试语义原生支持；无 flaky 源（无睡眠、无网络） |
| 7 | 取消 / 恢复 | 无事务无写入；中断无半成品 |
| 8 | 数据边界 | task_id 仅透传给替身与断言，不做格式假设；projection dict 非 dict 分支由既有 `test_gate_tolerates_non_dict_projection` 覆盖 |

**硬约束复核**：不改 `cli/main.py` 生产代码；不修改既有 11 个用例断言语义；实施基于 HEAD 2e8d991。

## 4. 未决项清单（三态）

| 状态 | 内容 | 责任人 | 验证方式 / 推翻条件 |
|---|---|---|---|
| `confirmed` | 缺口①②③核实结论：superseded 臂 0 用例；reviewer 放行仅 daemon-down 场景、缺「先于投影查询」断言；既有回归用例齐备 | 本角色只读核实（tests/test_cli_governance_gate.py 11 test 函数逐一过） | 本文件 requirements-brief.md 核实段 + 文件行号引用 |
| `confirmed` | 纯测试补充，不改生产代码；两单（A/B）互相独立无阻塞 | 主理人派工原文 | 实施后 git diff 对账 |
| `confirmed` | 实施基线 HEAD 2e8d991，不得覆盖并行提交 | 主理人派工原文 | 实施前 `git rev-parse HEAD` 对账 |
| `assumption` | ②的「先于投影查询」可用替身哨兵（call 即置位）证明；若 gate 内部实现变化导致哨兵方案失效，改用 monkeypatch 计数断言 | 蓝图远 | 实施者实现时验证；推翻条件：stub 注入点不可达 |
| `open-01` | 全量 pytest 回归是否有已知无关失败基线（若 tests/ 有历史红用例，须先与主理人对账基线再判绿） | Tester | 实施时先跑一次全量记录基线；不阻塞建单 |

## 5. 确认摘要

- 卡片数：1（纯 test 叶子卡）
- 方案对比：3 候选，否决 2
- 风险 top3：① 全量回归基线未对账（open-01）；② 既有测试文件被并行修改导致 diff 冲突（git status 当前显示 tests/ 干净，风险低）；③ 哨兵断言方式待实施验证（assumption）
- scope 快照：must 4 条（AC-1..AC-4）；deferred：端到端防线（B）、Rust 侧补测（C），均否决
