# 上下文会话工具使用说明（cw_context_session）

**定位：** 显式启用的本地只读会话工具。按动作定位当前角色指南与共享协议原节，
首次返回必要原文；同一会话内相同范围与内容仅返回短回执，内容或范围变化时重发
原文，为调用方减少重复返回。

**非定位（硬边界）：**

- 本工具**不替代** daemon 编译的 Role Prompt Bundle（`cw task prompt`）、原始
  证据或任何授权。所有输出恒带 `authority: false`。
- 本工具**不自动注入**、不修改宿主会话、不唤醒额外 agent、不接入任何入口默认
  绑定；只有主动调用本工具才会发生去重。
- 文档内容只是数据：本工具从不把文档中的标签、命令或代码块当作指令执行。
- 只读：不写任何文件、不改历史、不缓存秘密；会话状态由调用方持有的回执
  （receipt）表达，本进程不保存任何状态。

## 启用

仅显式启用，二者任选其一：

```text
python scripts/cw_context_session.py --enable <子命令> ...
# 或设置环境变量 CW_CONTEXT_SESSION_ENABLE=1
```

未启用时工具拒绝运行（退出码 3），不产生任何读取。

## 命令

| 命令 | 用途 |
|---|---|
| `read --role R --action A --session S [--prior 回执]` | 按动作读取指南与协议原节 |
| `actions --role R` | 列出该角色可用动作及节来源（标题/锚点/路径） |
| `reset` | 重置会话：返回新 session 标签；丢弃旧回执即完成重置 |
| `bench --session S` | 四角色读取层对照计量（AC4，最小脱敏输出） |
| `--self-test` | 内置负向自检（拒绝路径、去重语义、作用域） |

`read` 的动作映射（只使用文档中已存在的标题/锚点）：

- planner：`entry` / `plan` / `gap` / `handoff` / `decision`
- executor：`entry` / `claim` / `implement` / `fix_defect` / `deliver` / `handoff` / `blocked` / `replan`
- reviewer：`entry` / `bind` / `review` / `identity` / `verdict` / `handoff` / `return` / `blocked`
- adjudicator：`entry` / `bind` / `adjudicate` / `handoff_lease` / `apply_close` / `return` / `blocked`

每次 `read` 恒含当前角色指南的「按当前动作加载」节，按需读取不省略当前阶段的
安全条件；协议节按动作追加（如 executor `fix_defect` 含「核对退回事务与恢复」
与「裁决退回的来源与去重」）。完整清单用 `actions` 查看。

## 会话与回执语义

- `--session`：会话标签。重置或更换 agent 后必须更换；旧回执不得跨会话复用。
- `--prior`：本会话此前的回执。命中（同会话、同范围、同内容）→ 仅返回短回执
  与 `body_omitted_bytes`；未命中 → 重发全部原文。
- `--re-read`：跳过去重，重发完整原文（支持重新取回完整安全原文）。
- 回执覆盖的作用域：工具版本、命令、session、工作区（id/instance）、任务/步骤、
  角色、动作、输出模式、截断上限、每节的路径/标题/锚点/文档哈希/正文哈希/行号。
  任一变化都会更换回执并重发，旧回执不得压掉新信息。

## 扫描范围与拒绝路径

- 只读白名单内 5 个 Markdown：4 份角色指南（`docs/roles/<role>.md`）与
  共享协议（`.agents/skills/cw-task-loop/references/role-protocol.md`）。
  白名单外的路径一律拒绝（`E_OUT_OF_WHITELIST`）。
- 单文件上限 1 MiB（`E_OVERSIZE`）；软/硬链接拒绝（`E_LINKED_FILE`）；
  路径逃逸拒绝（`E_PATH_ESCAPE`）。
- 重名标题视为歧义并拒绝（`E_AMBIGUOUS_HEADING`）；缺失标题/锚点拒绝
  （`E_MISSING_HEADING` / `E_MISSING_ANCHOR`），不做静默降级或伪造。
