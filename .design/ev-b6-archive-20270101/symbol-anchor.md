# R2 对象与符号

MCP get_stats 可用，semantic_search 未返回有效候选。get_file_symbols 的部分文件无结果，测试图仍有已退役符号。按锚定降级处理，使用 file_grep 目录匹配、实际 Git 对象和上游清单，不刷新图。见 evidence/symbols.json。

- EV-INT 复用 159740aa:scripts/verify_frozen_evidence.py 的 main、_read_manifest、_extract、_verify_entry 和三种 SCHEMA_SPECS。该路径尚未进入 570d805a。对象和 SHA256 见 inputs.json.ev，禁止重写。
- B6-HIST 新报告，复用 8c950d55:docs/reports/b6-binary-retest.md 和 inputs.json.pins。现有 tests/test_mcp_tools_naming.py 的 test_mcp_naming_audit_three_way_consistency 已替代旧名称。图内 test_mcp_audit_report_exists 是历史记录，不能作为在用测试或历史报告等价物。
- EV-ARCH 新增 scripts/archive_evidence_run.py。Rust 的 task_collab_review_evidence_pin.rs::r2_archive_bytes 做事务账本冲突核验和不覆盖发布。复用其有冲突即拒绝的语义，不触及其路径、身份或受控归档。参照 tests/test_task_owned_evidence.py 的权限边界。新脚本内聚单个轮次存储对象的 reserve、put、seal、verify 操作，不依赖未合入的 EV 模块或 EV-INT 产物。

三卡均不改现有巨型源码。EV-ARCH 若需跨文件、外部服务或超出项目文件规模门禁，按原卡回规划。
