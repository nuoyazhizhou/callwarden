# REQ-15 · CR-20261218-R1-C

Role=原主理人 / RuntimeRole=内部规划 / Task=T-1797501978381-a4438298 → T-1797639473372-73c5d757 / Skill=test-cw、requirements-cw、cw-planner-architect
Allowed=终态复核、隔离测试、登记整改单 / Forbidden=代改生产、代裁决、集成、推送、发布 / Handoff=R1-C 现场 Team Lead

## 复核结论

R1-B 真实 closed/completed，decision COMPLETE，无阻塞，三步 done，6 条 assignment completed，三个作用域均 released。首轮 BLOCKED 后 PASS V-466a12c91b2a97cade8c3e74。24738 接受、24739 apply、24740 close。裁决清单 6/6 与三次报告及两次交接文件 5/5 复算相符。task.events 中仅见 24737 executor_ready_for_review 和 24738 adjudicator_accepted 两条结构化交接，未见 reviewer_pass 或 reviewer_blocked。24731 为独立 remediation_created。保留历史，不追补。

**集成暂停**。候选 1f9f7cad1a0dfcac801c94cbf8910453912d7826 从 0134faa9 经 b1004386 起两提交仅改生产门禁与 waiver 测试。A、B 的基础测试文件 Git blob 同为 22d864723b1891eb1277ba46cb92784943c191a4。B 的 scope 未含该测试文件，原拆卡漏掉第二个冲突断言。共享图谱 get_file_symbols 命中 test_task_close_from_review_requires_verdict_or_waiver，旧图谱行号 120–163。以候选实际 130 行定义、172 行 unwrap 为定位依据。

原 test-plan 固定 A 清单与 B 增量，baseline-nodeids.txt:45 在内。原主理人使用 Executor target-step2 留存测试程序的隔离副本重跑，固定二进制 SHA256 1736405ddcd54c576530981c1681be45a84389be2071004b438696d9fb447507。逐名 61 项，60 通过、1 失败、0 忽略、rc=101。原全库记录 2856/7/1，新增失败正是本项。错误 E_VERDICT_REQUIRED 符合 AC-B1，原测试却要求同一 BLOCKED 加 waiver 放行。原协议和业务语义不变。

现场 Team Lead 自任 Tester，报告未证明新独立会话。原隔离 45 项结果可保留作为局部证据。S8 另发 close 后再重复，记录累计两次 closed，无法证明旧合同重放及三个入口绑定。未确认完整负例 assignment 前后差异。只接受独立新证据。没有新 R2 或 R4 开发放行。

## 方案与回滚

选择一张只改测试文件的修复卡，原测试保留，采用独立夹具证明允许场景。拒绝改生产绕开否决，拒绝将 required 红项登记豁免，拒绝用报告或重放 close 代替隔离实测。失败则保留版本并停止合入。冻结时 master 457538d4c9d41c70654ef6c579c9d085d6b87d69，实际代码基线为 B，不能从 master 开发。

已定为维持原 AC 与单文件授权。待核为新候选和真实重放结果。阻断为必测失败、缺独立验收、缺正式链或新行为需要改生产。若任一成立，退内部治理，不在本卡扩权。
