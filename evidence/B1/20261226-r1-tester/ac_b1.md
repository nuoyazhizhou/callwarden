# AC-B1 六条件判据 · Tester 同版独立验收取证

- dispatch_id: DSP-B1-FIX-20261226-01-TEST1
- task_id: T-1798280087755-42563be8 · step S-1798280238201-549cf244
- 冻结合同: CT-01 B1（contracts.md:353-367），AC-B1 条款 1-3
- 角色: tester（无治理身份，只读验收，不 claim/report/verdict/handoff）
- 结论: **六条件全 PASS，实红为零，验收通过**

## 验收环境（同版冻结）

- 候选树: C:/git_work/cw-b1-iso/callwarden（detached，HEAD=b0f78425712ee4cf9cd11af5ed39b732f3cf8d7f，工作树干净，只读）
- 基线: 020d8a49；候选 diff 仅 tests/test_http_compat_read_cutover.py +5/-1（tool_capture(name=None, meta=None)，无 **kwargs）
- 候选文件 sha256: 4660086a0dcf74d2d074de2abd9ca0da17bc80163b9f50aaab92cf6a888a4558（与 executor manifest 登记值一致 → 同版确认）
- python: C:/Python314/python.exe（3.14.3, pytest 9.0.2）；CW_TEST_MODE=1；PYTHONPATH=C:/git_work/cw-b1-iso;…/tests（importlib 模式下 w3_live 导入 conftest 依赖的 _w3_harness，conftest 零改动）
- 剥离环境变量: CW_DAEMON_BIN / CALLWARDEN_HOME / CALLWARDEN_WORKSPACE / CALLWARDEN_DAEMON_ENDPOINT / CW_DAEMON_ENDPOINT（另剥 CW_DAEMON_HTTP_ENDPOINT）
- w3_live 实测二进制: 树内 rust_ext/target/release/cw-daemon.exe，sha256=2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f（与登记值一致，t03 日志实证）

## 复跑结果

- 逐名 4 用例（AC-B1 条款 2 指定的 4 个目标用例）: **4 passed**，exit 0（t01_named_4cases.log）
- 全文件（冻结命令原文，AC-B1 条款 4）: **10 passed**，exit 0（t02_full_file.log）
- -v -s 复跑: 10 passed，harness 两行实测 cw-daemon.exe 路径与 sha256 一致，w3_live 三项为真实隔离 daemon 进程、**无跳过无回落**（t03_full_file_verbose.log）

## 六条件逐条判定

| # | 条件 | 判定 | 证据指针 |
|---|------|------|----------|
| ① | 命令真实执行 | PASS | t01/t02/t03/t04 日志均为本 tester 在候选树同版实跑产物（python -u -m pytest，exit 0 落盘） |
| ② | 同版代码 | PASS | 候选 HEAD=b0f78425（git rev-parse）；候选文件 sha256=4660086a… 与 executor manifest 登记值一致；diff 仅白名单内 +5/-1 |
| ③ | 原始输出在档 | PASS | t01_named_4cases.log / t02_full_file.log / t03_full_file_verbose.log / t04_negative.log（本目录，普通文件，哈希见 manifest） |
| ④ | 正负例齐备 | PASS | 正向：4 逐名 + 全文件 10 passed；负向：tester 独立 5 项（t04_negative.log）——未知关键字 TypeError、伪路由注入检出+真实模块干净、daemon 缺失 fail-closed E_HTTP_MANIFEST_MISSING 无 get_db 回落 |
| ⑤ | 无跳过/回落 | PASS | t03 harness 实证真实树内 daemon 进程（sha256 一致）；负向 neg3 实证无 SQLite 回落（模块无 get_db 门面）；全文件 10 passed 零 skipped/xfailed |
| ⑥ | 结论可由证据复现 | PASS | 复跑命令、env、exit code、原始输出全部在档；六条件与 AC-B1 条款 1-3 逐条对应可复核 |

## AC-B1 条款对照

- 条款 1（真实装饰器调用为输入、显式兼容 name 与 meta、保留函数名映射与路由断言）: tool_capture(name=None, meta=None) 显式双参；neg2 实证 plain/meta/name 三形式均注册原函数（t04）。
- 条款 2（先复现 TypeError；逐名复验 4 用例；全文件含 w3_live 三项）: 修复后 4/4 passed、全文件 10/10 passed（t01、t02、t03）。
- 条款 3（未知关键字仍拒绝、禁 **kwargs；伪路由/错误路由/daemon 缺失检出或失败关闭；禁 SQLite 回落、禁跳过真实进程、禁改产品注册）: neg1 TypeError 实证无 **kwargs 吞参；neg2 伪路由注入被源码断言检出且真实模块干净；neg3 fail-closed E_HTTP_MANIFEST_MISSING 且无 get_db；w3_live 真实进程实证（t03）。

## 负例明细（tester 自做，独立脚本 scripts/tester_negative_checks.py）

1. neg1_signature: params=['name','meta']，VAR_KEYWORD=False —— PASS
2. neg1_unknown_kw: TypeError: …got an unexpected keyword argument 'bogus_kw' —— PASS（未吞参）
3. neg2_pseudo_route_injected_detected: 注入 _call_daemon_rpc 的 evil_tool 源码断言必命中 —— PASS
4. neg2_real_modules_clean: 真实两模块全部工具体无伪路由符号 —— PASS
5. neg3_fail_closed: DaemonRemoteError code=E_HTTP_MANIFEST_MISSING，无 get_db 门面 —— PASS

合计 5/5 PASS（t04_negative.log）。

## 与既有证据的关系（只读参考，未复述）

- executor evidence/B1/20261226-r1/manifest.json（sha256 71b5b709…）: 本 tester 同版复跑与其 r4/r5 轮结论一致（10 passed）。
- reviewer evidence/B1/20261226-r1-review/（verdict V-072ddeda… pass，r04 同版复跑 4+10 passed、r05 独立负向 7/7）: 本 tester 独立复跑与负向取证结果一致，无冲突。
- 相邻缺陷（reviewer 定性的 tests/test_query_stats_rpc_http.py 12 failed，白名单外、另立卡）非本卡范围，本验收未触碰。

## 未决

- 无。AC-B1 六条件全 PASS，无实红。
