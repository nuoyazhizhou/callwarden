# 验收与追溯

每项 AC 采用同名合同节点中的正向、负向与复验条件。状态为本次工作进度，历史结论见 task-map.md。前两批及 C1 已关单。B5 为归因，Rust 全量仍有失败。

|需求|节点|前置|任务 ID 或候选|验收|证据位置|
|---|---|---|---|---|---|
|REQ-01|A1|无|T-1798254669711-0d8f93c7|AC-A1 已关单 PASS|evidence/A1/|
|REQ-01|A2|A1|T-1798280087754-6ccaffb7|AC-A2 已关单|evidence/A2/|
|REQ-01|A3|A2|T-1798334273160-d2dfba4f|AC-A3 已关单|evidence/A3/|
|REQ-01|A4|A3|T-1798379995655-741a98ca|AC-A4 已关单|evidence/A4/|
|REQ-01|A5|无|T-1798254669712-9c7367bc|AC-A5 已关单 PASS|evidence/A5/|
|REQ-01|A6|无|T-1798254669713-d5f873e3|AC-A6 已关单 PASS|evidence/A6/|
|REQ-01|A7|A6|T-1798280087759-9ebb7489|AC-A7 已关单|evidence/A7/|
|REQ-01|A8|A4|T-1798435858671-9501a617|AC-A8 已关单并合入|evidence/A8/|
|REQ-01|A8R|A2 A3 A4 A8 合并点|T-1798456371906-5ea116e1|AC-A8R 评审通过，签发时待裁决|evidence/A8R/|
|REQ-01|A9|无（CT-04 静态）|T-1798381093958-59975bc3|AC-A9 取证关单，变更待批准|evidence/A9/|
|REQ-01|A9a|A4 + A9 + B6 + 变更单|待冻结|AC-A9a 未验收|evidence/A9a/|
|REQ-01|A9b|A9a + 变更单|待冻结|AC-A9b 未验收|evidence/A9b/|
|REQ-01|A10|A9b + 变更单|待冻结|AC-A10 未验收|evidence/A10/|
|REQ-01|A11|A4 A5 A7 A8 B6|待冻结|AC-A11 未验收|evidence/A11/|
|REQ-01|A11a|A11|待冻结|AC-A11a 未验收|evidence/A11a/|
|REQ-01|A11b|A11|待冻结|AC-A11b 未验收|evidence/A11b/|
|REQ-01|A11c|A11|待冻结|AC-A11c 未验收|evidence/A11c/|
|REQ-02|B1|A1|T-1798280087755-42563be8|AC-B1 已关单|evidence/B1/|
|REQ-02|B2|A1|T-1798280087756-f3a408af|AC-B2 已关单（整改已解决）|evidence/B2/|
|REQ-02|B3|A1|T-1798280087757-895dbc3e|AC-B3 已关单|evidence/B3/|
|REQ-02|B4|无（CT-04 历史）|T-1798381093990-377ace9d|AC-B4 调查关单，历史原件缺失|evidence/B4/|
|REQ-02|B4a|B4 A4 A8|T-1798456371938-19aa1bad|AC-B4a 候选已关单，未合入|evidence/B4a/|
|REQ-02|B5|A5|T-1798280087729-f6feb98e|AC-B5 已关单（仅诊断）|evidence/B5/|
|REQ-02|B5a|B5|T-1798334273140-ce92b12e|AC-B5a 已关单|evidence/B5a/|
|REQ-02|B5a-T|B5a|T-1798472673246-eda140a2 待签发|AC-B5a-T 未验收|evidence/B5a-T/|
|REQ-02|B5b|B5|T-1798334273161-c2ec0ba7|AC-B5b 已关单|evidence/B5b/|
|REQ-02|B5c|B5|T-1798334273166-a07ae03f|AC-B5c 已关单|evidence/B5c/|
|REQ-02|B5d|B5|T-1798334273167-a7d27783|AC-B5d 已关单（整改后通过）|evidence/B5d/|
|REQ-02|B5e|B5a B5b B5c B5d|T-1798383702661-bf92bff1|AC-B5e 首败，待替代收口|evidence/B5e/|
|REQ-02|B5f|B5e 首败|T-1798404583439-33b3a070|AC-B5f 已关单|evidence/B5f/|
|REQ-02|B5g|B5a 至 B5d、B5f|T-1798415526764-81e7bcdb|AC-B5g 见终审投影|evidence/B5g/|
|REQ-02|D1|B5|T-1798334273168-c29cfc76|AC-D1 规划已关单|evidence/D1/|
|REQ-02|B6-P|B4a|T-1798472673248-e0d39df1 待签发|AC-B6-P 未验收|evidence/B6-P/|
|REQ-02|B6|A4 B1 B2 B3 B4 证据问题解决 B5g 通过且 B5e 替代收口 A7 A8|待冻结|AC-B6 未验收|evidence/B6/|
|REQ-02|B7|A11a A11b A11c A10 B6|待冻结|AC-B7 未验收|evidence/B7/|
|REQ-03|C1|无|T-1797300767880-a0067788|AC-C1 已关单|evidence/C1/|
|REQ-03|C2|C1|T-1797249165011-e559c380|AC-C2 未验收|evidence/C2/|
|REQ-03|C2a|C2 + 经核确有差额 + 独立授权|T-1797249165011-e559c380|AC-C2a 未验收|evidence/C2a/|
|REQ-03|C3|C1|T-1797186538480-854078f0|AC-C3 未验收|evidence/C3/|
|REQ-03|C4|C3 B5g 通过且 B5e 替代收口 + 若依赖 SN/FI 则先完成 C2a|T-1797188374438-fcdaa4ec|AC-C4 未验收|evidence/C4/|
|REQ-03|C5|C2a C4 B7 + 独立窗口授权|T-1797186538480-854078f0|AC-C5 未验收|evidence/C5/|
|REQ-03|C6|无|T-1796809247954-b97d410c|AC-C6 未验收|evidence/C6/|
|REQ-03|C7|无|T-1796865992543-9a871154|AC-C7 未验收|evidence/C7/|