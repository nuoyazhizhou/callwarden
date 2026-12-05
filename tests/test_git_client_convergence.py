"""Python 客户端 git 收敛测试（daemon 只读 RPC / 纯文件读取）。

覆盖：
1. `_workspace_snapshot_metadata` 纯文件 provenance（HEAD / remote / main_root，
   worktree 主仓定位，空 `.git` 占位目录 fail-open）；
2. `_count_recent_commits` 走 `git.log` RPC 与 daemon 不可用时子进程回退；
3. `import_ownership_from_git_blame` 批量 `git.last_change` 与逐文件回退；
4. `import_git_history` / `_import_git_file_changes` / 符号级变更走
   `git.log` / `git.numstat` / `git.changed_lines` RPC，以及回退路径；
5. `task_snapshot.get_head_commit` 纯文件 HEAD 与 `git rev-parse HEAD` 一致；
6. db_bootstrap 的 HEAD 纯文件读取与工作区状态 `git.status` RPC；
7. CG-G6G：dirty diff hash / name-status / 单文件 diff 的 RPC 优先与子进程回退。

测试不启动真实 daemon：通过 monkeypatch 替换 `HttpDaemonRpcClient.get_instance`。
"""
import hashlib
import os
import shutil
import sqlite3
import subprocess
import sys
from pathlib import Path

import pytest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from callwarden.db.db_bootstrap import BootstrapMixin  # noqa: E402
from callwarden.db.db_git import GitMixin  # noqa: E402
from callwarden.db.db_impact import ImpactMixin  # noqa: E402
from callwarden.db.db_ownership import OwnershipMixin  # noqa: E402
from callwarden.db import task_snapshot  # noqa: E402
from callwarden.server import daemon_client  # noqa: E402
from callwarden.server.daemon_client import (  # noqa: E402
    DaemonUnavailableError,
    HttpDaemonRpcClient,
)

GIT_AVAILABLE = shutil.which("git") is not None
requires_git = pytest.mark.skipif(not GIT_AVAILABLE, reason="git 不可用")


# ----------------------------------------------------------------------
# 测试辅助
# ----------------------------------------------------------------------

def _git(*args, cwd):
    """执行 git 命令（测试建仓用；被测代码不应派生 git 子进程）。"""
    return subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        capture_output=True,
        text=True,
        check=False,
        stdin=subprocess.DEVNULL,
        timeout=60,
    )


@pytest.fixture()
def git_repo(tmp_path):
    """真实 git 仓库：mod.py 含两个函数。"""
    repo = tmp_path / "repo"
    repo.mkdir()
    assert _git("init", "-b", "main", cwd=repo).returncode == 0
    _git("config", "user.email", "dev@example.com", cwd=repo)
    _git("config", "user.name", "Dev", cwd=repo)
    _git("remote", "add", "origin", "https://github.com/u/r.git", cwd=repo)
    (repo / "mod.py").write_text(
        "def alpha():\n    return 1\n\n\ndef beta():\n    return 2\n",
        encoding="utf-8",
    )
    _git("add", "mod.py", cwd=repo)
    assert _git("commit", "-m", "init mod", cwd=repo).returncode == 0
    return repo


class _FakeGitClient:
    """假 daemon client：按 method 返回预设结果或抛异常。"""

    def __init__(self, responder):
        self.responder = responder
        self.calls = []

    def call_git_rpc(self, method, root_path, **params):
        self.calls.append((method, root_path, params))
        return self.responder(method, params)


def _patch_client(monkeypatch, client):
    """替换 `HttpDaemonRpcClient.get_instance` 返回假 client。"""
    monkeypatch.setattr(
        HttpDaemonRpcClient, "get_instance", staticmethod(lambda: client)
    )


def _make_conn():
    """最小 schema（只建被测代码触及的表）。"""
    conn = sqlite3.connect(":memory:")
    conn.row_factory = sqlite3.Row
    conn.executescript(
        """
        CREATE TABLE file_instances (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            rel_path TEXT NOT NULL,
            abs_path TEXT NOT NULL,
            status TEXT DEFAULT 'pending'
        );
        CREATE TABLE symbols (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            symbol_hash TEXT NOT NULL,
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            qualified_name TEXT DEFAULT ''
        );
        CREATE TABLE git_commits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT UNIQUE NOT NULL,
            message TEXT DEFAULT '',
            author TEXT DEFAULT '',
            email TEXT DEFAULT '',
            timestamp REAL NOT NULL,
            workspace_id INTEGER NOT NULL
        );
        CREATE TABLE git_file_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT NOT NULL,
            file_instance_id INTEGER NOT NULL,
            change_type TEXT NOT NULL,
            old_content_hash TEXT DEFAULT '',
            new_content_hash TEXT DEFAULT '',
            lines_added INTEGER DEFAULT 0,
            lines_deleted INTEGER DEFAULT 0
        );
        CREATE TABLE git_symbol_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT NOT NULL,
            symbol_hash TEXT NOT NULL,
            change_type TEXT NOT NULL,
            old_content TEXT DEFAULT '',
            new_content TEXT DEFAULT ''
        );
        CREATE TABLE file_ownership (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            owner TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'codeowners',
            confidence REAL DEFAULT 1.0,
            last_commit_hash TEXT DEFAULT '',
            last_commit_author TEXT DEFAULT '',
            last_commit_time REAL,
            updated_at REAL NOT NULL
        );
        """
    )
    return conn


