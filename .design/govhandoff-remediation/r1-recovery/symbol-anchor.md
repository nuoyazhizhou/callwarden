# REQ-15 · 符号锚点

MCP get_stats、get_file_symbols 返回 canonical 旧图谱。require_verdict_or_waiver 在主线第 18 行，基础测试在第 8 行。semantic_search 无可用结果。图谱未覆盖分支 ce1d8290ff6a09d960408050e800d26dc5223e9d，按降级路径核冻结源码及测试清单，未刷新共享图谱。

| 操作 | 候选符号与输入输出 | 归属 |
|---|---|---|
| reuse | TaskCollabStore.handle_task_apply、handle_task_close 接收身份及参数，返回原响应或错误。写事务、级联与 capture 保留在原模块 | rust_ext/src/daemon/task_collab_lifecycle_apply.rs |
| move → extend | require_verdict_or_waiver、verify_reviewer_pass_chain、require_applied_chain_recheck 按 tx、任务、状态、参数和轮次给出凭据或结构化拒绝。A 保持原行为，B 先拒绝否决。 | rust_ext/src/daemon/task_collab_review_gate.rs |
| move | resolve_task_workspace、gate_round_evidence、verify_evidence_unchanged 按可信根、版本和字节核验，返回已核引用或错误。保留现有路径的必要重导出 | rust_ext/src/daemon/task_collab_review_evidence.rs |
| reuse | test_task_apply_from_review_requires_verdict_or_waiver 和共享夹具，原 verdict_gate 测试模块接线 | rust_ext/src/daemon/task_collab_tests_verdict_gate.rs |
| move | test_evidence_gate_post_boundary_apply_passes 及归档证据组 | rust_ext/src/daemon/task_collab_tests_gate_evidence.rs |
| move → extend | test_n1_waiver_apply_then_close_roundtrip 及豁免恢复组，B 在本模块增加矩阵及合法对照 | rust_ext/src/daemon/task_collab_tests_gate_waiver.rs |

允许在各自列明的文件内迁移直接私有依赖并调整最小可见性。不得改父模块、公共 API 或写入新信任源。A 两个新生产模块由原 apply 模块按现有 Rust 路径模式声明，测试同理。任何额外文件先内部重规划。
