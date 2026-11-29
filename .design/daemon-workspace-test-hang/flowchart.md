# 流程图（R1，含异常分支）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R1
- **生成时间**: 2026-11-29 21:22 +0800
- **依据 HEAD**: `e0c1ff3`
- **追溯唯一落点**: [`task-map.md`](./task-map.md)
- **异常分支**：图中所有 `✗` 边；正文 §2 给每条异常边的编号，与 `design-gate.md` §2 的 E1–E9 一一对应。

---

## 1. 主流程（含异常分支）

```mermaid
flowchart TD
    S([开工]) --> B0["E5 纪律：git rev-parse HEAD<br/>pin baseline，独立 worktree / 树外 CARGO_TARGET_DIR"]
    B0 --> B1{"git status 是否夹带<br/>非本卡源码改动?"}
    B1 -->|是 ✗ E5| B1A["停步：报告主理人<br/>不得 stash / 不得 add ."]
    B1 -->|否| S0

    subgraph step0["step#0  audit  定因"]
        S0["C1 三锚点插桩<br/>env 开关，热路径无锁"] --> V1{"AC-0-5<br/>开/关插桩墙钟差 ≤10%?"}
        V1 -->|否 ✗ E1| V1A["判插桩设计失败<br/>改 thread-local + AtomicU64<br/>禁 println 热路径 → 重做"]
        V1A --> V1
        V1 -->|是| S1["AC-0-3 fresh baseline<br/>模块级 + 全量"]
        S1 --> S2["AC-0-4 缩放实验<br/>同 16 测试子集 × 1thr / 16thr"]
        S2 --> V2{"R 是否明确落到<br/>三模型之一?"}
        V2 -->|否 ✗ U-01| V2A["每组跑 2 次取中位数<br/>列原始值，禁事后拟合"]
        V2A --> S2
        V2 -->|是| S3["反事实实验<br/>临时目录移出实时扫描<br/>（只测不修）"]
        S3 --> V3{"无权限/不可执行?"}
        V3 -->|是 ✗ E2| V3A["记 N/A + 原因<br/>H1 转 open"]
        V3 -->|否| S4
        V3A --> S4["C2 归因表：四类份额"]
        S4 --> V4{"份额合计 ≥80%?"}
        V4 -->|否 ✗ C2| V4A["扩类目重跑<br/>或明示不可分并获得 reviewer 认可"]
        V4A --> S4
        V4 -->|是| V5{"最大项份额 ≥60%?"}
        V5 -->|否 ✗ C2/AC-0-2| V5A["判 FAIL → N6 自动切换：<br/>step#1 不得开工<br/>回 planner 拆卡"]
        V5 -->|是| V6{"主因锚点在<br/>workspace.rs 内?"}
        V6 -->|否 ✗ E7| V6A["停步回 planner 扩 scope<br/>保留归因证据 + 旧合同"]
        V6 -->|是| F1([step#0 完成<br/>主因 = Hx])
    end

    F1 --> subgraph_step1

    subgraph step1["step#1  fix  最小修复"]
        subgraph_step1["按 C3 锚点集合<br/>只动主因那一个锚点"]
        --> V7{"改动触及断言 / 测试语义?"}
        V7 -->|是 ✗ E9| V7A["判 FAIL 退回<br/>护栏测试只能 planner 改"]
        V7 -->|否| V8{"需要新增 crate 依赖<br/>或改 Cargo.toml?"}
        V8 -->|是 ✗ E7| V8A["停步回 planner"]
        V8 -->|否| V9{"主因是 H3 且用结果缓存?"}
        V9 -->|是| V9A["缓存键必须是进程令牌身份<br/>不得是路径 / 时间"]
        V9A --> F2([step#1 完成])
        V9 -->|否| F2
    end

    F2 --> subgraph_step2

    subgraph step2["step#2  test  护栏 + 模块级验收"]
        subgraph_step2["C4 护栏清单 6 项<br/>--exact 定向跑"]
        --> V10{"护栏是否需要修改才能过?"}
        V10 -->|是 ✗ E9| V10A["判 FAIL 回 planner 修订合同"]
        V10 -->|否| V11{"C5 模块级：<br/>grep -c 'over 60s' == 0?"}
        V11 -->|否 ✗ AC-2-1| V11A["长尾未消：<br/>回到 step#1 继续定位长尾项<br/>不得用降幅达标抵消"]
        V11 -->|是| V12{"计数闭合 且 failed==0?"}
        V12 -->|否 ✗ E8| V12A["假绿：墙钟好看但测试没跑完<br/>判 FAIL，记录该组合"]
        V12 -->|是| V13{"降幅与档位标尺：<br/>同档？→记参考值<br/>跨档/无标尺？→不可用"}
        V13 -->|否 ✗ AC-2-2| V13A["检查 baseline 是否被宿主噪声污染<br/>必要时重测 baseline"]
        V13 -->|是| F3([step#2 完成])
    end

    F3 --> subgraph_step3

    subgraph step3["step#3  test  全量验收 + 解锁证据"]
        subgraph_step3["cargo test --lib（默认并行）"]
        --> V14{"跑完了吗?<br/>有结果行?"}
        V14 -->|否 ✗ E6| V14A["证据标'不完整'，不得用作判据<br/>后台重跑 + 每 15 分钟检查点"]
        V14 -->|是| V15{"filtered out == 0?"}
        V15 -->|否 ✗ AC-3-1/E8| V15A["有人加了 skip/filter<br/>判 FAIL 并追查来源"]
        V15 -->|是| V16{"passed+failed+ignored == 收集数<br/>且 failed==0?"}
        V16 -->|否 ✗ AC-3-2| V16A["判 FAIL"]
        V16 -->|是| V17{"全量 over-60s 计数<br/>(唯一判决判据)<br/>+ 降幅仅记参考"}
        V17 -->|部分| V17A["记录残余清单与归属<br/>AC-3-3 判部分达成<br/>由 planner 决定是否另立尾项卡"]
        V17 -->|全达成| F4([step#3 完成<br/>产出 T6-02 解锁证据])
        V17A --> F4
    end

    F4 --> END([交 reviewer 独立 verdict<br/>→ tester 六条件验收<br/>→ adjudicator apply/close])
    F4 -.->|本卡到此为止| NOLEAK["❌ 不复验内存泄漏<br/>❌ 不下'泄漏不存在'结论<br/>(红线 R3)"]
```

