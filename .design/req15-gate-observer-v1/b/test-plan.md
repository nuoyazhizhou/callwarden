# GATE-B 验收

CLI 参数、格式与退出语义见 interface/contract.md。实现仅标准库；pytest 可用于开发测试。先用固定正例与全部变体制作独立试验，执行器只能从显式输入读取结果。vectors.json 是测试说明和验收预期，生产程序不得读取它或 expected.json。测试可自行创建小型等价样本，不能硬编码样本 ID 与结果。实际 pytest JUnit 用模块级临时用例生成，libtest 使用真实 Rust 临时测试或可追溯脱敏原件，严格区分缺测、错误与业务不符。
在临时相邻目录并列提取 callwarden@4b8ece6d 和 cw-alm 的固定基线/候选，按相同环境先收集两版，再单跑新增差集和全量。python -B -m pytest -p no:cacheprovider tests/test_gate_observer.py --junitxml=<树外新件>，python -B -m pytest -p no:cacheprovider tests --junitxml=<树外另一新件>，python -B tools/check_packages.py。用临时 HOME、USERPROFILE、APPDATA 和宿主目录，不挂载。比较每个失败/忽略名，不能凭总数。固定样例从冻结副本显式传给 CLI；不依赖 A 工作树。一次运行报告只能在新路径创建。故意让临时副本跳过集合差或状态比对时，对应测试要因正确断言变红，编译/收集失败不计。
执行前冻结测试集合、基线与实际解释器。按项目上下文采用 tokenslim run 对应命令，保留完整机器原件。不可用当前开发中的 observer 自证通过，必须独立判据。独立 Tester 按 acceptance-checklist.json 逐条给出原件索引，任何条目未执行或有矛盾不得派裁决。清单只约束本卡交付质量，不改变其他卡状态。
