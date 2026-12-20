# 单卡单树，卡内一文件一步

## R2-ADAPT · 迁移现有 R2 证据归档并修复重放与版本归属

来源 T-1797389569363-54e74f60 rev2 + T-1797687893522-d0b512d9。选择在当前主线上抽离已有实现并逐项迁移。拒绝再次合并旧分支或照抄 design-02 的七步，原因是其中两处接口已存在，原测试也已入主线。拒绝独立可变归属表和仅靠内存幂等，前者增加第二套真相源，后者重启丢失。

1. fix rust_ext/src/daemon/task_collab_review_evidence.rs::read_evidence_bytes → AC-1 至 AC-6、G1–G3
2. implement rust_ext/src/daemon/task_collab_review_evidence_pin.rs::PreparedEvidence → AC-1 至 AC-6、G1–G3
3. implement rust_ext/src/daemon/task_collab.rs::task_collab_lifecycle → AC-1 至 AC-6、G1–G3
4. fix rust_ext/src/daemon/task_collab_lifecycle.rs::handle_task_report → AC-1 至 AC-6、G1–G3
5. test rust_ext/src/daemon/task_collab_tests_evidence_pin.rs::test_handoff_evidence_drift_rejected → AC-1 至 AC-6、G1–G3
6. test rust_ext/src/daemon/task_collab_tests_evidence_pin_cases.rs::evidence_pin_cases → AC-1 至 AC-6、G1–G3
7. test rust_ext/src/daemon/task_collab_tests.rs::core → AC-1 至 AC-6、G1–G3
8. test rust_ext/src/daemon/task_collab_tests_core.rs::test_r2_report_and_handoff_pin_positive → AC-1 至 AC-6、G1–G3

不得改 task_collab_lifecycle_apply.rs、task_collab_review_gate.rs、assignment_queue.rs、lease.rs、dispatch.rs、HTTP、schema、依赖和模板。只读旧 R2 和 R4，严禁代领。 风险为并发归档覆盖、跨请求重放、迁移遗漏、旧案兼容。

已定为当前白名单和业务判据。待核为隔离运行及同版证据。阻断为身份/版本不符、跨域改动、超范围依赖或缺证。先停并交内部重规划。失败保留候选和原件，不合并、不部署。

## CLIENT-CLASS · 修复显式测试客户端编译提示词的元数据兼容性

来源 T-1797687893522-d0b512d9 关单后 AC-3 补验 / Req 11.2。选择在编译入口识别专用元数据，保留业务请求严格解析。拒绝在 Python 或全局调度器删除 client_class，避免削弱测试写入守卫。拒绝普遍忽略未知键，避免调用方注入角色或权限。

1. fix rust_ext/src/daemon/task_prompt/handler.rs::compile → AC-1 至 AC-5、G1–G3
2. test rust_ext/src/daemon/task_prompt/rpc_tests.rs::task_prompt_rpc_rejects_unknown_fields → AC-1 至 AC-5、G1–G3

禁改 server/daemon_client.py、dispatch.rs、guards、任务生命周期、模板、资产 hash、CLI/MCP 写路径及 API 授权。不得增加绕过客户端分类的环境变量。 风险为误放未知字段、测试客户端误触生产、仅验证空步骤。

已定为当前白名单和业务判据。待核为隔离运行及同版证据。阻断为身份/版本不符、跨域改动、超范围依赖或缺证。先停并交内部重规划。失败保留候选和原件，不合并、不部署。

## ALM-EVIDENCE · 落实租约凭据仅驻内存与交接证据不可变规程

来源 T-1797687893522-d0b512d9 AC-4/5 偏差 + T-1797389841327-a73874f8。选择补齐共享规程和可回归的模拟演练。拒绝把规则复制到每份角色提示词，避免版本漂移和上下文膨胀。拒绝共享凭据文件或回写裁决原件，避免泄露与历史失真。

1. fix experts/callwarden-alm/docs/dispatch-protocol.md::治理入口 → AC-1 至 AC-5、G1–G3
2. test tests/test_expert_dispatch.py::test_every_mounted_role_reads_the_shared_dispatch_protocol → AC-1 至 AC-5、G1–G3

禁改 Call Warden 仓库、真实凭据、宿主、挂载配置、角色生产模板和安装脚本。不得执行真实 mount --apply 或部署。 风险为敏感输出、进程中断、证据覆盖、投影不一致。

已定为当前白名单和业务判据。待核为隔离运行及同版证据。阻断为身份/版本不符、跨域改动、超范围依赖或缺证。先停并交内部重规划。失败保留候选和原件，不合并、不部署。