class _DbStub(GitMixin, OwnershipMixin):
    """绑定 Mixin 方法的最小宿主（只提供 conn / workspace 元数据）。"""

    def __init__(self, conn, root, ws_id=1):
        self.conn = conn
        self.workspace_root = str(root)
        self._ws_id = ws_id

    def _get_active_workspace_id(self):
        return self._ws_id

    def get_active_workspace(self):
        return {"id": self._ws_id, "root_path": self.workspace_root}


# ----------------------------------------------------------------------
# 1. 纯文件 provenance
# ----------------------------------------------------------------------

@requires_git
def test_snapshot_metadata_pure_file_matches_git(git_repo, monkeypatch):
    """HEAD / remote / main_root 与 git 命令结果一致，且不派生 git 子进程。"""
    expected_head = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()
    expected_url = _git(
        "config", "--get", "remote.origin.url", cwd=git_repo
    ).stdout.strip()

    def _boom(*args, **kwargs):
        raise AssertionError("_workspace_snapshot_metadata 不应派生 git 子进程")

    monkeypatch.setattr(daemon_client.subprocess, "run", _boom)

    meta = daemon_client._workspace_snapshot_metadata(str(git_repo))
    assert meta["git_head_commit_sha"] == expected_head
    assert meta["git_remote_url"] == expected_url
    assert Path(meta["git_main_root"]).resolve() == git_repo.resolve()


@requires_git
def test_snapshot_metadata_worktree_main_root(git_repo, tmp_path):
    """worktree 的 main_root 指向主仓，HEAD/remote 与 git 一致。"""
    wt = tmp_path / "wt"
    result = _git("worktree", "add", "-b", "feat", str(wt), cwd=git_repo)
    if result.returncode != 0:
        pytest.skip(f"git worktree add 失败: {result.stderr}")

    meta = daemon_client._workspace_snapshot_metadata(str(wt))
    assert meta["git_head_commit_sha"] == _git(
        "rev-parse", "HEAD", cwd=wt
    ).stdout.strip()
    assert meta["git_remote_url"] == "https://github.com/u/r.git"
    assert Path(meta["git_main_root"]).resolve() == git_repo.resolve()


def test_snapshot_metadata_placeholder_git_dir_is_empty(tmp_path):
    """空 `.git` 占位目录（非真实仓库）返回空 dict，不抛异常。"""
    plain = tmp_path / "plain"
    (plain / ".git").mkdir(parents=True)
    assert daemon_client._workspace_snapshot_metadata(str(plain)) == {}


def test_call_git_rpc_injects_workspace_instance(monkeypatch):
    """call_git_rpc 注入权威 workspace_instance_id 并原样传递业务参数。"""
    captured = {}

    def _fake_call(self, method, params=None, *args, **kwargs):
        captured["method"] = method
        captured["params"] = params
        return {"commits": []}

    monkeypatch.setattr(
        HttpDaemonRpcClient,
        "_resolve_workspace_instance",
        lambda self, root: "inst-1",
    )
    monkeypatch.setattr(HttpDaemonRpcClient, "call", _fake_call)

    client = HttpDaemonRpcClient.__new__(HttpDaemonRpcClient)
    result = client.call_git_rpc("git.log", "/tmp/ws", max_commits=7, path="a.py")

    assert result == {"commits": []}
    assert captured["method"] == "git.log"
    assert captured["params"] == {
        "workspace_instance_id": "inst-1",
        "max_commits": 7,
        "path": "a.py",
    }


def test_call_git_rpc_rejects_non_object(monkeypatch):
    """响应非 JSON 对象时抛 DaemonUnavailableError。"""
    monkeypatch.setattr(
        HttpDaemonRpcClient,
        "_resolve_workspace_instance",
        lambda self, root: "inst-1",
    )
    monkeypatch.setattr(
        HttpDaemonRpcClient, "call", lambda self, method, params=None, *a, **k: []
    )
    client = HttpDaemonRpcClient.__new__(HttpDaemonRpcClient)
    with pytest.raises(DaemonUnavailableError):
        client.call_git_rpc("git.log", "/tmp/ws")


