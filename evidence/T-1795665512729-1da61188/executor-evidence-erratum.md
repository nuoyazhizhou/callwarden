# Executor 证据订正说明（事后重建 / RECONSTRUCTED）

- **证据性质**：`reconstructed`（事后重建）。本文件**不是** T-1795665512729-1da61188 当时的原始执行回执，不得作为原始 request_id / snapshot_id / hash 来源引用。
- **绑定任务**：`T-1795665512729-1da61188`（已 closed，clireg 卡）
- **订正任务**：`T-1796195965846-db3f324c`（REQ-GOV-ERRATA-CLIREG），step#1 `S-1796195965876-dd0d8a74`
- **重建执行者身份**：`errata-executor-r1` / `errata-executor-r1-i1` / `sess-errata-r1-a22f1df3` / `workbuddy-hy4flash` / `implementer`

## 1. 为何没有当时的原始 executor 证据

1. 原卡执行于 2026-11-26。台账原条目记载：`cw refresh config.py 验收通过（此前 E_PRINCIPAL_WORKSPACE_FORBIDDEN exit 2）`——说明当时 executor 在非 canonical 工作区（worktree）执行治理写/刷新被 daemon 拒绝（exit 2），改到 canonical `c:/git_work/callwarden` 后验收通过。
2. 本目录现有 10 个文件（`acceptance-refresh-config-r1.txt`、`acceptance-workspace-list-r1.txt`、`cli_main_py_at_b663011-r1.txt`、`diff-b663011-r1.patch`、`reviewer-verdict-r1.md`、`reviewer-verdict-r2-evidence.json`、`reviewer-verdict-r2.md`、`reviewer-verdict-r3-evidence.json`、`reviewer-verdict-r3.md`、`reviewer-view-manifest-r1.txt`）**全部为 reviewer 自产**，executor 侧当时未落任何 evidence manifest。
3. 因此：**原始 report request_id、原始 snapshot_id、原始 evidence_hash 均不可得**，本文一律标注 `unavailable`，不编造、不推测、不回填。本文只提供当前可独立复核的派生证据。

## 2. 可独立核验的来源

### 2.1 master 真实交付提交 `git show b663011`

复核命令（canonical 根 `c:/git_work/callwarden`）：

```
git show --no-patch --format="%H%n%an%n%ai%n%s" b663011
```

实测输出摘要：

```
b663011460ea0833beeb42b1de27af26e082013a
nuoyazhizhou
2026-11-26 12:01:03 +0800
fix(cli): 启动注册改为 daemon 权威解析，修复 workspace 分裂行命中
```

```
git show --stat --format="" b663011
 cli/main.py | 21 +++++++++++----------
 1 file changed, 11 insertions(+), 10 deletions(-)
```

### 2.2 孪生事实三条（本次重建实测）

```
git diff b663011 747ab9a70c2433ddfbace5d69dd6c55d3c54134b -- cli/main.py | wc -c
=> 0                                      # 0 字节孪生

git branch -a --contains 747ab9a70c2433ddfbace5d69dd6c55d3c54134b
=>   preq/t7-orphan-archive                # 仅侧分支，无 master

git branch -a --contains b663011
=> * master                               # master 血统（亦含 origin/master 等）

git merge-base b663011 747ab9a70c2433ddfbace5d69dd6c55d3c54134b
=> 21a8e102e374e7b6cc4b86c27a38d883f5cbf3c1
```

结论：原台账把 `747ab9a70c2433ddfbace5d69dd6c55d3c54134b` 登记为 `new_in_master` 失真；master 真实交付提交为 `b663011460ea0833beeb42b1de27af26e082013a`，二者 `cli/main.py` 内容 0 字节差异，但分支归属不同。

### 2.3 验收输出引用（reviewer 自产，但可独立复算）

- `acceptance-refresh-config-r1.txt`（sha256 `3d5131bd35d8cae754d4901dc3dafae0a80bcfd8c0d1d3ba17acb82e6952dd55`）：
  ```
  Refreshed: config.py
  RC=0
  ```
- `acceptance-workspace-list-r1.txt`（sha256 `c526208bfcee2c26a873dfdcd3711822cd29b1123bfa4099be49bd1820ef9334`）：
  ```
  Workspaces (251 total):
  [1193] callwarden [active]
  Path: c:/git_work/callwarden
  [1194] callwarden
  Path: c:/git_work/callwarden
  ```
  验收口径：`1193` 带 `[active]`、`1194` 无 active 标记（archived）；两者同一 canonical 路径，启动注册改为 daemon 权威解析后不再命中 archived 行。
- `diff-b663011-r1.patch`（sha256 `bc400acae15be3697356195a3471022975520d8bc237ea13346106f78778c608`）为 `b663011` 侧 diff 留档。

> 注：以上文件为 reviewer 当时自产，此处仅作**引用与交叉核对**，不冒充 executor 原始回执。

## 3. 验收口径（本次订正任务）

1. `cw_task_commit_ledger.json` 合法可解析（`json.load` PASS：168 顶层键、225 `task_commit_entries`、1 `errata`）。
2. 原 clireg 条目字节不变：`git diff` 对台账为 29 行纯新增、0 删除；erratum 以新增顶层键 `errata` 追加，不触碰 `task_commit_entries`。
3. erratum 条目可检索：`ERR-T-1795665512729-1da61188-20261202-r1`，含 `b663011` 真实交付、`747ab9a` 孪生侧分支、三条判定依据。
4. git 实查孪生事实三条一致：0 字节 diff / 分支归属 / merge-base（见 §2.2）。

## 4. 原始回执不可得声明

| 项目 | 值 |
| --- | --- |
| 原 executor report request_id | `unavailable` |
| 原 executor snapshot_id | `unavailable` |
| 原 executor evidence_hash | `unavailable` |
| 原 executor lease token | `unavailable`（且按纪律不得入证据） |
| 本重建说明生成时间 | 2026-12-02 |

本文件及其配套 `evidence/T-1796195965846-db3f324c/executor-erratum-evidence-manifest.json` 为本轮订正任务新产证据，均如实标注重建性质；任何历史凭证的缺失都不以推测值填补。
