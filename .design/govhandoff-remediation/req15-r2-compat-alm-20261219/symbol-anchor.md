# 符号依据与降级记录

调用 cw get_file_symbols 核过下列入口。当前共享快照未含全部新符号，空返回不作不存在证明。未发布快照。缺失处明确降级到固定版本文件直接复核，见 ownership.json，非共享图谱调用边证明。cw-alm 的 Markdown 标题及 Python 测试按 main 文件核。新文件锚点为拟建符号。三卡实施前在本卡 canonical 下复检。

- rust_ext/src/daemon/task_collab_lifecycle.rs → handle_task_report, handle_task_handoff
- rust_ext/src/daemon/task_collab_tests_core.rs → 图谱缺项，固定源复核
- rust_ext/src/daemon/task_collab.rs → TaskCollabStore
- rust_ext/src/daemon/task_collab_tests.rs → 图谱缺项，固定源复核
- rust_ext/src/daemon/task_prompt/handler.rs → parse_request
- rust_ext/src/daemon/task_prompt/rpc_tests.rs → task_prompt_rpc_rejects_unknown_fields
- rust_ext/src/daemon/dispatch.rs → dispatch_inner
- rust_ext/src/daemon/task_collab_review_evidence.rs → 图谱缺项，固定源复核
- rust_ext/src/daemon/task_collab_lifecycle_apply.rs → require_verdict_or_waiver
- rust_ext/src/daemon/task_collab_review_evidence_pin.rs → 图谱缺项，固定源复核
- rust_ext/src/daemon/task_collab_tests_evidence_pin.rs → 图谱缺项，固定源复核
- server/daemon_client.py → _apply_client_class
- experts/callwarden-alm/docs/dispatch-protocol.md → 图谱缺项，固定源复核
- tests/test_expert_dispatch.py → 图谱缺项，固定源复核
- rust_ext/src/daemon/task_collab_tests_evidence_pin_cases.rs → 图谱缺项，固定源复核
- R2 复用 read_evidence_bytes、read_gate_boundary、resolve_task_workspace、normalize_declared_sha256 和 verify_evidence_unchanged。task_collab.rs 现有 mod task_collab_lifecycle，兄弟模块按该结构挂载。旧证据固定在 handoff 重放识别之前，report 在业务授权前 check_dedup，均需调整。
- client 读 server/daemon_client.py::_apply_client_class 和 dispatch.rs::dispatch_inner，后者先过 test_client_guard，再进 task_prompt/handler.rs::compile。仅在局部边界消化允许的传输信息。
- cw-alm 复用 tools/mount.py::codex_expert_plan，规程入口为共享派工文档“治理入口”“派工与回执”“评审、验收与退回”。不复制到多份角色提示词。
