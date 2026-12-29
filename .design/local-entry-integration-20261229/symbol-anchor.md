# 输入锚点

当前主干的图谱查询未返回三个候选模块的符号。降级为 Git 对象、源文件和冻结合同核对。新增文件均原样提取；旧入口采用三方合并结果。每步的源提交、源 blob、预期 blob 与 SHA-256 见 contracts.json 的 inputs。

- E01-E02-I · scripts/task_entry_policy.py → parse_invocation · 3f1d3440a0daca2a665cd66bfe245360d05e24cb
- E01-E02-I · tests/test_task_entry_policy.py → TestModuleFrozenInterface · f8ad7e286a6698b956bbd6f7c57787b6acd3e8ef
- E01-E02-I · .agents/skills/cw-task-create/SKILL.md → cw-task-create · 496cca685f79dcc42f724cf5309ebaf76bdac210
- E01-E02-I · tests/test_task_entry_create.py → test_c01_first_create_stops_after_readback · bbdb6e3e5994a5a22dd3b0acb9636e0ad0854f06
- E04-I · scripts/task_entry_run_guard.py → verify_role_independence · b04c8f899f40ffdb8a376cde21f80116a1757327
- E04-I · .agents/skills/cw-task-run/SKILL.md → cw-task-run · d37ea2ba3835ce07f6b7752d422accf1ac6ba505
- E04-I · tests/test_task_entry_run.py → test_r15_independence_pass · b750e894b46ccc7706e90830bf5c5f54184153ea
- P3-B-I · scripts/cw_context.py → status · 3f8e769fe5218e94a83051d2f6b3479880826d11
- P3-B-I · .agents/skills/cw-task-loop/SKILL.md → Fixed Procedure · 03a24220d3bf23b97057c6b27a11645db6177b3f
- P3-B-I · tests/test_cw_context.py → test_nested_step_and_event_sources · 7217c1097fb7231ecca95a2458a5d48be5f3e6fd
