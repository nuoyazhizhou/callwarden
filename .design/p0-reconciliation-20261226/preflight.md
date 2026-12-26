# 首批只读预检

2026-12-26。以下为建单前历史预检，不作为当前投影。首批输入见 [first-wave.json](first-wave.json)。该文件已补首批冻结合同，未领取任何执行租约。冻结时先重新核 HEAD、角色模板及合同来源、身份、幂等键、白名单和授权。逐单生成原生合同并回读绑定、步骤、投影和 bundle。禁止用旧单的哈希、角色或凭据替代。

|节点|结果|边界|
|---|---|---|
|A1|cargo 1.96.0、rustc 1.96.0，锁文件 SHA256 为 0BE1CCFE0267D3C5A79CEACAA4F8BB58E1E8D545DB85315292D0138B1E746321。cargo metadata --locked --offline --no-deps 返回 0|未验证依赖全部可用，未编译候选|
|A5|生成条目与矩阵 258 一致。旧 248 测试在生成区外|仅允许针对手写测试范围的明确授权。不可修改镜像数据|
|A6|分类源 87，对照表 85，定位两行差额|本次不改文档|
|C1|已读 720bed7f 的交接内容及分支 tip|不代表原任务已报告|
|C2|SN-RD 角色模板哈希无效。task_collab_contract.rs 中 handle_task_contract_revise 调用 task_loop/task_contract_revise.rs，只追加 task_contract_revisions。handle_task_contract_set 的旧入口独立写 role_contracts。未找到当前 CLI 可原子修正既有步骤角色绑定的证据|不把 Task Contract 修订当作 Role Contract 修订。独立治理角色先在隔离环境证实可追加新角色版本、重绑未执行步骤、保留旧链与权限。若缺该路径，单列治理能力差额，优先走有依据的正式替代流程，旧单处置前不复制发布单|
|C3|六单均存在 binding，R4v4 有 queued executor。主线与分支存在路由差额|未调用 assignment.create，未判已恢复|
|C6/C7|两单无当前步骤，收到 blocked_recovery|只做证据归属核查，不冒充裁决|

检查日志位于 C:/Users/wanpi/.codex/visualizations/2026/12/26/01a2b01f-d32c-7843-883b-e8cfc17898ba/p0/。