# ----------------------------------------------------------------------
# 2. _count_recent_commits
# ----------------------------------------------------------------------

def _impact(root):
    obj = ImpactMixin()
    obj.workspace_root = str(root)
    return obj


def test_count_recent_commits_uses_daemon_rpc(monkeypatch, tmp_path):
    """daemon 返回 N 条 commits → 计数为 N，且传入 path 参数。"""
    client = _FakeGitClient(lambda method, params: {"commits": [{"x": 1}] * 4})
    _patch_client(monkeypatch, client)

    assert _impact(tmp_path)._count_recent_commits("mod.py") == 4
    assert client.calls[0][0] == "git.log"
    assert client.calls[0][2]["path"] == "mod.py"
    assert client.calls[0][2]["max_commits"] == 10000


@requires_git
def test_count_recent_commits_falls_back_to_subprocess(monkeypatch, git_repo):
    """daemon 不可用时回退 git log 子进程（同一文件历史计数 ≥ 1）。"""

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))
    assert _impact(git_repo)._count_recent_commits("mod.py") >= 1


# ----------------------------------------------------------------------
# 3. ownership 批量 last_change
# ----------------------------------------------------------------------

def _seed_ownership_files(conn, root):
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'a.py', ?)",
        (os.path.join(str(root), "a.py"),),
    )
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'b.py', ?)",
        (os.path.join(str(root), "b.py"),),
    )
    # 重复 rel_path：验证 paths 去重
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'a.py', ?)",
        (os.path.join(str(root), "a_copy.py"),),
    )
    conn.commit()


@requires_git
def test_import_ownership_uses_batch_last_change(monkeypatch, git_repo):
    """一次批量 RPC 填充所有文件归属，paths 去重且顺序稳定。"""
    conn = _make_conn()
    _seed_ownership_files(conn, git_repo)
    calls = []

    def _responder(method, params):
        calls.append((method, params))
        return {
            "changes": {
                "a.py": {
                    "commit_hash": "sha-a",
                    "author": "Alice",
                    "email": "alice@example.com",
                    "timestamp": 1700000000,
                },
                "b.py": {
                    "commit_hash": "sha-b",
                    "author": "Bob",
                    "email": "bob@example.com",
                    "timestamp": 1700000100,
                },
            }
        }

    _patch_client(monkeypatch, _FakeGitClient(_responder))
    db = _DbStub(conn, git_repo)

    stats = db.import_ownership_from_git_blame()

    assert len(calls) == 1, "应只发一次批量 RPC"
    assert calls[0][0] == "git.last_change"
    assert calls[0][1]["paths"] == ["a.py", "b.py"], "paths 需去重且保持顺序"
    assert stats["success"] is True
    assert stats["files_total"] == 3
    assert stats["files_updated"] == 3
    assert stats["errors"] == 0

    rows = conn.execute(
        "SELECT owner, last_commit_hash, last_commit_time FROM file_ownership "
        "ORDER BY file_instance_id"
    ).fetchall()
    assert [(r["owner"], r["last_commit_hash"]) for r in rows] == [
        ("Alice", "sha-a"),
        ("Bob", "sha-b"),
        ("Alice", "sha-a"),
    ]
    assert rows[0]["last_commit_time"] == 1700000000.0


@requires_git
def test_import_ownership_fallback_runs(monkeypatch, git_repo):
    """daemon 不可用时回退逐文件子进程，行为不崩且写入归属。"""
    conn = _make_conn()
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'mod.py', ?)",
        (os.path.join(str(git_repo), "mod.py"),),
    )
    conn.commit()

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))
    db = _DbStub(conn, git_repo)

    stats = db.import_ownership_from_git_blame()

    assert stats["success"] is True
    assert stats["files_processed"] == 1
    assert stats["files_updated"] == 1
    row = conn.execute(
        "SELECT owner, last_commit_hash FROM file_ownership"
    ).fetchone()
    assert row["owner"] == "Dev"
    assert len(row["last_commit_hash"]) == 40


# ----------------------------------------------------------------------
# 4. db_git：log / numstat / changed_lines
# ----------------------------------------------------------------------

def _seed_git_db(conn, root):
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'mod.py', ?)",
        (os.path.normpath(os.path.join(str(root), "mod.py")).replace("\\", "/"),),
    )
    file_instance_id = conn.execute("SELECT id FROM file_instances").fetchone()["id"]
    conn.execute(
        "INSERT INTO symbols (file_instance_id, symbol_hash, name, kind, start_line, end_line) "
        "VALUES (?, 'h-alpha', 'alpha', 'function', 1, 2)",
        (file_instance_id,),
    )
    conn.execute(
        "INSERT INTO symbols (file_instance_id, symbol_hash, name, kind, start_line, end_line) "
        "VALUES (?, 'h-beta', 'beta', 'function', 10, 12)",
        (file_instance_id,),
    )
    conn.commit()


