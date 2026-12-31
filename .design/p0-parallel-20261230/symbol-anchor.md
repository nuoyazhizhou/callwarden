# 锚定与复用

- INT 和 MASTER 复用 inputs.json 中的 Git blob。候选文件不在 master 的图谱内，降级为 git ls-tree / show、原合同与摘要比对。12 个新增，唯一已有文件为 cw-task-loop/SKILL.md。已用临时副本做三方合并演算，未写原件。
- cw get_file_symbols 命中 task_supersede.rs 的 handle_task_supersede、handle_task_superseded_by，task_collab_lifecycle_ops.rs 的 validate_reviewer_lease_proof_server_side、validate_reviewer_lease_for_adjudication，task_loop/role_worker.rs 的 validate_and_record，task_collab_contract.rs 的 handle_task_contract_revise。后者仅用作服务端校验先例。task_collab.rs 的 enforce_role_worker_governance_write 是私有函数，禁止跨模块硬调或扩大可见性。复用公开验证原语与既有 OperationStore。
- CLI 的 create_parser、_handle_task 已命中。新 proof.rs、cli/task_supersede.py、tests/test_task_supersede_proof.py 在基线无文件，分别新增组件、适配器和测试。dispatch.rs 复用原方法路由，不改通用派发。
- 调查只读 handle_verdict_submit、handle_task_handoff、require_verdict_or_waiver、handle_task_apply/close 和旧任务替代/叶关闭路径，核查任务合同和角色文本。图谱不覆盖时以固定源文件、隔离结果与事件交叉验证。
- 旧 P0-H、J、K、L 与 GOV-FIX-03 提供原语。E04-D、B5e-GOV 是复盘样本。三张旧任务无正式替代关系，身份策略均为 legacy_identity_v1。禁止重新认领、借用或变更旧合同。
