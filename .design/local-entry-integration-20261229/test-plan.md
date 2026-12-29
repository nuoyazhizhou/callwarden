# 隔离验收

从规范仓只读本目录并核对合同，执行与测试只在独立树。为每张卡建立本地唯一分支和私有临时环境。逐文件记录源对象、合入前后差异和提交，禁止拼接其他候选台账。每个目标先收集再执行。保存退出码、环境、版本、精确节点、首败、后续尝试、JUnit、日志与校验清单，排除动态日志和凭据。用 JUnit 自动生成判据。必测集合逐名全过、无漏项、无重复、无跳过或预期失败，命令与解析均成功。独立测试、审查和裁决核同一版。命令中的 <out> 用各自绝对目录替换。

## E01-E02-I

AC-E01-E02-I：对照每步目标 blob，合计只允许 4 个路径。66+13 用例逐名复验。820/920 行为已验收原始文件，登记软阈值偏差，禁止临时拆分或放宽断言。仅取四份文件，保留候选台账差集，汇总人按键核对后追加。

```powershell
tokenslim run python -B -m pytest tests/test_task_entry_policy.py tests/test_task_entry_create.py --import-mode=importlib -p no:cacheprovider --collect-only -q
tokenslim run python -B -m pytest tests/test_task_entry_policy.py tests/test_task_entry_create.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/results.xml
```

## E04-I

AC-E04-I：对照每步目标 blob，合计只允许 3 个路径。保留既往非阻断发现。另以树外输入探测授权字段缺失、过期 PASS 与 R24/R25；发生越权放行须阻塞。公共 E01 由已关单 ff345c8d 树外只读提供，记录注入前后差异。禁止领取两张重复旧卡。

```powershell
tokenslim run python -B -m pytest tests/test_task_entry_run.py tests/test_role_prompt_skill.py --import-mode=importlib -p no:cacheprovider --collect-only -q
tokenslim run python -B -m pytest tests/test_task_entry_run.py tests/test_role_prompt_skill.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/results.xml
```

## P3-B-I

AC-P3-B-I：对照每步目标 blob，合计只允许 3 个路径。三次整改链 03df4e93、8dce59a4、1b3be8b2 对照 499d19cd。预期树 1ebd9e745518e595c6be59eb653c4b8cf75e04f2。以 p3b-required.txt 对账 221 项，新增节点单列并执行，漏项阻塞。执行 tokenslim run python scripts/validate_template_compliance.py 及 --self-test。

```powershell
tokenslim run python -B -m pytest tests/test_role_prompt_skill.py tests/test_cw_context.py tests/test_abi_contract.py tests/test_i18n_key_existence.py tests/test_i18n_placeholder_consistency.py tests/test_cli_reference_sections.py tests/test_external_import_scope.py tests/convergence/test_db_retire_prod_purity.py tests/test_task_next_action_e2e.py --import-mode=importlib -p no:cacheprovider --collect-only -q
tokenslim run python -B -m pytest tests/test_role_prompt_skill.py tests/test_cw_context.py tests/test_abi_contract.py tests/test_i18n_key_existence.py tests/test_i18n_placeholder_consistency.py tests/test_cli_reference_sections.py tests/test_external_import_scope.py tests/convergence/test_db_retire_prod_purity.py tests/test_task_next_action_e2e.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/results.xml
```

P3-B 的 221 项源清单来自原裁决材料的 reports/required.log。精确列表见 p3b-required.txt。四次冷启动用隔离合成输入对照原始任务视图，记录完整恢复、嵌套变更、去重、令牌计数与换会话。E04 独立运行时若工具需要 E01，从 ff345c8d 在额外沙箱提供并校验哈希。E05 和真实跨宿主验收需要另外验证。

## 最终串行采用

各卡保留已批准树，独立提交候选和台账增量。集成人每次采用前复读终态与租约，核 master 及路径差异、合并后 blob、旧台账键值和证据，确认再采用下一组。组合后重跑三个入口、公共策略、旧入口和摘要回归，重点复核 E03-T 与 P3-B 在相同树上的兼容性。未获批准的冲突由原卡处理。
