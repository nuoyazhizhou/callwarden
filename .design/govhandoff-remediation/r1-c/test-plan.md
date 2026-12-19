# R1-C · 步骤与异常矩阵

REQ-15 → T-1797639473372-73c5d757 → rust_ext/src/daemon/task_collab_tests_verdict_gate.rs::test_task_close_from_review_requires_verdict_or_waiver → AC-1 至 5。主理人保管主线和所有旧树。现场只建一棵从 1f9f7cad1a0dfcac801c94cbf8910453912d7826 分出的候选，唯一写入者 Executor。Reviewer、Tester、Adjudicator 只读同一最终 SHA，独立凭据、会话和构建目录。角色指令从 daemon 当场获取。

1. 写前核原 r1-recovery/frozen 与 r1-r2-revise-20261216/frozen 的 ac-map、test-plan。冻结原 61 项、增量及负例。原失败在 B 保留为对照。修复后使用 tokenslim run cargo test --manifest-path rust_ext/Cargo.toml --locked --lib -- --list 反查，按 --exact 逐名运行，核 required 与实际相等。另做 task_collab 与全库测试。用原 05388b1d、R1、A、B 及候选独立临时输出对照，标清既有失败和忽略。构建与 RPC 受控临时目录禁用共享配置，每版记录源提交、编译、实际进程路径和 PID、字节哈希及数据路由。不得复用旧 target 冒充独立构建。
2. 保留隔离 RPC 前后状态、事件、审计、assignment、版本与命令，凭据仅驻内存。生产仅限本卡治理。旧合同按原 ID 和 hash 编译重放。CLI task create、MCP task_create 和 task.split 各自验证合同与 bundle 绑定，沿用既有隔离测试和写入政策。不能证明隔离或不能合法运行就报告缺口。不得在共享实例复演。
3. 单步完成后按真实 report 定向提交。冻结最终提交。Reviewer 正式 verdict 和同源 handoff 分别回读。现场主理人等独立 Tester 同版复验通过再放行独立裁决。无法提交正式交接时先报告，不用聊天、旧 PASS 或手工补写替代。关单只交回原主理人。

| 场景 | 判据 |
|---|---|
| BLOCKED/UNVERIFIED × apply/直接 close × 有无 waiver | 写前拒绝，状态、事件、assignment 无部分成功 |
| 有旧 PASS、错轮、未完成退回、伪授权 | 不借旧依据 |
| 合法显式 waiver、受准存量 | 合法正例和恢复，核单次落账 |
| OBS-001 缺交接或错误引用 | 不以单独 PASS 放行 |
| P3-C 完整链 | 整轮身份与顺序一致，可恢复 |
| 证据换件、错租约、越权 | 失败不推进 |
| 重启与请求重放 | 同请求与新请求分开，记录状态与事件增量 |
| 旧合同与三入口 | 身份、模板 ID、哈希、路由可复核 |
| 产物失配、无隔离或必测失败 | 停止验收，保留原件 |
