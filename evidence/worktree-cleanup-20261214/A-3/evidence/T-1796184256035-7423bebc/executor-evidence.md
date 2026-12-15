# F-2 执行证据：迁移冻结门禁接线 CI

任务：T-1796184256035-7423bebc（S0 检查点 finding F-2 整改，parent=EPIC T-1796108999469-6b442af4）
执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202 / DeepSeek-V4.1-Flash
worktree：C:\git_work\callwarden-worker\runs\adr-fix-f2（分支 run/adr-fix-f2，基线 run/adr-s0-task1 @ 7ab9f76）

## 缺口

`.github/workflows/` 下 11 个 workflow 均未引用 `scripts/ci/check_migration_freeze.py`，
验收项「迁移冻结门禁在 CI 运行」未达成（verdict V-8410f0d9def0d406707cfb4f finding F-2）。

## 修复（白名单：.github/workflows/**）

在 [.github/workflows/ci.yml] 新增 `migration-freeze-gate` job：

- `python scripts/ci/check_migration_freeze.py --mode no-new`，step 级 `PYTHONUTF8: '1'`；
- 失败即 fail（无 continue-on-error、无退出码吞没）；
- checkout/setup-python 沿用文件内既有 pinned SHA（v4 @11d5960 / v5 @a26af69）；
- job 说明注释含任务溯源与阶段 4 切 zero 模式的口径。

依赖说明：脚本自包含（stdlib 扫描 + 随评审提交的基线清单
`scripts/ci/baselines/python_authority_refs.txt` / `cargo_bins.txt`，分支内已存在），
无需生产库与第三方依赖。任务 desc 中「依赖 run/adr-s0-task1 分支合并后脚本存在」
的前置，通过在本分支（源自 run/adr-s0-task1）上接线满足：脚本与基线均在当前分支
存在，dry-run 通过；无需先合并 master。

## 验证

- 本地 dry-run：`✓ 迁移冻结门禁通过（mode=no-new, ...）`，exit=0；
- yaml.safe_load 语法校验通过，jobs 列表含 migration-freeze-gate（12 jobs）；
- 变更范围核验：`git status` 仅 `.github/workflows/ci.yml`。
- 负路径验证：基线超量时脚本 exit 1（脚本自身单测口径，check_no_new problems → return 1）。
