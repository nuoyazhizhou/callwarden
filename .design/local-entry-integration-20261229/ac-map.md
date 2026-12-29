# 需求与验收

- REQ-01 → T-1798553981273-e291ca7b → AC-E01-E02-I → evidence/E01-E02-I/<run>/manifest.json。AC-E01-E02-I：对照每步目标 blob，合计只允许 4 个路径。66+13 用例逐名复验。820/920 行为已验收原始文件，登记软阈值偏差，禁止临时拆分或放宽断言。仅取四份文件，保留候选台账差集，汇总人按键核对后追加。
- REQ-04 → T-1798553981274-bf7076f5 → AC-E04-I → evidence/E04-I/<run>/manifest.json。AC-E04-I：对照每步目标 blob，合计只允许 3 个路径。保留既往非阻断发现。另以树外输入探测授权字段缺失、过期 PASS 与 R24/R25；发生越权放行须阻塞。公共 E01 由已关单 ff345c8d 树外只读提供，记录注入前后差异。禁止领取两张重复旧卡。
- REQ-15 → T-1798553981275-7c84e811 → AC-P3-B-I → evidence/P3-B-I/<run>/manifest.json。AC-P3-B-I：对照每步目标 blob，合计只允许 3 个路径。三次整改链 03df4e93、8dce59a4、1b3be8b2 对照 499d19cd。预期树 1ebd9e745518e595c6be59eb653c4b8cf75e04f2。以 p3b-required.txt 对账 221 项，新增节点单列并执行，漏项阻塞。执行 tokenslim run python scripts/validate_template_compliance.py 及 --self-test。
- REQ-03 → T-1798498670419-0b603cdc → AC-03 → evidence/E03/ 独立新轮次。逐名核 Q01–Q05、角色提示与旧入口测试。
