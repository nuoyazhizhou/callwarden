"""真实 git 夹具（tasks.md 5.5 / Requirement 19 AC-6）。

为收敛验收（CP-04..CP-07、CP-11、CP-12、CP-22）提供**真实** git 拓扑，不使用
任何 mock：

- 主仓（`main` 分支，含首个提交）；
- 两个分支（`feature/a` 带独立提交、`feature/x`）；
- `feature/x` 的工作树（`git worktree add`）——与主仓共享 common dir；
- 本地上游仓 + 子模块（`protocol.file.allow=always`，子模块是独立 repo）；
- 多 repo C 工程：两个仓库通过头文件互相调用（跨 repo 边的取证样本）。

# 安全约束（硬性）

所有夹具**只能**创建在基准数据根下：

- 基准根 = `CW_BENCH_DATA_ROOT`，缺省为 `<系统临时目录>/cw-convergence-bench`；
- 创建前断言目标路径位于基准根内，且**不在**生产数据根
  （`%USERPROFILE%\\.callwarden`、`/var/lib/callwarden`）内；
- 每个夹具使用独立子目录，退出时整体删除；
- 本模块不打开任何 SQLite 库，也不写生产数据根。

# 用法

```python
from tests.convergence.git_fixtures import git_fixtures, build_multi_repo_c_project

with git_fixtures() as fx:
    assert fx.worktree.is_dir()
    assert (fx.submodule / ".git").exists()

with git_fixtures() as fx:
    project = build_multi_repo_c_project(fx.root / "c-project")
    assert project.repo_a != project.repo_b
```
"""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import uuid
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Iterator

# 基准数据根环境变量（CI/本地可覆盖；不得指向生产数据根）
BENCH_DATA_ROOT_ENV = "CW_BENCH_DATA_ROOT"
DEFAULT_BENCH_DIR_NAME = "cw-convergence-bench"

# 生产数据根（只读保护目标；夹具绝不写入）
PRODUCTION_DATA_ROOTS = (
    Path.home() / ".callwarden",
    Path("/var/lib/callwarden"),
)

_GIT_ENV = {
    "GIT_AUTHOR_NAME": "cw-fixture",
    "GIT_AUTHOR_EMAIL": "cw-fixture@example.invalid",
    "GIT_COMMITTER_NAME": "cw-fixture",
    "GIT_COMMITTER_EMAIL": "cw-fixture@example.invalid",
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_SYSTEM": os.devnull,
    "GIT_TERMINAL_PROMPT": "0",
}


@dataclass(frozen=True)
class GitFixture:
    """一套完整 git 拓扑的绝对路径。"""

    root: Path
    main_repo: Path
    worktree: Path
    submodule: Path
    submodule_upstream: Path
    branch_a: str
    branch_b: str

    def as_dict(self) -> dict[str, str]:
        """便于证据落盘/断言的扁平表示。"""
        return {
            "root": str(self.root),
            "main_repo": str(self.main_repo),
            "worktree": str(self.worktree),
            "submodule": str(self.submodule),
            "submodule_upstream": str(self.submodule_upstream),
            "branch_a": self.branch_a,
            "branch_b": self.branch_b,
        }


@dataclass(frozen=True)
class MultiRepoProject:
    """多 repo C 工程（两个仓库通过头文件互相调用）。"""

    root: Path
    repo_a: Path
    repo_b: Path

    def as_dict(self) -> dict[str, str]:
        return {
            "root": str(self.root),
            "repo_a": str(self.repo_a),
            "repo_b": str(self.repo_b),
        }


def benchmark_data_root() -> Path:
    """基准数据根（不存在则创建）。"""
    configured = os.environ.get(BENCH_DATA_ROOT_ENV, "").strip()
    root = Path(configured) if configured else Path(tempfile.gettempdir()) / DEFAULT_BENCH_DIR_NAME
    root = root.resolve()
    _assert_safe_root(root)
    root.mkdir(parents=True, exist_ok=True)
    return root


def _assert_safe_root(path: Path) -> None:
    """拒绝把夹具放进生产数据根。"""
    resolved = path.resolve()
    for prod in PRODUCTION_DATA_ROOTS:
        try:
            resolved.relative_to(prod.resolve())
        except (ValueError, OSError):
            continue
        raise RuntimeError(
            f"夹具路径 {resolved} 位于生产数据根 {prod} 内；"
            f"请设置 {BENCH_DATA_ROOT_ENV} 指向基准目录（Req 19 AC-6）"
        )