@requires_git
def test_import_git_history_uses_daemon_rpc(monkeypatch, git_repo):
    """log/numstat/changed_lines 三个 RPC 协作写入三张表。"""

    def _responder(method, params):
        if method == "git.log":
            return {
                "commits": [
                    {
                        "commit_hash": "deadbeef",
                        "subject": "tweak mod",
                        "author": "Alice",
                        "email": "alice@example.com",
                        "timestamp": 1700000000,
                    }
                ]
            }
        if method == "git.numstat":
            assert params["commit"] == "deadbeef"
            return {
                "commit": "deadbeef",
                "files": [
                    {
                        "path": "mod.py",
                        "status": "M",
                        "added": 3,
                        "deleted": 1,
                        "binary": False,
                    },
                    {
                        "path": "logo.png",
                        "status": "A",
                        "added": 7,
                        "deleted": 9,
                        "binary": True,
                    },
                ],
            }
        if method == "git.changed_lines":
            assert params["commit"] == "deadbeef"
            assert params["path"] == "mod.py"
            return {"commit": "deadbeef", "path": "mod.py",
                    "ranges": [{"start": 1, "end": 2}]}
        raise AssertionError(f"未预期的 RPC: {method}")

    conn = _make_conn()
    _seed_git_db(conn, git_repo)
    # 二进制文件也注册为 file_instance，用于验证行数记 0
    conn.execute(
        "INSERT INTO file_instances (workspace_id, rel_path, abs_path) VALUES (1, 'logo.png', ?)",
        (os.path.normpath(os.path.join(str(git_repo), "logo.png")).replace("\\", "/"),),
    )
    conn.commit()

    client = _FakeGitClient(_responder)
    _patch_client(monkeypatch, client)
    db = _DbStub(conn, git_repo)

    stats = db.import_git_history(max_commits=5)

    assert stats["success"] is True
    assert stats["commits_imported"] == 1
    assert stats["total_commits"] == 1
    assert client.calls[0][2]["max_commits"] == 5

    commit_row = conn.execute(
        "SELECT message, author, email, timestamp FROM git_commits"
    ).fetchone()
    assert commit_row["message"] == "tweak mod"
    assert commit_row["author"] == "Alice"
    assert commit_row["email"] == "alice@example.com"
    assert commit_row["timestamp"] == 1700000000.0

    changes = conn.execute(
        "SELECT change_type, lines_added, lines_deleted FROM git_file_changes "
        "ORDER BY id"
    ).fetchall()
    assert [(r["change_type"], r["lines_added"], r["lines_deleted"]) for r in changes] == [
        ("M", 3, 1),
        ("A", 0, 0),  # 二进制：行数记 0
    ]

    symbol_changes = conn.execute(
        "SELECT symbol_hash, change_type FROM git_symbol_changes"
    ).fetchall()
    assert [r["symbol_hash"] for r in symbol_changes] == ["h-alpha"]


@requires_git
def test_import_git_history_fallback_runs(monkeypatch, git_repo):
    """daemon 不可用时回退子进程路径，写库结果不崩。"""

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    conn = _make_conn()
    _seed_git_db(conn, git_repo)
    _patch_client(monkeypatch, _FakeGitClient(_raise))
    db = _DbStub(conn, git_repo)

    stats = db.import_git_history(max_commits=10)

    assert stats["success"] is True
    assert stats["commits_imported"] >= 1
    assert conn.execute("SELECT COUNT(*) AS c FROM git_commits").fetchone()["c"] >= 1
    file_changes = conn.execute("SELECT * FROM git_file_changes").fetchall()
    assert len(file_changes) >= 1
    assert file_changes[0]["lines_added"] >= 1


@requires_git
def test_changed_lines_empty_ranges_skips_symbols(monkeypatch, git_repo):
    """删除型变更（ranges 为空）不写符号级变更。"""

    def _responder(method, params):
        if method == "git.numstat":
            return {
                "commit": params["commit"],
                "files": [{"path": "mod.py", "status": "M",
                           "added": 0, "deleted": 5, "binary": False}],
            }
        if method == "git.changed_lines":
            return {"commit": params["commit"], "path": params["path"], "ranges": []}
        raise AssertionError(f"未预期的 RPC: {method}")

    conn = _make_conn()
    _seed_git_db(conn, git_repo)
    _patch_client(monkeypatch, _FakeGitClient(_responder))
    db = _DbStub(conn, git_repo)
    db._import_git_file_changes(
        [{"hash": "c0ffee", "message": "", "author": "", "email": "", "timestamp": 0.0}],
        str(git_repo),
    )

    assert conn.execute(
        "SELECT COUNT(*) AS c FROM git_symbol_changes"
    ).fetchone()["c"] == 0
    assert conn.execute(
        "SELECT COUNT(*) AS c FROM git_file_changes"
    ).fetchone()["c"] == 1


