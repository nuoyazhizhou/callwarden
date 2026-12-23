REQ-15 → GATE-B-RECHECK → T-1798008671581-2dca6684 → C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-recheck-20261222/evidence/T-1798008671581-2dca6684/<role>/<round>/
- P1 对冻结输入直接运行 CLI，基线复现 4 组误报，候选 7/7 通过，无预清洗、原始证据变动或绑定伪造。保留基线原始 FAIL 及候选全报告，按 A schema 验证。 证据索引 P1.md。
- P2 Rust 兼容 Windows junction 诊断拆行，含中英文、CRLF、非 UTF8 诊断、独立整行和内嵌。只在唯一合法邻接和状态可证时恢复，保留 FAILED/ignored，拒绝缺尾、错位、重复、未知注入或多义。 证据索引 P2.md。
- P3 JUnit 对照计划完整 ID 唯一匹配包、文件、类、方法和参数，保留无类旧格式。拒绝冲突、重复、计数不一致及错误或跳过。禁止仅按方法尾名匹配。 证据索引 P3.md。
- P4 冻结 12 向量及 history 5 对、既有 55 项、新增差集、全库及已有包检查按同版核验，无新增回归。直接读原始 negative 必须命中 moved4 失败。保持绑定、哈希、状态、reason、退出码、只读和观察语义。 证据索引 P4.md。
- P5 树外严格相邻 callwarden 固定 d4cb8b97，test_real_packages_pass 单跑通过，候选全库 217/217、0 skip，记录测试全集和差集。无授权安装、挂载、改写宿主投影。 证据索引 P5.md。
- G1 同版独立四棒。核 executor_ready_for_review、同轮有效 verdict 与 reviewer_pass、Tester 签字、adjudicator_accepted、apply、close 的顺序。每次正式交接都由现场主理人先核 daemon 回执，缺一即停。 证据索引 G1.md。
- G2 原候选、源卡及证据不可变。新证据逐轮分版，核验角色独立、任务/步骤/快照/请求与证据散列。无未收敛新派工、无活动租约、终态双读，交回原主理人。 证据索引 G2.md。
收口后置项由现场主理人追加独立清单。前棒不得预签。