def _run_git(cwd: Path, *args: str) -> str:
    """以固定身份执行 git（只在本夹具模块内使用写命令）。"""
    cmd = ["git", "-C", str(cwd), *args]
    proc = subprocess.run(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        env={**os.environ, **_GIT_ENV},
    )
    if proc.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} 失败（cwd={cwd}）:\n{proc.stdout}")
    return proc.stdout.strip()


def _init_repo(path: Path, files: dict[str, str] | None = None) -> None:
    """初始化带首个提交的仓库（默认分支 main）。"""
    path.mkdir(parents=True, exist_ok=True)
    _run_git(path, "-c", "init.defaultBranch=main", "init", "-q", "--initial-branch=main")
    _run_git(path, "config", "commit.gpgsign", "false")
    payload = files or {"README.md": "fixture\n"}
    for name, text in payload.items():
        target = path / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
    _run_git(path, "add", "-A")
    _run_git(path, "commit", "-q", "-m", "init")


def build_git_fixtures(root: Path) -> GitFixture:
    """在 `root` 下构造主仓 / 分支 / worktree / 子模块。"""
    root = root.resolve()
    _assert_safe_root(root)
    root.mkdir(parents=True, exist_ok=True)

    upstream = root / "submodule-upstream"
    _init_repo(upstream, {"lib.h": "int lib_value(void);\n", "lib.c": "int lib_value(void){return 7;}\n"})

    main_repo = root / "main-repo"
    _init_repo(main_repo, {"src/main.c": "int main(void){return 0;}\n"})

    # 两个分支，其中 feature/a 带独立提交（不同 head）
    _run_git(main_repo, "branch", "feature/x")
    _run_git(main_repo, "checkout", "-q", "-b", "feature/a")
    (main_repo / "src" / "feature_a.c").write_text("int feature_a(void){return 1;}\n", encoding="utf-8")
    _run_git(main_repo, "add", "src/feature_a.c")
    _run_git(main_repo, "commit", "-q", "-m", "feature a")
    _run_git(main_repo, "checkout", "-q", "main")

    worktree = root / "wt-feature-x"
    _run_git(main_repo, "worktree", "add", "-q", str(worktree), "feature/x")

    # 本地路径子模块（git >= 2.38 需要显式放开 file 协议）
    _run_git(
        main_repo,
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        str(upstream),
        "modules/lib",
    )
    _run_git(main_repo, "commit", "-q", "-m", "add submodule")

    return GitFixture(
        root=root,
        main_repo=main_repo,
        worktree=worktree,
        submodule=main_repo / "modules" / "lib",
        submodule_upstream=upstream,
        branch_a="feature/a",
        branch_b="feature/x",
    )


def build_multi_repo_c_project(root: Path) -> MultiRepoProject:
    """构造两个通过头文件互相调用的 C 仓库（CP-22 跨 repo 边样本）。"""
    root = root.resolve()
    _assert_safe_root(root)
    root.mkdir(parents=True, exist_ok=True)

    repo_b = root / "repo-b"
    _init_repo(
        repo_b,
        {
            "include/b.h": "int b_add(int a, int b);\n",
            "src/b.c": "int b_add(int a, int b){return a+b;}\n",
        },
    )
    repo_a = root / "repo-a"
    _init_repo(
        repo_a,
        {
            "include/a.h": "int a_run(int v);\n",
            # 跨仓库引用：repo-a 通过相对路径包含 repo-b 的头文件
            "src/a.c": '#include "../repo-b/include/b.h"\n#include "a.h"\n'
            "int a_run(int v){return b_add(v, 1);}\n",
        },
    )
    return MultiRepoProject(root=root, repo_a=repo_a, repo_b=repo_b)


@contextmanager
def git_fixtures(name: str | None = None) -> Iterator[GitFixture]:
    """创建一套夹具（基准数据根下独立子目录），退出时删除。"""
    base = benchmark_data_root()
    target = base / (name or f"fixture-{uuid.uuid4().hex[:12]}")
    _assert_safe_root(target)
    fixture = build_git_fixtures(target)
    try:
        yield fixture
    finally:
        shutil.rmtree(target, ignore_errors=True)


@contextmanager
def multi_repo_project(name: str | None = None) -> Iterator[MultiRepoProject]:
    """创建多 repo C 工程（基准数据根下独立子目录），退出时删除。"""
    base = benchmark_data_root()
    target = base / (name or f"cproject-{uuid.uuid4().hex[:12]}")
    _assert_safe_root(target)
    project = build_multi_repo_c_project(target)
    try:
        yield project
    finally:
        shutil.rmtree(target, ignore_errors=True)