@requires_git
def test_check_force_push_uses_merge_base_rpc(monkeypatch, git_repo):
    """merge_base RPC 的 is_ancestor 决定 force push 判定。"""
    head = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()

    def _responder(method, params):
        assert method == "git.merge_base"
        assert params == {"base": head, "head": head}
        return {"merge_base": head, "is_ancestor": True}

    _patch_client(monkeypatch, _FakeGitClient(_responder))
    db = _DbStub(_make_conn(), git_repo)
    assert db.check_force_push(head, head) is False


# ----------------------------------------------------------------------
# 5. task_snapshot HEAD 纯文件读取
# ----------------------------------------------------------------------

@requires_git
def test_task_snapshot_head_commit_matches_git(git_repo):
    expected = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()
    assert task_snapshot.get_head_commit(str(git_repo)) == expected


@requires_git
def test_task_snapshot_head_commit_worktree(git_repo, tmp_path):
    wt = tmp_path / "wt"
    result = _git("worktree", "add", "-b", "feat2", str(wt), cwd=git_repo)
    if result.returncode != 0:
        pytest.skip(f"git worktree add 失败: {result.stderr}")
    assert task_snapshot.get_head_commit(str(wt)) == _git(
        "rev-parse", "HEAD", cwd=wt
    ).stdout.strip()


def test_task_snapshot_head_commit_non_repo(tmp_path):
    plain = tmp_path / "plain"
    plain.mkdir()
    assert task_snapshot.get_head_commit(str(plain)) == ""


# ----------------------------------------------------------------------
# 6. db_bootstrap：HEAD 纯文件 + 工作区状态 daemon RPC（CG-G6F）
# ----------------------------------------------------------------------

class _BootstrapStub(BootstrapMixin):
    """绑定 BootstrapMixin 的最小宿主（只提供 workspace 元数据）。"""

    def __init__(self, root, ws_id=1):
        self.workspace_root = str(root)
        self._ws_id = ws_id

    def _get_active_workspace_id(self):
        return self._ws_id

    def get_active_workspace(self):
        return {"id": self._ws_id, "root_path": self.workspace_root}


@requires_git
def test_bootstrap_head_pure_file_zero_subprocess(git_repo, monkeypatch):
    """_get_git_head 纯文件读取，与 git rev-parse HEAD 一致且不派生子进程。"""
    expected = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()

    def _boom(*args, **kwargs):
        raise AssertionError("_get_git_head 不应派生 git 子进程")

    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)
    assert _BootstrapStub(git_repo)._get_git_head() == expected


def test_bootstrap_status_uses_daemon_rpc(monkeypatch, tmp_path):
    """daemon 返回 porcelain_lines → 原样拼接，不回退子进程。"""
    client = _FakeGitClient(
        lambda method, params: {
            "entries": [{"path": "a.txt", "xy": " M", "index": None,
                         "worktree": "M", "untracked": False}],
            "porcelain_lines": [" M a.txt", "?? b.txt"],
            "count": 2,
        }
    )
    _patch_client(monkeypatch, client)

    def _boom(*args, **kwargs):
        raise AssertionError("daemon 命中时不应回退 git status 子进程")

    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(tmp_path)._get_git_status_porcelain()

    assert out == " M a.txt\n?? b.txt", "首行前导空格必须保留"
    assert client.calls[0][0] == "git.status"
    assert client.calls[0][1] == str(tmp_path)


def test_bootstrap_status_clean_rpc_empty_list_skips_fallback(monkeypatch, tmp_path):
    """daemon 成功返回空列表（工作区干净）→ 空串，且不回退子进程。"""
    _patch_client(
        monkeypatch,
        _FakeGitClient(
            lambda method, params: {"entries": [], "porcelain_lines": [], "count": 0}
        ),
    )

    def _boom(*args, **kwargs):
        raise AssertionError("空列表已表示干净，不应回退子进程")

    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)
    assert _BootstrapStub(tmp_path)._get_git_status_porcelain() == ""


@requires_git
def test_bootstrap_status_falls_back_to_subprocess(monkeypatch, git_repo):
    """daemon 不可用 → 回退 git status 子进程，untracked 文件可见。"""
    (git_repo / "new.txt").write_text("x", encoding="utf-8")

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))
    out = _BootstrapStub(git_repo)._get_git_status_porcelain()

    assert "?? new.txt" in out.splitlines()


