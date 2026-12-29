# E03-INT 查询入口独立集成

REQ-03 → T-1798559599194-1933dae7 → AC-03-INT → evidence/E03-INT/<run>/manifest.json。本卡承接已关单的查询技能和测试。以 master 的固定提交 c2b867c8ccb871e05db7456eea9f656ff52e5466 制作集成候选，按合同顺序应用两次单文件新增。提交前核对来源 SHA、范围、原始内容与文件模式。全程只读已验收的旧工作树，使用独占证据目录。交付后由统一窗口串行采用。

## 并行边界

选择两文件候选及单独的验证副本。整枝引入会捎带创建入口与旧台账；将 E01 直接交付到本卡会和 E01/E02 的文件归属冲突。验证副本按合同只增加只读冻结的 E01，校验和记录副本文件清单，验证对象是候选加此一项依赖。当前 P3-B 的旧入口增量留至组合回归。已确定两来源关单及依赖字节；待验证为本卡集成兼容性；后置事项为四组合并、真实宿主验收和安装。

## 验证

在验证副本设置 PYTHONPATH 指向副本 tests，使用独立的同版 CW_DAEMON_BIN、私有 HOME 和临时端点。避免复用共享治理库及真实业务任务。隔离替身核两次查询无写入、混合失败逐项呈现、完整提示原文、无交接 PASS、审计终态与验收缺口分列。执行如下命令，输出路径换成本轮独占绝对路径。

```powershell
tokenslim run python -B -m pytest tests/test_task_entry_query.py tests/test_role_prompt_skill.py tests/test_task_next_action_e2e.py --import-mode=importlib -p no:cacheprovider --collect-only -q
tokenslim run python -B -m pytest tests/test_task_entry_query.py tests/test_role_prompt_skill.py tests/test_task_next_action_e2e.py --import-mode=importlib -p no:cacheprovider -v --junitxml=<out>/all.xml
```

完整集合应覆盖 required.json 的专项 11 和兼容 35 个必测，另列 tests/conftest.py 与 tests/test_task_next_action_e2e.py 既有 baseline_exempt 1 项，核对原因与原 JUnit，禁止新增豁免。按 46 个必测完整 nodeid 独立精确收集执行并出 required.xml；退出码 0、收集等于必测、全部通过且无跳过、xfail、错误或遗漏。按 JUnit 机器生成证据并核对调用清单零写入，历史豁免不计通过。

| 异常 | 处理 |
|---|---|
| 基线或源版本漂移 | 保存对象和差异，退回重规划 |
| 并发占用 | 改用新目录和分支，保留原树 |
| 补丁冲突 | 留证，禁止覆盖其他工作 |
| 缺依赖或哈希漂移 | 拒绝验收并记录环境 |
| 重复或同数换名 | 逐名对账并阻塞 |
| 必测失败或跳过 | 保留首败，按原卡整改 |
| 查询出现写入 | 阻断交接，保留脱敏调用清单 |
| 角色或证据版本不匹配 | 复读正式路由，禁止代审代裁 |