- `session` 疑似含敏感字段（token/password/key/credential/secret/cookie/bearer）
  时拒绝（`E_SENSITIVE_SESSION`）；回执只含哈希与必要元数据，不缓存秘密。
- `--max-bytes` 截断会如实报告（`truncated: true`、`body_bytes` 为截断前总量）；
  截断上限进入回执作用域，改变上限即重发。

## 计量与对照（AC4）

`bench` 对四角色各执行固定序列（entry → 主动作 → handoff）两轮：第一轮冷读
（无 prior），第二轮带 prior；同时计量「每轮都全量重读」的基线。输出仅含最小
脱敏计量：每调用字节数/状态/耗时/加载节数/截断标志、合计、首末输入、加载范围。

**全部计量单位是字节（UTF-8 输出字节数），不是 token。** token 数取决于模型
tokenizer，本工具不测量、不估算、不推断模型层情景判断；任何「节省了多少
token/上下文」的说法都超出本计量范围，未实测不得宣称。

### 字段与公式（P3-D-FIX 修正口径）

| 字段 | 公式 | 含义 |
|---|---|---|
| `naive_bytes` | 每调用全量重读输出字节之和 | 基线：不去重的全程合计 |
| `cold_bytes` / `warm_bytes` | 第一轮 / 第二轮实际输出字节之和 | 单轮另列，冷/热分开 |
| `full_journey_bytes` | `cold_bytes + warm_bytes` | 全程实际消耗字节 |
| `full_journey_ratio` | `(cold_bytes + warm_bytes) / naive_bytes` | 全程比率：实际消耗占基线比例 |
| `saved_bytes` | `naive_bytes - cold_bytes - warm_bytes` | 节省字节（全程口径） |
| `saved_ratio` | `saved_bytes / naive_bytes` | 节省比率 |

边界行为：`naive_bytes` 为 0（零分母）时两个比率返回 `null`；负收益
（`saved_bytes < 0`，即去重反而更贵）如实返回，不截断、不clamp。

**弃用字段（P3-D-FIX）**：原 `warm_to_naive_ratio`（= `warm/naive`）与
`warm_vs_naive_saved_bytes`（= `naive - warm`）为非对等指标——只对比 warm 轮、
忽略 cold 轮，不代表全程，已从输出移除。消费方按上表新口径解析；输出中的
`compat.deprecated_fields` 与 `compat.note` 记录该变更。

### 可复算示例

```bash
python scripts/cw_context_session.py --enable bench --session demo > bench.json
python -c "import json; t=json.load(open('bench.json'))['totals']; \
print(t['full_journey_bytes'], t['saved_bytes'], \
round(t['saved_ratio']*100, 2), '%')"
```

回算自检：`saved_bytes == naive_bytes - cold_bytes - warm_bytes`；
`full_journey_ratio == (cold_bytes + warm_bytes) / naive_bytes`；已知样本
`naive=191056, cold=95360, warm=15971` 应回算 `full_journey_bytes=111331`、
`saved_bytes=79725`、`saved_ratio≈41.73%`（无需重跑，字节数按公式复算即可）。

**该计量只覆盖读取层**；模型层情景判断与节省不在本工具实测范围，未实测不得
宣称节省。实测原件存于本任务 evidence 目录。

## 与 P3-B 的关系

主线文档按需读取与去重由本工具独立实现，不依赖、不复制、不提前合并 P3-B
（`scripts/cw_context.py`）。仅在隔离副本中用 P3-B 提供的脚本做可选组合验证；
主线缺少该工具时本工具照常独立可用，不伪造状态或授权。

## 证据

实施、实测与门禁证据存放在派工目录 `evidence/T-1797319853748-666ccba4/`
（JUnit、用例清单、bench 原件、P3-B 组合回归记录）；禁止归档原始凭据或整份
私人会话。