def test_bootstrap_status_non_repo_empty(monkeypatch, tmp_path):
    """非 git 目录：daemon 报错 + 子进程失败 → 空串，不抛异常。"""
    plain = tmp_path / "plain"
    plain.mkdir()

    def _raise(method, params):
        raise RuntimeError("not a git repo")

    _patch_client(monkeypatch, _FakeGitClient(_raise))
    assert _BootstrapStub(plain)._get_git_status_porcelain() == ""


def test_bootstrap_status_hash_matches_daemon_lines(monkeypatch, tmp_path):
    """git_status_hash 口径 = sha256(porcelain 文本)[:16]。"""
    lines = [" M a.txt", "?? b.txt"]
    _patch_client(
        monkeypatch,
        _FakeGitClient(
            lambda method, params: {"porcelain_lines": lines, "count": len(lines)}
        ),
    )
    expected = hashlib.sha256("\n".join(lines).encode("utf-8")).hexdigest()[:16]
    assert _BootstrapStub(tmp_path)._compute_git_status_hash() == expected


@requires_git
def test_bootstrap_status_parses_daemon_lines(monkeypatch, git_repo):
    """daemon 行（含 --no-renames 的 `R  new`）可被 _parse_git_porcelain 解析。"""
    _patch_client(
        monkeypatch,
        _FakeGitClient(
            lambda method, params: {
                "porcelain_lines": ["M  mod.py", "R  renamed.py"],
                "count": 2,
            }
        ),
    )
    stub = _BootstrapStub(git_repo)
    parsed = stub._parse_git_porcelain(stub._get_git_status_porcelain())

    assert [p["path"] for p in parsed] == ["mod.py", "renamed.py"]
    assert [p["status"] for p in parsed] == ["staged-M", "staged-R"]


def test_bootstrap_status_parses_rename_old_path(tmp_path):
    """`R  old -> new` 输出 status=R + old_path（CG-G6J）。

    daemon `git.status`（--no-renames）只给新路径，保持 staged-R 旧口径；
    子进程回退的 `old -> new` 形式才进入 R 分支，供 capture-diff 走 old→new diff。
    """
    stub = _BootstrapStub(tmp_path)
    parsed = stub._parse_git_porcelain(
        "R  old.py -> new.py\nRM old2.py -> new2.py\n"
    )

    assert [p["path"] for p in parsed] == ["new.py", "new2.py"]
    assert [p["status"] for p in parsed] == ["R", "R"]
    assert [p["old_path"] for p in parsed] == ["old.py", "old2.py"]
    assert parsed[1]["worktree"] == "M"


# ----------------------------------------------------------------------
# 7. CG-G6G：dirty diff hash / name-status / 单文件 diff
# ----------------------------------------------------------------------

_RPC_DIFF_HASH = "sha256:" + "a" * 64


def _boom(*args, **kwargs):
    raise AssertionError("RPC 命中时不应派生 git 子进程")


def test_dirty_diff_hash_uses_daemon_rpc(monkeypatch, tmp_path):
    """git.worktree_diff 的 hash 直接作为脏工作区指纹，零子进程。"""
    client = _FakeGitClient(
        lambda method, params: {
            "base": "HEAD",
            "count": 0,
            "hash": _RPC_DIFF_HASH,
            "files": [],
        }
    )
    _patch_client(monkeypatch, client)
    monkeypatch.setattr("callwarden.db.task_snapshot.subprocess.run", _boom)

    assert task_snapshot.get_dirty_diff_hash(str(tmp_path)) == _RPC_DIFF_HASH
    assert client.calls[0][0] == "git.worktree_diff"
    assert client.calls[0][2] == {"base": "HEAD"}


@requires_git
def test_dirty_diff_hash_falls_back_to_subprocess(monkeypatch, git_repo):
    """RPC 报错 → 回退 git diff HEAD 子进程，hash 口径与既有实现一致。"""
    (git_repo / "mod.py").write_text(
        "def alpha():\n    return 99\n", encoding="utf-8"
    )

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))

    expected_text = _git("diff", "HEAD", cwd=git_repo).stdout.strip()
    expected = "sha256:" + hashlib.sha256(
        expected_text.encode("utf-8")
    ).hexdigest()
    assert task_snapshot.get_dirty_diff_hash(str(git_repo)) == expected