---

## 2. 异常边索引（与 `design-gate.md` §2 对齐）

| 异常边 | 触发点 | 处置归属 | 对应 E |
|---|---|---|---|
| B1→B1A | 开工时工作树夹带非本卡改动 | executor | E5 |
| V1→V1A | 插桩自身串行化（开/关差 >10%） | executor | E1 |
| V2→V2A | 缩放比不稳定 | executor | U-01 |
| V3→V3A | 反事实实验无权限 | executor 记 N/A → planner | E2 |
| V4→V4A | 归因份额 <80% | executor + reviewer | C2 |
| V5→V5A | 主因份额 <60% | **planner**（拆卡） | N6 切换 |
| V6→V6A | 主因锚点在白名单外 | **planner**（扩 scope） | E7 |
| V7→V7A | 改动触及测试语义 | reviewer | E9 |
| V8→V8A | 需新增依赖 | **planner** | E7 |
| V10→V10A | 护栏需被改才能过 | **planner** | E9 |
| V11→V11A | 长尾未消 | executor（回 step#1） | AC-2-1 |
| V12→V12A | 计数不闭合（假绿） | tester | E8 |
| V13→V13A | 降幅不达标 / baseline 污染 | tester + executor | G-1 |
| V14→V14A | 全量被超时 kill | executor | E6 |
| V15→V15A | 有 filter/skip | tester 追查 | E8 |
| V16→V16A | 计数不闭合 | tester | E8 |
| V17→V17A | 残余长尾 | planner 决定 | G-3 |

**说明**：E3（平台漂移）与 E4（测试集漂移）不在流程节点上判，而是在 reviewer 的 diff 评审与 AC-1-2 的计数比对里判——它们是「横切」检查，故不画成单独分支，避免流程图与门禁文件两处口径漂移。

---

## 3. 与用户确认的要点（R1 一次性确认项）

1. **本卡不复验泄漏**，只产出「全量跑完」的解锁证据——是否接受这个边界？（不接受的后果：本卡范围会扩大一倍以上，且与已有 T6-02 结论重叠）
2. **性能 AC 用「相对 fresh baseline 的 10× 降幅」而非「从 3117s 降到 300s」**——是否接受？（理由：事实 F3 证明 3117s 不是稳定常量）
3. **主因份额 <60% 时自动拆卡**（N6 切换）——是否接受？（不接受的后果：可能被迫写一张「什么都改一点」的修复单，不可验收）
