# Adjudicator Evidence Manifest — REQ15-BLOBSTORE-RECHECK T-1798008671569-e4df9a78（round1）

- Role: adjudicator（独立全新会话，第一段裁决受理 adjudicator_accepted；不执行 task.apply / task.close）
- task_id=T-1798008671569-e4df9a78 | step_id=S-1798008722994-45203c60 | adjudicator assignment_id=A-4246ec1e154a2fa35e12f147（queued，event 25243）
- Adjudicator 身份：agent_id=wb-adj-blobstore-e4df9a78-r1 / agent_instance_id=inst-wb-adj-blobstore-e4df9a78-r1 / session_id=sess-wb-adj-blobstore-e4df9a78-r1 / model_id=sage-2.1-flash / role=adjudicator（daemon agent.register 全新唯一注册）
- Task Contract rev1 sha256:d66ef0aedf626a42202df3baa44d04254e33544037c7157db98b26f17f2d7ab7
- 受理结论：accepted（outcome=adjudicator_accepted），采信 Reviewer verdict V-9751774ff114b22933ec0494（blind_first_pass，overall=pass，findings=0，snapshot 93775442e6c45632）与 Tester 树外签字证据；逐项核验记录详见本目录 adjudicator-acceptance.md
- 本清单不含 adjudicator-evidence-manifest.md 自身哈希（自身 SHA256 由 task.handoff 回执/evidence_hash 引用）。

## 签字索引

- adjudicator-acceptance.md：受理核验记录（a daemon 投影、b 事件账本全链 25227→25243、c verdict 采信、d 三棒证据逐文件重算、e 候选树完整性、f Tester rustc 瞬时崩溃非掩蔽评估、总判定与裁决依据）
- 前棒引用：executor report request_id=req-fbb5767e5ea1（event 25238）→ executor_ready_for_review（event 25239）→ verdict_submitted（event 25240）→ reviewer_pass（event 25241，source_verdict_id=V-9751774ff114b22933ec0494）→ adjudicator 派工（event 25243）
- lease token 全程仅进程内存，未落盘/未入证据；本目录无凭据。

## 文件 SHA256 清单（本目录）

```
d2504b43a21d27d33679fab11810c7891d13bb35dc7f2228bf1b8f67d202c362  adjudicator-acceptance.md
```

## 归档口径

- 本目录共 2 个文件（本 manifest + adjudicator-acceptance.md），两处归档根逐字节一致：
  - 树外原件根：C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-recheck-20261222/evidence/T-1798008671569-e4df9a78/adjudicator/round1/
  - canonical 副本根：C:/git_work/callwarden/evidence/T-1798008671569-e4df9a78/adjudicator/round1/
- 排他新建（创建前两处均不存在），无凭据、无 token 明文。