@requires_git
def test_get_git_diff_files_uses_merge_base_then_name_status(monkeypatch, git_repo):
    """先 merge_base 再 name_status，参数与映射结果正确，零子进程。"""
    head = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()
    calls = []

    def _responder(method, params):
        calls.append((method, params))
        if method == "git.merge_base":
            assert params == {"base": "base-sha", "head": head}
            return {"merge_base": "mb-sha", "is_ancestor": False}
        if method == "git.name_status":
            assert params == {"base": "mb-sha", "head": head}
            return {
                "base": "mb-sha",
                "head": head,
                "count": 3,
                "files": [
                    {"path": "a.txt", "status": "A"},
                    {"path": "b.txt", "status": "M"},
                    {"path": "c.txt", "status": "D"},
                ],
            }
        raise AssertionError(f"未预期的 RPC: {method}")

    _patch_client(monkeypatch, _FakeGitClient(_responder))
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._get_git_diff_files("base-sha")

    assert [call[0] for call in calls] == ["git.merge_base", "git.name_status"]
    assert out == [
        {"path": "a.txt", "status": "A"},
        {"path": "b.txt", "status": "M"},
        {"path": "c.txt", "status": "D"},
    ]


@requires_git
def test_get_git_diff_files_falls_back_to_subprocess(monkeypatch, tmp_path):
    """RPC 报错 → 回退 git diff --name-status，A/M/D 状态正确。"""
    repo = tmp_path / "repo"
    repo.mkdir()
    assert _git("init", "-b", "main", cwd=repo).returncode == 0
    _git("config", "user.email", "dev@example.com", cwd=repo)
    _git("config", "user.name", "Dev", cwd=repo)
    for name in ("keep.txt", "mod.txt", "gone.txt"):
        (repo / name).write_text("v1\n", encoding="utf-8")
    _git("add", "-A", cwd=repo)
    assert _git("commit", "-m", "base", cwd=repo).returncode == 0
    base = _git("rev-parse", "HEAD", cwd=repo).stdout.strip()

    (repo / "mod.txt").write_text("v2\n", encoding="utf-8")
    (repo / "gone.txt").unlink()
    (repo / "added.txt").write_text("new\n", encoding="utf-8")
    _git("add", "-A", cwd=repo)
    assert _git("commit", "-m", "next", cwd=repo).returncode == 0

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))

    out = _BootstrapStub(repo)._get_git_diff_files(base)
    assert {(item["path"], item["status"]) for item in out} == {
        ("mod.txt", "M"),
        ("gone.txt", "D"),
        ("added.txt", "A"),
    }


@requires_git
def test_compute_file_diff_commit_range_uses_daemon_rpc(monkeypatch, git_repo):
    """有 base_commit 的已跟踪文件 → file_diff mode=commit_range。"""
    diff_text = (
        "diff --git a/mod.py b/mod.py\n--- a/mod.py\n+++ b/mod.py\n"
        "@@ -1 +1 @@\n+added line\n"
    )
    client = _FakeGitClient(
        lambda method, params: {
            "path": "mod.py",
            "mode": "commit_range",
            "status": "M",
            "diff": diff_text,
            "truncated": False,
            "binary": False,
        }
    )
    _patch_client(monkeypatch, client)
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._compute_file_diff("mod.py", "M", "base-sha")

    assert out == diff_text
    assert "+added line" in out
    assert client.calls[0][0] == "git.file_diff"
    assert client.calls[0][2] == {
        "mode": "commit_range",
        "path": "mod.py",
        "base": "base-sha",
        "head": "HEAD",
    }


@requires_git
def test_compute_file_diff_worktree_mode_without_base(monkeypatch, git_repo):
    """无 base_commit 的已跟踪文件 → file_diff mode=worktree（base=HEAD）。"""
    diff_text = (
        "diff --git a/mod.py b/mod.py\n@@ -4,0 +5 @@\n+worktree change\n"
    )
    client = _FakeGitClient(
        lambda method, params: {
            "path": "mod.py",
            "mode": "worktree",
            "status": "M",
            "diff": diff_text,
            "truncated": False,
            "binary": False,
        }
    )
    _patch_client(monkeypatch, client)
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._compute_file_diff("mod.py", "M", "")

    assert out == diff_text
    assert client.calls[0][2] == {
        "mode": "worktree",
        "path": "mod.py",
        "base": "HEAD",
    }


@requires_git
def test_compute_file_diff_untracked_mode(monkeypatch, git_repo):
    """untracked 且文件存在 → file_diff mode=untracked。"""
    (git_repo / "new.txt").write_text("hello\n", encoding="utf-8")
    diff_text = (
        "diff --git a/new.txt b/new.txt\nnew file mode 100644\n"
        "@@ -0,0 +1 @@\n+hello\n"
    )
    client = _FakeGitClient(
        lambda method, params: {
            "path": "new.txt",
            "mode": "untracked",
            "status": "A",
            "diff": diff_text,
            "truncated": False,
            "binary": False,
        }
    )
    _patch_client(monkeypatch, client)
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._compute_file_diff("new.txt", "untracked", "")

    assert out == diff_text
    assert client.calls[0][2] == {"mode": "untracked", "path": "new.txt"}


