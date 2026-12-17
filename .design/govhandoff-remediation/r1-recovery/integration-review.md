# REQ-15 · R1 关单后主理人复核

Role=Team Lead / RuntimeRole=原主理人，内部计划维护 / Task=T-1797389495976-3eb50af4 / Skill=callwarden-alm、cw-task-loop、test-cw、requirements-cw、cw-planner-architect

Allowed=回读、候选复核、归档、两张后续卡及交接 / Forbidden=代行评审裁决、改历史、生产变更 / Handoff=R1-A → 原主理人 → R1-B → 原主理人。

复核时刻 2026-12-17T10:01:47.427159+00:00。主线 9a486196f1122b9bb09e8729e877f4d02d0e3a79，候选 ce1d8290ff6a09d960408050e800d26dc5223e9d。两者自 05388b1d 分叉。主线侧没有 Rust 差异。原候选 7 提交只改两个文件，diff --check 通过。没有合入或回收。

| 核验 | 结果 |
|---|---|
| 绑定 | 实例 4baea3ff12c2ea5c，rev2，sha256:5b807d478f17b905dacef2de86a0256510a53a9cdff19da673c67830eaee9425 |
| 终态 | closed / completed / COMPLETE / NONE，下一步 finalize，无阻塞。三原步骤及两次自动整改均 done，9 个 assignment 均 completed，三种作用域最后租约均 released。 |
| 评审 | V-d82673df33e731d953e77af4、V-727510f3e4dbdb54b2fbbe75 两次 block，随后 V-0d79d23875de645d1c0de065 pass。事件 24624 → 24630 → 24642 → 24644 → 24645，末轮三种治理角色 session 独立。 |
| 字节核验 | 裁决 14/14，受控路径下 9/9 加裁决事件 1/1。24610、24613、24621、24624 以本卡树外冻结包根解析相对路径，仅证明现有原件字节相符。 |
| 证据根 | 原卡树外 r1-r2-revise-20261216/integration/T-1797389495976-3eb50af4/。originals.zip 保存原件 82 份及日志 7 份并逐项复核，SHA256 4446d882d17da1be12c45be091383bdc62e721037c7770ab1948eae40ef76abb。另存两份冻结二进制。 |
| 追溯矩阵 | 8bf2e4211535fafab674e965e852a48c5ba53214b29f1e2d3be3bc13ba5b45c1 |
| 裁决报告 | cc9f3a27c991810fcac53210b7efa52c8cdea1134016d31fecc9333bec9bd7e3 |
| 终态快照 / 投影 | af55f17ea6c0f97f60fb35645a58319b145b7b2542e3700b170b0b66f12c696a / fdcc82aa9beae9c1dffd630bd3db23011c3484a3096d9739090c6e4cf584d4dc |
| 复验 | Tester 既有测试可执行文件 61c1b5a68ef18041c178369622b2b6957a34440b18810a625d0dd0c55ff298d4 隔离临时目录复跑，列举及实跑与 51 项清单逐一相等，rc=0。verification.txt SHA256 9f20d3bf72165379e1297a90a8730f980b30325d3ae28f3373c02da6068ec957。Executor daemon 二进制复算 aad45238e31a70f481066ae5c424db12db74f3824b25a62a5fcb22b7ac0f0382。 |
| 大范围 | 原 JUnit 的 task_collab 为 292 通过、1 失败，全库为 2847 通过、6 失败、1 跳过。原报告按结构推断基线归属。未据此断言零回归。 |

## 暂停集成的依据

1. rev2/change-log.md 第 33 行及 docs/agent-lessons.md 规则 47 要求禁止新增跨线。apply 从 1020 到 2641，测试从 725 到 3184。未见适用豁免。独立拆分卡 T-1797501978381-35510a73。
2. rev2/ac-map.md 第 7 行及 AC-R1-4。候选 apply 模块第 101–154 行让最新非 PASS 进入显式豁免分支。测试第 2922–2977 行以旧 PASS 后最新 BLOCKED 做正例，断言 applied 和 closed。本轮独立运行该例成功，实证与 AC 相反。UNVERIFIED 同分支，须独立负例。来源 N2 / V-727510f3e4dbdb54b2fbbe75。
3. rev2/test-plan.md 要求隔离运行进程、真实 RPC 正负例及重放。tester/R3/acceptance-report-r3.md 第 270 行认为达标，第 279 行明确未做 daemon 往返。共享 daemon 的只读投影不能证明候选 RPC 行为。后两项交 T-1797501978381-a4438298。

本结论仅阻断集成，保留原结论与原件。原卡无待办角色，不重复裁决。
