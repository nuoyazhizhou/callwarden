# R2 锚点与复用

MCP get_stats 和 file_grep 已通。semantic_search 未给出可用候选，改用 get_file_symbols（见 evidence/symbols.json）与 85031a9b 原文。图中仍有已退役的 test_mcp_audit_report_exists，按 Git 原文与 B6-P 明细判断，不刷新图。

- DEP 新报告，复用 TaskCollabStore.handle_task_create、read_declarations、evaluate_task_prerequisites、check_prerequisites_gate、insert_decl 和原有三投影测试。原测试显式插入依赖，只能证明存在声明时的行为。原任务 T-1795663571791-34b69f20 已关闭。本次核对公开创建路径，不修改 4000 行以上的 task_collab.rs，不触碰 G2 判定模块。
- EV 新增 scripts/verify_frozen_evidence.py。已核 test_task_owned_evidence.py 的上报权限和证据查询测试、已有 coverage manifest 脚本范围，未找到覆盖三种钉定格式的离线校验入口。复用 Python 标准库，不重写 daemon 校验，不接入角色命令。接口见 test-plan.md。
- B6-BIN 新报告，复用 inputs.json 的 skip_map 与五个测试文件中 13 个现有函数。核验源码存在性、原类名、真实二进制发现路径。test_mcp_naming_audit_three_way_consistency 与历史报告测试目标不同，不能互相抵数。

只新增两个报告和一个短脚本，不编辑巨型文件。报告的重放脚本和测试驱动作为证据逐轮附存，不作为额外生产实现。