@requires_git
def test_compute_file_diff_falls_back_on_rpc_error(monkeypatch, git_repo):
    """RPC 报错 → 保留 commit_range→worktree 子进程回退链，取得未提交 diff。"""
    (git_repo / "mod.py").write_text(
        "def alpha():\n    return 1\n\n\ndef beta():\n    return 3\n",
        encoding="utf-8",
    )
    base = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))

    out = _BootstrapStub(git_repo)._compute_file_diff("mod.py", "M", base)

    assert out, "commit_range 为空后应继续走 worktree 回退"
    assert "+    return 3" in out


# ----------------------------------------------------------------------
# 8. CG-G6I：rename 检测增强（name_status old_path / file_diff old_path）
# ----------------------------------------------------------------------

@requires_git
def test_get_git_diff_files_maps_rename_old_path(monkeypatch, git_repo):
    """daemon name_status 返回 R + old_path 时按原样映射；非重命名条目形状不变。"""
    head = _git("rev-parse", "HEAD", cwd=git_repo).stdout.strip()
    calls = []

    def _responder(method, params):
        calls.append((method, params))
        if method == "git.merge_base":
            return {"merge_base": "mb-sha", "is_ancestor": False}
        if method == "git.name_status":
            return {
                "base": "mb-sha",
                "head": head,
                "count": 3,
                "files": [
                    {"path": "new.py", "status": "R", "old_path": "old.py", "score": 100},
                    {"path": "mod.py", "status": "M"},
                    {"path": "gone.py", "status": "D"},
                ],
            }
        raise AssertionError(f"未预期的 RPC: {method}")

    _patch_client(monkeypatch, _FakeGitClient(_responder))
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._get_git_diff_files("base-sha")

    assert [call[0] for call in calls] == ["git.merge_base", "git.name_status"]
    assert out == [
        {"path": "new.py", "status": "R", "old_path": "old.py"},
        {"path": "mod.py", "status": "M"},
        {"path": "gone.py", "status": "D"},
    ]


@requires_git
def test_get_git_diff_files_subprocess_parses_rename(monkeypatch, tmp_path):
    """RPC 不可用时子进程回退：`R100\\told\\tnew` 解析为 status=R + old_path。"""
    repo = tmp_path / "repo"
    repo.mkdir()
    assert _git("init", "-b", "main", cwd=repo).returncode == 0
    _git("config", "user.email", "dev@example.com", cwd=repo)
    _git("config", "user.name", "Dev", cwd=repo)
    (repo / "old.txt").write_text("v1\nv2\nv3\n", encoding="utf-8")
    _git("add", "-A", cwd=repo)
    assert _git("commit", "-m", "base", cwd=repo).returncode == 0
    base = _git("rev-parse", "HEAD", cwd=repo).stdout.strip()

    _git("mv", "old.txt", "new.txt", cwd=repo)
    assert _git("commit", "-m", "rename", cwd=repo).returncode == 0

    def _raise(method, params):
        raise RuntimeError("daemon unavailable")

    _patch_client(monkeypatch, _FakeGitClient(_raise))

    out = _BootstrapStub(repo)._get_git_diff_files(base)

    assert out == [{"path": "new.txt", "status": "R", "old_path": "old.txt"}]


@requires_git
def test_compute_file_diff_rename_passes_old_path(monkeypatch, git_repo):
    """status=R 且提供 old_path → file_diff 透传 old_path，产出 old→new diff。"""
    diff_text = (
        "diff --git a/old.py b/new.py\n--- a/old.py\n+++ b/new.py\n"
        "@@ -1 +1 @@\n+renamed and changed\n"
    )
    client = _FakeGitClient(
        lambda method, params: {
            "path": "new.py",
            "old_path": "old.py",
            "mode": "commit_range",
            "status": "M",
            "diff": diff_text,
            "truncated": False,
            "binary": False,
        }
    )
    _patch_client(monkeypatch, client)
    monkeypatch.setattr("callwarden.db.db_bootstrap.subprocess.run", _boom)

    out = _BootstrapStub(git_repo)._compute_file_diff(
        "new.py", "R", "base-sha", "old.py"
    )

    assert out == diff_text
    assert client.calls[0][0] == "git.file_diff"
    assert client.calls[0][2] == {
        "mode": "commit_range",
        "path": "new.py",
        "base": "base-sha",
        "head": "HEAD",
        "old_path": "old.py",
    }

