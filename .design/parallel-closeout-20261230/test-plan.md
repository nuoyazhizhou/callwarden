# 执行与核验

## G、TX · 自动化
1. 以 E04-I 807decec 为根，G 仅改守卫。TX 按 G 审查提交及绑定的清单核根，新增测试。各用独立验证副本，先核实际导入路径、E01 哈希和副本差异，禁止污染候选或更改旧断言。
2. 原有 E04-I 70、role_prompt_skill 20。FIX 原有 22 项与 E04-I 重合，不重复计。另取 FIX 独有 R26–R29 共 6+34+8+7 个参数，保留函数名与逐参数来源。G 在树外提取四个函数、依赖与夹具为独立一次性模块，TX 使用提交的新模块。原始清单、参数、场景与新旧 nodeid 一对一登记。在临时隔离树运行 tokenslim run python -B -m pytest -q --import-mode=importlib -p no:cacheprovider tests/test_task_entry_run.py tests/test_role_prompt_skill.py tests/test_task_entry_run_failclosed.py。先加 --collect-only，再执行 --junitxml=<独立输出>，使用实际参数路径。独立 Tester 以机器解析生成验收表。
3. 两源冲突按字段逐例列出。两个版本都必须拒绝非法动作。保留 E04-I 对已定义专用错误的细分，例如 projection.source_event_watermark 缺失仍报 E_EVENT_WATERMARK_MISSING，并补 missing_fields。其余必查字段采用 FIX 的 E_REQUIRED_FIELD_MISSING、精确缺失路径和重验标记。R26 不重试，R27 缺失字段逐个验证，R28 防凭据缺失及错配，R29 即便标志为假也核 fencing。固定错码映射须明列原断言与新期望，禁止广义任选错误码、削弱安全断言或针对测试分支。若发现其余不可兼容约束，保留双源复现并回规划。
4. 两个合法 WAITING 分支、四源与 R01–R25、过期 PASS、退回、事件顺序及负例全部核验。required = collect = JUnit = 实跑节点集合，恰 145 且无重复，全部 passed，零失败、错误、skip、xfail、deselect，退出码 0，禁止治理写入。变异检查用复制件。记录源码及依赖哈希、工具版本、首败和增量。独立角色同版核对，不重跑刷绿。

## D 和 B5e-GOV · 治理核验
按 contracts.md 每个映射独立保存旧、新状态、绑定、合同、步骤、租约、事件、完整清单及哈希，离线校验异边、篡改、重放、失效授权、存在子卡、部分完成均停止或安全接续，不在真实业务卡注入失败。读回用 cw.exe task show、task status-tree、task superseded 和 daemon 投影。替代幂等键由 workspace + OLD + NEW + 审批证据哈希确定。每次只对已通过验证的一对工作，错误后核真实状态，不重复发送。确认新的关系和旧叶 closed 两个独立事实，原 failed/pending 的历史值如实保留。不得把原失败标成通过。

B5e 0014bf14005d089c3cc850c2e28e3372d7f46904、B5f e846495b306753ea6f59f748f91c4bf0607c9640、B5g 727c312af82801a418fbb93f4ca5e8a6e52d0886。逐名复核 register_integration#submodule_is_independent_repo 由失败转绿、七项重点、九项 ignored 的处理、探针与证据包。对照 8ccb9486575dd103a43666265d11e3377967ef24。不得重跑破坏性探针。
