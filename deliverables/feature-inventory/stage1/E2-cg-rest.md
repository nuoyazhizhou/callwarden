# Stage1 提取：E2-cg-rest

处理文件数：36

## 已处理文件

- .design/architecture-adr-convergence/evidence/cg-d1-runtime-deploy.md
- .design/architecture-adr-convergence/evidence/cg-d1f-deploy-taskdb-authority.md
- .design/architecture-adr-convergence/evidence/cg-d1g-config-root.md
- .design/architecture-adr-convergence/evidence/cg-d1h-rust-config-root.md
- .design/architecture-adr-convergence/evidence/cg-d1i-task-db-home.md
- .design/architecture-adr-convergence/evidence/cg-d1j-single-param-deploy.md
- .design/architecture-adr-convergence/evidence/cg-d1k-python-db-home.md
- .design/architecture-adr-convergence/evidence/cg-d1l-config-home-consumers.md
- .design/architecture-adr-convergence/evidence/cg-d1m-runtime-deploy.md
- .design/architecture-adr-convergence/evidence/cg-d1m-rust-http-manifest-home.md
- .design/architecture-adr-convergence/evidence/cg-d1n-rust-daemon-home.md
- .design/architecture-adr-convergence/evidence/cg-d1o-cli-home.md
- .design/architecture-adr-convergence/evidence/cg-d1p-python-home.md
- .design/architecture-adr-convergence/evidence/cg-d1q-server-home.md
- .design/architecture-adr-convergence/evidence/cg-d1r-handler-home-dedup.md
- .design/architecture-adr-convergence/evidence/cg-g1-gix-baseline.md
- .design/architecture-adr-convergence/evidence/cg-g2-gix-probe-cutover.md
- .design/architecture-adr-convergence/evidence/cg-g3-gix-object-read.md
- .design/architecture-adr-convergence/evidence/cg-g4-gix-history-diff.md
- .design/architecture-adr-convergence/evidence/cg-g4f-staging-defect-fix.md
- .design/architecture-adr-convergence/evidence/cg-g5-cli-python-git.md
- .design/architecture-adr-convergence/evidence/cg-g6a-git-read-rpc.md
- .design/architecture-adr-convergence/evidence/cg-g6b-diff-capability.md
- .design/architecture-adr-convergence/evidence/cg-g6c-python-git-convergence.md
- .design/architecture-adr-convergence/evidence/cg-g6d-gix-status.md
- .design/architecture-adr-convergence/evidence/cg-g6e-git-status-rpc.md
- .design/architecture-adr-convergence/evidence/cg-g6f-bootstrap-git-convergence.md
- .design/architecture-adr-convergence/evidence/cg-g6g-diff-rpc-convergence.md
- .design/architecture-adr-convergence/evidence/cg-g6h-worktree-drift-archive.md
- .design/architecture-adr-convergence/evidence/cg-g6i-rename-detection.md
- .design/architecture-adr-convergence/evidence/cg-g6j-log-porcelain.md
- .design/architecture-adr-convergence/evidence/cg-g6j-similarity-comparison.md
- .design/architecture-adr-convergence/evidence/cg-g6k-git-repo-split.md
- .design/architecture-adr-convergence/evidence/cg-r1-rust-196-upgrade.md
- .design/architecture-adr-convergence/evidence/cg-r1d-runtime-deploy-rollback.md
- .design/architecture-adr-convergence/evidence/cg-r1s-dirty-worktree-gate.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| 任务权威切库（daemon.json 声明 task_db_path=governance.db，治理读面切到独立治理库） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1f-deploy-taskdb-authority.md | 部署后只读取证：tasks=1961、bindings=2161、workspace 由 #1 变 #36，非数据丢失 |
| 部署脚本 daemon 默认配置根去硬编码（统一 CALLWARDEN_HOME > USERPROFILE > HOME，全缺失 fail-closed） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1g-config-root.md | refresh_shared_runtime.ps1 + daemon_autostart.py 两侧统一；pytest 36 passed/1 skipped；三变量全缺失时 throw |
| Rust daemon 裸启动默认配置根（CW_DAEMON_DATA_ROOT > CALLWARDEN_HOME/.callwarden/daemon > 平台默认） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1h-rust-config-root.md | 任务 T-1796426619683-234e9728 已 closed（cg-d1m 部署收尾清单确认）；默认路径测试 |
| 权威任务库默认路径复用 user_home_root() | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1i-task-db-home.md | 任务 T-1796427840487-60dd7ab0 已 closed（cg-d1m 部署收尾清单确认）；task_db 默认值测试 |
| 部署脚本维护窗口单参数化（单参数 -TaskId 默认授权，原因自动生成落 maintenance.json） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1j-single-param-deploy.md | 部署证据 08:45:53Z 确认维护原因+来源落 maintenance.json（runtime 4e0c894） |
| Python db 模块（USER_HOME/CALLWARDEN_DIR/DB_PATH）统一 home root | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1k-python-db-home.md | 任务 T-1796428944722-7d63cafc 已 closed（cg-d1m 部署收尾清单确认）；db_base 路径一致性测试 |
| Python 配置路径消费方（config 常量与 bridge/shadow 消费者）统一 home root | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1l-config-home-consumers.md | 任务 T-1796430014001-b1a67b39 已 closed（cg-d1m 部署收尾清单确认）；config 路径一致性测试 |
| Rust HTTP daemon manifest 目录默认根复用 user_home_root() | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1m-rust-http-manifest-home.md | 任务 T-1796431338851-e7a05d5c 已 closed；部署验证 manifest 落点更新于 09:11:13，修复路径命中生产 home |
| HOME_ROOT 统一系列 runtime 部署落地（D1F/H/I/K/L/M，runtime 13ce667） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1m-runtime-deploy.md | status=passed、rollback=false；切换后 smoke tests 58 passed；遗留 D1N-O-P-Q-R 后续修复 |
| Rust daemon 默认路径统一 home root（隔离残留修复 A） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1n-rust-daemon-home.md | 12 个 handler 默认 user_home_root()；4 个既有失败锁与 D1N 记录一致 |
| Rust CLI/bin + 部署脚本统一 home root（隔离残留修复 B） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1o-cli-home.md | cw.exe/cw-client.exe 路径+部署脚本隔离根支持；既有失败锁不变 |
| Python CLI/db 消费方统一 CALLWARDEN_DIR（隔离残留修复 C） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1p-python-home.md | cli/cw.py 8 处+db 层+安装器+config；pytest 354 passed/3 skipped |
| Python server 薄客户端统一 CALLWARDEN_DIR（隔离残留修复 D） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1q-server-home.md | agent_session/host_process_registry/daemon_config/daemon_autostart 四落点；新探针 7 passed |
| daemon handlers home 解析去重并 trim（隔离残留修复 E，12 处收敛） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1r-handler-home-dedup.md | 12 文件 +3/-7；cargo check 通过；cargo test 2284 passed/4 failed（既有失败锁） |
| HOME_ROOT 统一系列首次 runtime 部署（暴露并修复 CG-G4F 缺陷，49ca6d6） | 已实现 | .design/architecture-adr-convergence/evidence/cg-d1-runtime-deploy.md | status=passed、rollback=false；smoke tests 59 passed |
| 引入 gix 依赖 + git_repo 只读探针模块（零调用点） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g1-gix-baseline.md | 8 tests passed；CI 侧体积门禁通过；MSRV pin 遗留（后由 CG-R1 解除） |
| daemon git 元数据探针切进程内 gix（5 处调用点替换） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g2-gix-probe-cutover.md | 代码+单测+体积交付；本卡不部署 runtime（挂 CG-R1-D 之后），部署后 RSS/conhost 取证遗留 |
| 快照构建对象读取切 gix（resolve_tree/list_tree/read_blobs 替换 rev-parse/ls-tree/cat-file） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g3-gix-object-read.md | 30+9 用例通过；快照重建实测 36777 文件；overlay.rs git status 与 G4/G5 留后续（后由 CG-G6D/E、G4、G5 完成） |
| 历史/diff/归属切 gix（log_with_changes、last_change_per_path、changed_paths_between） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g4-gix-history-diff.md | 39 用例通过；合并提交解析缺陷顺带修复；§9 更正：选择性暂存缺陷由 CG-G4F 修复 |
| HEAD 编译失败修复（exec_git_blame/exec_codeowners 选择性暂存缺陷，P0） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g4f-staging-defect-fix.md | 提交 49ca6d6，代码+测试+证据同交 |
| CLI + Python 侧 git 子进程收敛（Rust CLI 3 处替换 + Python HEAD 探测纯文件化） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g5-cli-python-git.md | CLI 测试 8/8、CLI e2e 25/25、Python 55/55；遗留剩余子进程清单 |
| 剩余 git 子进程收敛（db_git/db_impact/db_ownership/task_snapshot/daemon_client 及 git show --stat、cli/task.rs git status 等） | 部分实现 | .design/architecture-adr-convergence/evidence/cg-g5-cli-python-git.md | Python 侧后续由 CG-G6A-G6G 交付收敛；cli/task.rs git status、git show --stat 未见后续交付证据；HEAD~1 回退分支为有意保留 |
| daemon git 只读 RPC 端点族（git.log/git.last_change/git.numstat/git.merge_base/git.changed_paths/git.commit_numstat/git.changed_line_ranges） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6a-git-read-rpc.md | 41 用例全通过；Python git 子进程收敛至 RPC（保留子进程回退）；已知偏差披露 |
| gix diff 能力（blob-diff feature）+ git.file_diff RPC | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6b-diff-capability.md | 51 用例通过；file_diff 二进制/截断/不可见字符边界与 git 一致；嵌入 NUL 文件边界披露 |
| Python 侧 git 子进程收敛到 daemon RPC（db_git/db_impact/task_snapshot/daemon_client） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6c-python-git-convergence.md | 60/60 pytest；import 整改 7 处+测试误植 4 处；deploy 88d526e + 回滚演练通过 |
| gix 进程内 worktree status（worktree_status，覆盖 MM/删除/新增/untracked/add-N/忽略/空格路径） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6d-gix-status.md | 7 用例含与 git porcelain 逐行对拍；集成到 git.status |
| git.status RPC（porcelain_lines）+ Python db_bootstrap 接入 | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6e-git-status-rpc.md | 60 用例通过；生产 daemon 实测 method_not_found 消失 |
| bootstrap git 收敛（HEAD 纯文件读取 + status 优先 RPC、异常回退子进程） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6f-bootstrap-git-convergence.md | 23+55+96 passed；本卡部署被脏树门禁阻断（146 项），后由 CG-G6H 解阻并实测 585 行零回退 |
| diff 子进程收敛（git.name_status/git.worktree_diff/git.file_diff 进程内 gix RPC） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6g-diff-rpc-convergence.md | 62 用例通过；部署 runtime 20261205-170758；真实工作区对拍一致；rename 检测缺失由 CG-G6I 补齐 |
| 共享工作树 rustfmt 漂移归档（269 项 tracked 漂移归档至 wip/rustfmt-drift-20261205） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6h-worktree-drift-archive.md | 归档提交 5367588（merge-base 321d9d9）；289 项未跟踪产物按用户决策保持不动 |
| 脏树归零后 runtime 部署解阻 + git.status 端到端对拍 | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6h-worktree-drift-archive.md | 部署成功 d6869af；git.status 与 git 完全一致（hash d15768743290006f）；CG-G6F 不再回退子进程（585 行，_run_git_count 0） |
| 统一 rustfmt 配置（跨 1.93/1.96 工具链） | 未开发 | .design/architecture-adr-convergence/evidence/cg-g6h-worktree-drift-archive.md | 尝试失败留档：跨版本链接失败（Rust 1.95 链接器 PDB 报错，gix-build 2.x 需 1.96+）；1.96 已在主树 pin，方案未采用 |
| rename 检测增强（name_status old_path/score、worktree_diff 精确配对、file_diff --find-renames、Python old_path 映射） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6i-rename-detection.md | 提交 891ecb5；部署 runtime 20261205-180754；已知偏差披露（相似度语义差异、similarity index 行缺失） |
| log_with_changes rename 检测（FileChange old_path/score、R 状态） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6j-log-porcelain.md | 65+62 用例通过；部署 runtime 20261205-192553（eac6c54）；对拍 100% 配对一致 |
| porcelain R 状态 old -> new 解析保留 old_path | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6j-log-porcelain.md | 高位/低位 status 8 形态覆盖 |
| daemon git.status 输出 R 状态 rename 信息 | 未开发 | .design/architecture-adr-convergence/evidence/cg-g6j-log-porcelain.md | 遗留：仍 --no-renames，文档建议另开卡；git_file_changes 表无 old_path 列（设计取舍） |
| worktree_diff 相似度重命名配对（score 输出、gix/git 分值对拍） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6j-similarity-comparison.md | 71 用例通过；部署 runtime 20261205-202934（27e4832）；对拍通过 |
| git_repo.rs 行数超限拆分（技术债 T-1796474504501-30dd8620） | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6j-similarity-comparison.md | 由 CG-G6K 完成（cg-g6k 证据：3353 行拆为 1079/1395/975） |
| git_repo.rs 按职责拆分三模块（repo/history/diff），RPC 契约字节级不变 | 已实现 | .design/architecture-adr-convergence/evidence/cg-g6k-git-repo-split.md | 46 用例全通过；daemon 启动+task+git RPC 正常 |
| Rust 工具链升至 1.96.0 + rust-toolchain.toml + rust-version 声明 + MSRV pin 解除 | 已实现 | .design/architecture-adr-convergence/evidence/cg-r1-rust-196-upgrade.md | 任务 T-1796390706256-64385a3c 已 closed；release 构建通过、8 tests passed；parking_lot 双版本遗留披露 |
| 1.96.0 runtime 部署上线 | 部分实现 | .design/architecture-adr-convergence/evidence/cg-r1d-runtime-deploy-rollback.md | 部署执行技术成功但触发 ADR-S3 切库副作用，按用户裁决回滚到 1.93.1，目标未达成；主树已 pin 1.96（cg-g6h §5），后续 G6 系列部署实际以 1.96 构建落地 |
| 部署脚本脏工作树 fail-closed 门禁（AllowDirtyWorkTree + 原因 + evidence 可审计） | 已实现 | .design/architecture-adr-convergence/evidence/cg-r1s-dirty-worktree-gate.md | 6 场景回归验证通过；干净树放行分支未实跑（有单条件说明）；未改「从工作树构建」现状 |
