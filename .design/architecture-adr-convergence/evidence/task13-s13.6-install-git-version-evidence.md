# Step 13.6 证据：install.py git 版本检查（Req 7.8 / design §14）

任务：T-1796110066832-ef0e7350（S3 snapshot 与 overlay）/ step S-1796110066846-efe68ba0

## 交付物

- `install.py`（修改）：
  - 模块级 `MIN_GIT_VERSION = (2, 36)`（design §14：daemon git 探测依赖
    `rev-parse --path-format=absolute` 与 `--show-object-format`，需 git >= 2.36）；
  - `parse_git_version(output)`：解析 `git version X.Y.Z[.windows.N]` 为
    (major, minor)；非 git 输出 / 缺版本号 / 非数字版本返回 None；
  - `get_git_version()`：运行 `git --version`（参数数组、10s 超时）；git 缺失
    （OSError）、非零退出、输出不可解析均返回 None，不静默降级为满足；
  - `CallWardenInstaller.check_git_version()`：三种结果——满足（打印版本与门禁）、
    过旧（WARN，说明 `--path-format=absolute` / `--show-object-format` 不受支持）、
    缺失（WARN，提示 E_GIT_PROBE_FAILED）；返回 bool；
  - 调用点 1：`install_all()` 在 pip 检查后调用——git 版本不影响 pip 包安装，
    不满足只警告不中断（失败不中断原则）；
  - 调用点 2：`check_status()`（`--check`）在标题后调用；
  - 模块 docstring 设计原则补第 5 条（运行时依赖前置校验）。
- `tests/test_install_git_version.py`（新增，12 测试）：
  MIN_GIT_VERSION 常量、parse（Windows 后缀/纯净/边界 2.36 vs 2.35/垃圾输入）、
  get（成功/非零退出/OSError）、check（满足/过旧/缺失，断言 WARN 与
  E_GIT_PROBE_FAILED 文案）。

## 决策披露

1. **警告而非硬失败**：Req 7.8 要求 installer "verify" git >= 2.36；git 是 daemon
   运行时依赖（repo 识别/snapshot 清单），不是 pip 安装依赖。安装器打印 WARN
   并返回 False，不 `sys.exit`——与"失败不中断"设计原则一致；`--check` 模式
   同样可见状态。
2. **版本比较只取 (major, minor)**：`2.36.0` 与 `2.45.0.windows.1` 等后缀不影响
   门禁判断；`re.match(r"^(\d+)\.(\d+)")` 前缀解析。
3. **i18n 用 default 兜底**：新增消息键
   `cli.messages.install_git_ok / install_git_too_old / install_git_missing /
   install_check_git` 通过 `t(key, default=..., ...kwargs)` 传入，不修改
   i18n 文件（不在本步骤白名单）。
4. **不静默降级**：`get_git_version` 对 git 缺失/异常退出/不可解析输出一律返回
   None，`check_git_version` 视为不满足并警告（与 git_probe 的
   E_GIT_PROBE_FAILED 不静默降级原则一致）。

## 验收

- `python -m py_compile install.py` 通过；
- `python -m pytest tests/test_install_git_version.py tests/test_install_hooks_unified.py -q`
  → **32 passed**（12 新 + 20 现有）；
- 真实环境冒烟：`CallWardenInstaller().check_git_version()` →
  `git 版本 2.55 满足要求（>= 2.36）`，返回 True。

## 提交

- commit：见 `cw_task_commit_ledger.json` 条目 `T-1796110066832-ef0e7350:s13.6`；
- 变更范围：install.py（modified）、tests/test_install_git_version.py（added）、
  本证据文件（白名单外，在 result 披露）。
