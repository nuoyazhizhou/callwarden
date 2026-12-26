# B1 修复卡裁决收尾（Adjudicator Closeout）

- dispatch_id: DSP-B1-FIX-20261226-01-ADJ2（收尾棒 b1-adj-close）
- task_id: T-1798280087755-42563be8
- step_id: S-1798280238201-549cf244
- adjudicator 身份: wb-adj-b1-42563be8-r1 / inst-wb-adj-b1-42563be8-20261226 / sess-wb-adj-b1-42563be8-20261226-r1 / sage-2.1-flash（独立于 executor wb-exec-b1-42563be8-r1 与 reviewer wb-rev-b1-42563be8-r1）

## 1. 复读投影（mutation recheck）

`cw task next-action` 确认：`decision=READY`、`action=ADJUDICATE`、`review.state=passed`、
verdict_id=V-709e12a829bcfed6b1e7b953、inbound_handoff=he-6eda7a81ef072f7cc16fb3d4
（reviewer_pass，matches_current_routing=true）、blocking=[]。链已闭合，收尾条件成立。

## 2. 注册与租约

- agent.register（INSERT OR REPLACE 幂等重注册）：status=registered，五字段齐全。
- adjudicator 作用域 lease（handoff 用）：L-93cb33e23fbdf33a，fencing_counter=4，已提交
  adjudicator_accepted 后释放（released_at=1798299534）。
- reviewer 作用域 lease（apply/close 用，authorization.lease_role=reviewer）：
  L-b0551d958f9cbe3d，fencing_counter=6，identity.role=adjudicator（RPC 分离传参，
  CLI --role 双填会失配）。token 仅驻进程/本地凭据，未入聊天或证据。

## 3. adjudicator_accepted handoff 回执

- request_id: rq-DIS-B1-42563be8-R1-20261226-adj-accept-3
  （adj-accept-1 被 E_REQUEST_ID_REUSE_MISMATCH 拒绝——上一棒已用同 id 不同 params；
  adj-accept-2 同理由拒绝；按预案换新唯一 id）
- handoff_event_id: he-1676f8fcea2e60da2803b720，event_id=25632
- outcome=adjudicator_accepted，next_role=complete，independence_requirement=not_applicable
- completed assignment: A-58be24c74c07d54ffea963a6
- evidence: evidence/B1/20261226-r1-adjudicator/adjudication_matrix.md
  sha256=a4fb1cb7ae7bf62bd2676c9bee93c426448e358da0949055a54c6fd734f6a92f（落盘核验一致）
- 过程披露（保留现场）：首次 RPC handoff 因 evidence_path 绝对路径被
  E_REVIEW_EVIDENCE_PATH_INVALID 拒绝（须可信根下相对路径），改为相对路径后成功；
  期间遗留 adjudicator orphan lease（L-9a7db723efa0ab41），经 holder 心跳 stale
  由 daemon 自动回收后重新 acquire，未借用他人身份或凭据。

## 4. apply / close 回执

- task.apply（reviewer 作用域 lease L-b0551d958f9cbe3d，fencing 6，identity.role=adjudicator）：
  status=applied，applied_at=1798299705.5836174，reviewer=wb-adj-b1-42563be8-r1。
- task.close（同作用域）：status=closed，closed_at=1798299705.7356417，
  completed_assignments=[A-7ac3b14e758dc53798403f63]。
- task.next-action 复读：lifecycle=closed、workflow=completed、decision=COMPLETE、
  action=NONE、current_role=null。

## 5. 终投影

lifecycle=closed、workflow=completed、decision=COMPLETE（daemon 最终投影确认，
close 后 next-action 复读，且 reviewer lease 已释放、无 active lease）。

## 6. 披露项

1. manifest 版本漂移：reviewer handoff envelope 的 evidence_hash 绑定提交时点旧版
   manifest（sha256:1f3238a2…），随后 manifest 被 finalize 改写（现 f40c5584…）；
   verdict V-709e12a 绑定 finalize 后版本，核验以 V-709e12a + 现版 manifest 为准，
   漂移属 finalize 时序产物，不阻断关单（沿上一棒裁决矩阵结论）。
2. 相邻缺陷：tests/test_query_stats_rpc_http.py 12 failed（同款 _register_tools
   旧替身 TypeError: meta，白名单外预存在，owner_route=executor）不阻断本卡，
   建议另立修复卡（沿上一棒结论）。
3. request_id 去重：adj-accept-1/2 均被 E_REQUEST_ID_REUSE_MISMATCH 拒绝，
   以 adj-accept-3 成功；去重账本保留历史拒绝记录，属 daemon 幂等语义。
4. 本卡候选 b0f78425 为隔离树候选，未合并入主仓（关单不等于合并）。

## 7. 释放

reviewer 作用域 lease（L-b0551d958f9cbe3d）release 回执见 manifest；close 后
next-action 复读确认 closed/completed 且无 active lease。
