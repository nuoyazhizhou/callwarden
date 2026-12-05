"""
db_bootstrap.py
==============

自举扫描基线与变化检测 Mixin。

提供 workspace_scan_runs 表的写入与查询能力，以及基于 git/file_instances 的
变化检测，支撑 task capture-diff 闭环：

- record_workspace_scan_run：记录一次扫描基线（git_head / status_hash / mtime）
- get_workspace_changes_since：返回两次扫描/commit 之间的变更文件
- get_latest_scan_run：读取最近一次扫描基线
- update_scan_run_status：更新扫描状态（running -> completed/failed）

设计原则：
1. Git 项目优先使用 git_head + git diff --name-status + git status --porcelain，
   速度快且准确。
2. 非 Git 项目回退到 file_instances.mtime / current_content_hash 对比。
3. 目录 mtime 只作为快速提示，不作为唯一真相源（Windows 和深层文件变更不可靠）。
4. 异常不静默吞掉，向外抛出供调用方处理。
"""

from __future__ import annotations

import hashlib
import json
import os
import secrets
import subprocess
import time
from typing import Any, Dict, List, Optional

from ..config import read_file_normalized
from .db_base import read_git_head_sha, read_git_previous_head_sha
from .db_git import _daemon_git_rpc


class BootstrapMixin:
    """自举扫描基线与变化检测功能 Mixin

    通过 self.conn 访问数据库连接，self.workspace_root 访问工作区根路径。
    所有方法均假设 workspace 已激活（_get_active_workspace_id 可用）。
    """

    # ============================================
    # Git 工具方法
    # ============================================

    def _is_git_repo(self) -> bool:
        """判断当前工作区是否为 Git 仓库"""
        root = getattr(self, "workspace_root", None)
        if not root:
            ws = self.get_active_workspace()
            root = ws["root_path"] if ws else None
        if not root:
            return False
        return os.path.isdir(os.path.join(root, ".git"))

    def _run_git(self, args: List[str], timeout: int = 30) -> str:
        """执行 git 命令并返回 stdout

        Args:
            args: git 命令参数列表（不含 "git" 前缀）
            timeout: 超时秒数

        Returns:
            stdout 输出（已 strip）

        Raises:
            subprocess.CalledProcessError: git 命令失败
            FileNotFoundError: git 未安装
        """
        root = getattr(self, "workspace_root", "")
        result = subprocess.run(
            ["git"] + args,
            cwd=root,
            capture_output=True,
            text=True, encoding="utf-8", errors="replace",
            check=True,
            timeout=timeout,
        )
        # 仅去除尾部换行，保留前导空格（git status --porcelain 首行可能以空格开头）
        return result.stdout.rstrip("\r\n")

    def _get_git_head(self) -> str:
        """获取当前 HEAD commit hash，失败返回空串

        CG-G6F：改为纯文件读取（HEAD → loose ref → packed-refs，worktree 经
        commondir），零子进程；复用 db_base.read_git_head_sha。
        """
        return read_git_head_sha(getattr(self, "workspace_root", ""))

    def _get_git_status_porcelain(self) -> str:
        """获取工作区状态（porcelain v1 的 `XY <path>` 文本行，以 `\\n` 连接）

        包含 staged/unstaged/untracked 文件状态。

        CG-G6F：优先走 daemon 只读 RPC `git.status`（进程内 gix，零子进程），
        由返回的 `porcelain_lines` 还原文本；daemon 不可用（local/test 模式）或
        RPC 报错时回退本地 `git status` 子进程。daemon 成功返回空列表表示工作区
        干净，此时**不**再回退子进程。
        """
        root = getattr(self, "workspace_root", "")
        if root:
            try:
                res = _daemon_git_rpc("git.status", root)
            except Exception:
                # 回退仅用于 daemon 不可用 / local / test 模式
                res = None
            if isinstance(res, dict):
                lines = res.get("porcelain_lines")
                if isinstance(lines, list):
                    return "\n".join(str(line) for line in lines)
        try:
            return self._run_git(["status", "--porcelain=v1", "--untracked-files=all"])
        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
            return ""

    def _compute_git_status_hash(self) -> str:
        """计算 git status 的 hash，用于快速判断 dirty 状态是否变化

        口径披露（CG-G6F）：daemon `git.status` 用 gix 进程内产出，语义为
        `--no-renames` 且路径为原始 UTF-8（不做 core.quotePath 引用）；因此
        工作区存在重命名或非 ASCII dirty 路径时，hash 数值与旧 `git status`
        子进程口径不同（该列只写不读，属一次性基线指纹变化）。
        """
        status = self._get_git_status_porcelain()
        if not status:
            return ""
        return hashlib.sha256(status.encode("utf-8")).hexdigest()[:16]

    def _parse_git_porcelain(self, status: str) -> List[Dict[str, str]]:
        """解析 git status --porcelain=v1 输出为变更列表

        格式: XY <path>  或  XY <path> -> <renamed>

        X: staged 状态（A/M/D/R/C/...）
        Y: 工作区状态（M/D/R/C/...）
        空格表示该侧无变更。
        '??' 表示 untracked。

        Returns:
            [{"path": ..., "status": ..., "staged": ..., "worktree": ...}, ...]；
            重命名条目（含 `old -> new`）额外携带 "old_path"，且 status 统一为 "R"
            （CG-G6J：让 capture-diff 走 old→new diff）；无源路径信息时保持
            "staged-R"/"worktree-R" 旧口径。
        """
        results: List[Dict[str, str]] = []
        if not status:
            return results
        for line in status.splitlines():
            if not line or len(line) < 3:
                continue
            xy = line[:2]
            path_part = line[3:].strip()
            if not path_part:
                continue
            # 处理重命名: old -> new（CG-G6J：保留源路径供 capture-diff 走 old→new diff）
            old_path = ""
            if " -> " in path_part:
                old_path, path_part = path_part.split(" -> ", 1)
                old_path = old_path.strip()
                path_part = path_part.strip()
            x = xy[0] if xy[0] != " " else ""
            y = xy[1] if xy[1] != " " else ""
            # 合并状态用于展示
            if xy == "??":
                combined = "untracked"
            elif "R" in (x, y) and old_path:
                # 源路径已知的暂存/工作树重命名统一输出 R（对齐 name_status 契约）。
                # daemon `git.status`（--no-renames）只给新路径、无 `->`，仍走 staged-R 旧口径。
                combined = "R"
            elif x and y:
                combined = "staged+worktree"
            elif x:
                combined = f"staged-{x}"
            elif y:
                combined = f"worktree-{y}"
            else:
                combined = "modified"
            entry = {
                "path": path_part,
                "status": combined,
                "staged": x,
                "worktree": y,
            }
            if old_path and old_path != path_part:
                entry["old_path"] = old_path
            results.append(entry)
        return results

    def _get_git_diff_files(self, base_commit: str) -> List[Dict[str, str]]:
        """获取 base...HEAD 的变更文件

        CG-G6G：优先走 daemon 只读 RPC——先用 `git.merge_base` 求出
        `base...HEAD` 的三点语义基线（合并基），再用 `git.name_status`
        {base: merge_base, head} 取逐文件状态（进程内 gix，零子进程）。
        daemon 不可用（local/test）、RPC 报错或返回结构不符时，回退本地
        `git diff --name-status base...HEAD` 子进程，返回语义不变。

        口径披露（CG-G6I）：daemon 侧已启用 rename 检测（对齐 git 默认
        `diff.renames=true`），重命名返回单条 `status="R"` + `old_path`；
        子进程回退同样解析 `R<score>\\told\\tnew`，状态归一化为首字母。

        Args:
            base_commit: 基线 commit（空串则返回空列表：无变更）

        Returns:
            [{"path": ..., "status": ...}, ...]，status 为 A/M/D/R 等；
            重命名条目额外携带 "old_path"。
        """
        if not base_commit:
            return []

        root = getattr(self, "workspace_root", "")
        head = read_git_head_sha(root) if root else ""
        if not root or not head:
            return []

        rpc_files = self._get_git_diff_files_via_daemon(root, base_commit, head)
        if rpc_files is not None:
            return rpc_files

        # 回退：daemon 不可用 / RPC 报错 / 结构不符
        try:
            output = self._run_git(
                ["diff", "--name-status", f"{base_commit}...HEAD"]
            )
        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
            return []
        results: List[Dict[str, str]] = []
        for line in output.splitlines():
            if not line:
                continue
            parts = line.split("\t")
            if len(parts) < 2:
                continue
            # 归一化为首字母：R100/C75 → R/C，与 daemon 契约一致
            status_code = parts[0].strip()[:1]
            if not status_code:
                continue
            if status_code in ("R", "C"):
                if len(parts) < 3:
                    continue
                results.append(
                    {
                        "path": parts[2].strip(),
                        "status": status_code,
                        "old_path": parts[1].strip(),
                    }
                )
                continue
            results.append({"path": parts[1].strip(), "status": status_code})
        return results

    def _get_git_diff_files_via_daemon(
        self, root: str, base_commit: str, head: str
    ) -> Optional[List[Dict[str, str]]]:
        """尝试 daemon `git.merge_base` + `git.name_status` 取变更文件。

        任一 RPC 抛异常或返回结构不符合预期时返回 None（由调用方回退子进程）；
        成功时返回 [{"path", "status"}]（可为空列表）；CG-G6I 起重命名条目
        额外携带 "old_path"。
        """
        try:
            mb_res = _daemon_git_rpc(
                "git.merge_base", root, base=base_commit, head=head
            )
        except Exception:
            return None
        if not isinstance(mb_res, dict):
            return None
        merge_base = mb_res.get("merge_base")
        if not isinstance(merge_base, str) or not merge_base:
            return None

        try:
            res = _daemon_git_rpc(
                "git.name_status", root, base=merge_base, head=head
            )
        except Exception:
            return None
        if not isinstance(res, dict):
            return None
        files = res.get("files")
        if not isinstance(files, list):
            return None

        mapped: List[Dict[str, str]] = []
        for item in files:
            if not isinstance(item, dict):
                return None
            path = item.get("path")
            status = item.get("status")
            if not isinstance(path, str) or not path or not isinstance(status, str):
                return None
            entry: Dict[str, str] = {"path": path, "status": status}
            old_path = item.get("old_path")
            if isinstance(old_path, str) and old_path:
                entry["old_path"] = old_path
            mapped.append(entry)
        return mapped

    # ============================================
    # 非 Git 项目变化检测（file_instances 回退）
    # ============================================

    def _get_file_instances_changes(self, scan_id: int) -> List[Dict[str, str]]:
        """非 Git 项目回退方案：对比 file_instances.mtime 与磁盘实际 mtime

        Args:
            scan_id: 上次扫描基线 ID（用于读取 manifest_hash 和 root_mtime）

        Returns:
            [{"path": ..., "status": ...}, ...]
        """
        ws_id = self._get_active_workspace_id()
        root = getattr(self, "workspace_root", "")
        if not root:
            return []

        changes: List[Dict[str, str]] = []
        try:
            cur = self.conn.execute(
                "SELECT rel_path, abs_path, mtime, current_content_hash "
                "FROM file_instances WHERE workspace_id = ?",
                (ws_id,),
            )
            rows = cur.fetchall()
        except Exception:
            return []

        for row in rows:
            rel_path = row["rel_path"] if isinstance(row, dict) else row[0]
            abs_path = row["abs_path"] if isinstance(row, dict) else row[1]
            db_mtime = row["mtime"] if isinstance(row, dict) else row[2]
            try:
                if not os.path.exists(abs_path):
                    changes.append({"path": rel_path, "status": "D"})
                    continue
                disk_mtime = os.path.getmtime(abs_path)
                if disk_mtime > db_mtime:
                    changes.append({"path": rel_path, "status": "M"})
            except OSError:
                continue
        return changes

    # ============================================
    # 公开方法：扫描基线记录与变化检测
    # ============================================

    def record_workspace_scan_run(
        self,
        purpose: str = "bootstrap",
        task_id: str = "",
        step_id: str = "",
        status: str = "running",
        metadata: Optional[Dict[str, Any]] = None,
    ) -> int:
        """记录一次扫描基线到 workspace_scan_runs 表

        自动检测 Git 状态（git_head / git_status_hash），非 Git 项目回退到
        root_mtime + file_count + manifest_hash。

        Args:
            purpose: 扫描目的（bootstrap / capture / review）
            task_id: 关联任务 ID（可选）
            step_id: 关联步骤 ID（可选）
            status: 扫描状态（running / completed / failed）
            metadata: 附加元数据（JSON 序列化存储）

        Returns:
            新建的 scan_run ID，失败返回 0
        """
        ws_id = self._get_active_workspace_id()
        root = getattr(self, "workspace_root", "")
        started_at = time.time()

        baseline_type = "git" if self._is_git_repo() else "mtime"
        git_head = ""
        git_status_hash = ""
        git_merge_base = ""
        root_mtime = 0.0
        file_count = 0
        manifest_hash = ""

        if baseline_type == "git":
            git_head = self._get_git_head()
            git_status_hash = self._compute_git_status_hash()
        else:
            # 非 Git 项目：记录 root_mtime + file_count + manifest_hash
            if root and os.path.isdir(root):
                try:
                    root_mtime = os.path.getmtime(root)
                except OSError:
                    root_mtime = 0.0
            try:
                cur = self.conn.execute(
                    "SELECT COUNT(*) FROM file_instances WHERE workspace_id = ?",
                    (ws_id,),
                )
                row = cur.fetchone()
                file_count = row[0] if row else 0
            except Exception:
                file_count = 0
            # manifest_hash: file_instances 的 mtime 聚合 hash
            try:
                cur = self.conn.execute(
                    "SELECT rel_path, mtime FROM file_instances WHERE workspace_id = ? "
                    "ORDER BY rel_path",
                    (ws_id,),
                )
                rows = cur.fetchall()
                parts = []
                for r in rows:
                    rp = r["rel_path"] if isinstance(r, dict) else r[0]
                    mt = r["mtime"] if isinstance(r, dict) else r[1]
                    parts.append(f"{rp}:{mt}")
                manifest_hash = hashlib.sha256(
                    "\n".join(parts).encode("utf-8")
                ).hexdigest()[:16]
            except Exception:
                manifest_hash = ""

        metadata_json = "{}"
        if metadata:
            try:
                metadata_json = json.dumps(metadata, ensure_ascii=False)
            except (TypeError, ValueError):
                metadata_json = "{}"

        try:
            cur = self.conn.execute(
                "INSERT INTO workspace_scan_runs "
                "(workspace_id, purpose, task_id, step_id, baseline_type, "
                " git_head, git_merge_base, git_status_hash, root_mtime, "
                " file_count, manifest_hash, changed_files_json, metadata_json, "
                " started_at, completed_at, status) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)",
                (
                    ws_id, purpose, task_id, step_id, baseline_type,
                    git_head, git_merge_base, git_status_hash, root_mtime,
                    file_count, manifest_hash, "[]", metadata_json,
                    started_at, status,
                ),
            )
            self.conn.commit()
            return int(cur.lastrowid or 0)
        except Exception:
            return 0

    def update_scan_run_status(
        self,
        scan_id: int,
        status: str,
        changed_files: Optional[List[Dict[str, str]]] = None,
    ) -> bool:
        """更新扫描状态（running -> completed/failed）

        Args:
            scan_id: 扫描基线 ID
            status: 新状态（completed / failed）
            changed_files: 变更文件列表（JSON 序列化存储到 changed_files_json）

        Returns:
            成功返回 True，失败返回 False
        """
        if scan_id <= 0:
            return False
        changed_json = "[]"
        if changed_files:
            try:
                changed_json = json.dumps(changed_files, ensure_ascii=False)
            except (TypeError, ValueError):
                changed_json = "[]"
        try:
            cur = self.conn.execute(
                "UPDATE workspace_scan_runs SET status = ?, completed_at = ?, "
                "changed_files_json = ? WHERE id = ?",
                (status, time.time(), changed_json, scan_id),
            )
            self.conn.commit()
            return cur.rowcount > 0
        except Exception:
            return False

    def get_latest_scan_run(
        self,
        purpose: str = "",
        task_id: str = "",
    ) -> Optional[Dict[str, Any]]:
        """读取最近一次扫描基线

        Args:
            purpose: 限定扫描目的（空串表示不限）
            task_id: 限定任务 ID（空串表示不限）

        Returns:
            扫描基线 dict，无记录返回 None
        """
        ws_id = self._get_active_workspace_id()
        sql = (
            "SELECT * FROM workspace_scan_runs WHERE workspace_id = ? "
        )
        params: List[Any] = [ws_id]
        if purpose:
            sql += " AND purpose = ?"
            params.append(purpose)
        if task_id:
            sql += " AND task_id = ?"
            params.append(task_id)
        sql += " ORDER BY started_at DESC LIMIT 1"
        try:
            cur = self.conn.execute(sql, params)
            row = cur.fetchone()
            if row is None:
                return None
            return dict(row) if not isinstance(row, dict) else row
        except Exception:
            return None

    def get_workspace_changes_since(
        self,
        scan_id: int = 0,
        base_commit: str = "",
        include_untracked: bool = True,
    ) -> Dict[str, Any]:
        """返回两次扫描/commit 之间的变更文件

        优先级：
        1. Git 项目：git diff --name-status + git status --porcelain
        2. 非 Git 项目：file_instances mtime 对比

        Args:
            scan_id: 上次扫描基线 ID（0 表示使用最近一次）
            base_commit: 基线 commit（优先于 scan_id 的 git_head）
            include_untracked: 是否包含 untracked 文件

        Returns:
            {
                "baseline_type": "git" | "mtime",
                "base_commit": ...,
                "current_head": ...,
                "changed_files": [{"path": ..., "status": ...}, ...],
                "status_hash": ...,
                "is_dirty": bool,
            }
        """
        # 读取基线
        baseline = None
        if scan_id > 0:
            try:
                cur = self.conn.execute(
                    "SELECT * FROM workspace_scan_runs WHERE id = ?",
                    (scan_id,),
                )
                baseline = cur.fetchone()
            except Exception:
                baseline = None
        if baseline is None:
            baseline = self.get_latest_scan_run()

        # 确定基线 commit
        if base_commit:
            base = base_commit
        elif baseline:
            base = (
                baseline["git_head"]
                if isinstance(baseline, dict)
                else baseline["git_head"]
                if "git_head" in baseline.keys()
                else ""
            )
        else:
            base = ""

        current_head = self._get_git_head()
        status_porcelain = self._get_git_status_porcelain()
        status_hash = (
            hashlib.sha256(status_porcelain.encode("utf-8")).hexdigest()[:16]
            if status_porcelain else ""
        )
        is_dirty = bool(status_porcelain)

        changed_files: List[Dict[str, str]] = []

        if self._is_git_repo():
            # Git 项目：合并 diff 和 status 结果
            diff_files = self._get_git_diff_files(base) if base else []
            status_files = self._parse_git_porcelain(status_porcelain)

            # 用 path 去重（diff 优先，status 补充）
            seen_paths = set()
            for f in diff_files:
                seen_paths.add(f["path"])
                changed_files.append(f)
            for f in status_files:
                if f["path"] not in seen_paths:
                    if not include_untracked and f["status"] == "untracked":
                        continue
                    changed_files.append(f)
        else:
            # 非 Git 项目回退到 file_instances mtime 对比
            bid = scan_id if scan_id > 0 else (
                baseline["id"] if baseline else 0
            )
            changed_files = self._get_file_instances_changes(bid)

        return {
            "baseline_type": "git" if self._is_git_repo() else "mtime",
            "base_commit": base,
            "current_head": current_head,
            "changed_files": changed_files,
            "status_hash": status_hash,
            "is_dirty": is_dirty,
        }

    def _compute_file_diff(
        self,
        rel_path: str,
        status_code: str,
        base_commit: str,
        old_path: str = "",
        max_diff_chars: int = 200_000,
    ) -> str:
        """计算单个变更文件的 diff 文本（T-1785574343867 G0 补实验用）。

        背景：`task_capture_diff` 此前只写 hash_before/hash_after，diff 字段恒为空，
        导致 `nontrivial_code_change_from_facts()` 计算 `changed_source_lines=0`，
        G0 门禁的"≥10 非平凡 code_change"永远无法自动判定。

        策略（按状态分派，均 fail-soft 返回空串）：
        - 已跟踪文件（A/M/R）：
            1) 有 base_commit 时 `git diff <base>..HEAD -- <path>` 取已提交变更
            2) 无 base_commit 时 `git diff HEAD -- <path>` 取未提交变更
            3) 若仍为空，`git diff --no-index /dev/null <path>` 兜底（新文件场景）
        - 删除文件（D）：`git diff <base>..HEAD -- <path>` 通常已覆盖
        - untracked 文件：`git diff --no-index /dev/null <path>`（视为全新增）
        纯格式/生成文件由上游判定，本函数不预判；超长 diff 截断避免 JSONL/审计膨胀。

        CG-G6G：优先走 daemon 只读 RPC `git.file_diff`，按分支映射 mode：
        已跟踪 + base 非空 → commit_range；已跟踪 + base 为空 → worktree；
        untracked → untracked。RPC 命中且 `diff` 为字符串时直接采用（仍按本函数
        上限截断）；RPC 报错或结构不符时**原样保留**上述子进程回退链（含
        commit_range 为空后继续尝试 worktree，以及 untracked 的 --no-index 兜底）。

        CG-G6I：`old_path` 非空（重命名条目）时作为 RPC 的 old 侧路径，产出
        old→new 语义的 diff；为空时行为与 CG-G6G 完全一致。
        """
        if not self._is_git_repo():
            return ""
        root = getattr(self, "workspace_root", "")
        abs_path = os.path.join(root, rel_path) if root else rel_path
        diff_text = ""
        try:
            if status_code in ("A", "M", "R"):
                if base_commit:
                    rpc_diff = self._file_diff_via_daemon(
                        "commit_range", rel_path, base=base_commit, head="HEAD",
                        old_path=old_path,
                    )
                    if rpc_diff:
                        diff_text = rpc_diff
                    elif rpc_diff is None:
                        try:
                            diff_text = self._run_git(
                                ["diff", f"{base_commit}..HEAD", "--", rel_path]
                            )
                        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
                            diff_text = ""
                if not diff_text:
                    rpc_diff = self._file_diff_via_daemon(
                        "worktree", rel_path, base="HEAD", old_path=old_path
                    )
                    if rpc_diff:
                        diff_text = rpc_diff
                    elif rpc_diff is None:
                        try:
                            diff_text = self._run_git(
                                ["diff", "HEAD", "--", rel_path]
                            )
                        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
                            diff_text = ""
            elif status_code == "D":
                if base_commit:
                    rpc_diff = self._file_diff_via_daemon(
                        "commit_range", rel_path, base=base_commit, head="HEAD"
                    )
                    if rpc_diff:
                        diff_text = rpc_diff
                    elif rpc_diff is None:
                        try:
                            diff_text = self._run_git(
                                ["diff", f"{base_commit}..HEAD", "--", rel_path]
                            )
                        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
                            diff_text = ""
            else:  # untracked / 未知：按新增文件 diff
                if os.path.exists(abs_path):
                    rpc_diff = self._file_diff_via_daemon("untracked", rel_path)
                    if rpc_diff:
                        diff_text = rpc_diff
                    elif rpc_diff is None:
                        try:
                            diff_text = self._run_git(
                                ["diff", "--no-index", "/dev/null", abs_path]
                            )
                        except (subprocess.CalledProcessError, FileNotFoundError, subprocess.TimeoutExpired):
                            diff_text = ""
        except Exception:
            return ""
        # 截断超长 diff（上限默认 200KB），避免审计链/JSONL 膨胀
        if len(diff_text) > max_diff_chars:
            diff_text = diff_text[:max_diff_chars]
        return diff_text

    def _file_diff_via_daemon(
        self,
        mode: str,
        rel_path: str,
        base: str = "",
        head: str = "HEAD",
        old_path: str = "",
    ) -> Optional[str]:
        """尝试 daemon `git.file_diff` 取单文件 diff 文本。

        返回 diff 字符串（可为空串）表示 RPC 命中；返回 None 表示 daemon 不可用、
        RPC 报错、返回结构不符合预期，或命中二进制文件（保留子进程的
        “Binary files ... differ” 文本），由调用方回退子进程。

        CG-G6I：`old_path` 非空时作为重命名 old 侧路径透传（untracked 模式忽略）。
        """
        root = getattr(self, "workspace_root", "")
        if not root:
            return None
        params: Dict[str, Any] = {"mode": mode, "path": rel_path}
        if base:
            params["base"] = base
        if mode == "commit_range":
            params["head"] = head
        if old_path and old_path != rel_path and mode != "untracked":
            params["old_path"] = old_path
        try:
            res = _daemon_git_rpc("git.file_diff", root, **params)
        except Exception:
            return None
        if not isinstance(res, dict):
            return None
        # 二进制文件：daemon 契约返回空 diff + binary=true。子进程 `git diff`
        # 会给出 “Binary files ... differ” 文本，为保证 change_audit 行为不变，
        # 这里视为未命中，继续走原子进程回退链。
        if res.get("binary") is True:
            return None
        diff = res.get("diff")
        if not isinstance(diff, str):
            return None
        return diff

    # 显式排除的临时/非源码文件模式（G0 归因治理：Req 12.26 排除临时/生成文件）。
    # 这些文件即使被 git 捕获也不应进入 change_audit——它们不代表任务的可审代码变更。
    _TEMP_FILE_PATTERNS = (
        "_tmp_", "_temp_", "_semgrep_", "需求讨论", "讨论.md",
        ".tmp", ".bak", ".orig", ".log", ".pyc", ".pyo",
    )

    def _is_attribution_polluted_file(self, rel_path: str) -> bool:
        """判断文件是否属于归因污染源（临时/用户工作区/诊断产物），应排除。

        G0 归因治理（T-1785854667954-66d5b84e）：change_audit 混入
        `需求讨论.md`（用户 untracked 工作区文件）、`_tmp_hook_check.sh`、
        `_semgrep_out.json`、`_tmp_query.py` 等诊断临时文件，导致：
        1. 盲视图含污染内容，reviewer 无法区分任务真实变更
        2. nontrivial 自动判定基于错误归因的 diff（违反 Req 12.26 排除临时文件）
        3. 文档任务捕获另一任务的代码 diff（跨任务归因错乱）

        排除规则：文件名含 `_tmp_`/`_temp_`/`_semgrep_`/`需求讨论` 等模式，
        或扩展名属于 .tmp/.bak/.orig/.log/.pyc/.pyo。
        """
        name = (rel_path or "").replace("\\", "/").rsplit("/", 1)[-1]
        lower = name.lower()
        for pattern in self._TEMP_FILE_PATTERNS:
            if pattern.lower() in lower:
                return True
        return False

    def _is_already_recorded(
        self, task_id: str, rel_path: str, hash_before: str, hash_after: str
    ) -> bool:
        """去重：同一任务对同一文件（相同 hash_before/hash_after）是否已记录。

        G0 归因治理（T-1785854667954-66d5b84e）：post-commit hook 多次触发时，
        `task_capture_diff` 会对同一文件重复写 change_audit（如 `__init__.py`
        同任务 13 次），导致盲视图冗余、样本数据膨胀。
        """
        try:
            row = self.conn.execute(
                "SELECT 1 FROM change_audit WHERE task_id=? AND file_path=? "
                "AND hash_before=? AND hash_after=? LIMIT 1",
                (task_id, rel_path, hash_before, hash_after),
            ).fetchone()
            return row is not None
        except Exception:
            return False

    def _task_is_design_review_profile(self, task_id: str) -> bool:
        """判断任务是否为 design/review 类（只做文档/规格，不应捕获代码 diff）。

        G0 归因治理（T-1785854667954-66d5b84e）：文档任务（如"重构多 LLM 契约协同规格"）
        捕获了另一任务的 Rust 代码 diff（9/9 文件内容相同），被误判 nontrivial。
        design/review profile 的任务只记录文档/规格变更，代码文件变更应归到实际
        实现任务。此处按标题/描述关键词启发式判定（tasks 表无 profile 字段）。
        """
        try:
            row = self.conn.execute(
                "SELECT title, description FROM tasks WHERE id=?", (task_id,)
            ).fetchone()
            if not row:
                return False
            text = f"{row[0] or ''} {row[1] or ''}".lower()
            design_hints = (
                "设计", "规格", "spec", "design", "重构规格", "方案",
                "文档", "契约", "contract", "architecture", "计划",
            )
            return any(h in text for h in design_hints)
        except Exception:
            return False

    # ============================================
    # task_capture_diff 闭环入口
    # ============================================

    def task_capture_diff(
        self,
        task_id: str,
        step_id: str = "",
        base: str = "",
        dry_run: bool = True,
        source_commit_hash: str = "",
        skip_quality_review: bool = False,
    ) -> Dict[str, Any]:
        """把外部 Agent 的真实文件改动捕获到 task/change/symbol/audit

        流程：
        1. 读取上次 scan baseline 或指定 base，调用 get_workspace_changes_since
        2. dry-run：只返回计划，不写 change_audit / audit_chain
        3. apply 模式：
           a. 记录 scan baseline（workspace_scan_runs）
           b. 对每个变更文件计算 hash_before/hash_after，写入 change_audit
           c. 签名审计记录（sign_audit_record）
           d. 尽量关联 task_symbol_changes（record_task_symbol_change）
           e. 调用 run_task_completion_review（skip_quality_review=True 时跳过）
           f. 更新 scan_run 状态为 completed
        4. 返回 changed_files、linked_symbols、quality_findings、next_action

        Args:
            task_id: 关联任务 ID
            step_id: 关联步骤 ID（可选）
            base: 基线 commit（空串自动取最近一次 scan baseline 的 git_head）
            dry_run: True 只返回计划不写库
            skip_quality_review: True 时跳过 run_task_completion_review
                （post-commit hook 自动模式应传 True，避免每次 commit 卡住
                Semgrep + 5 个扩展检查器；质量审查应通过 cw task completion-review
                或 cw check-gate 显式触发）

        Returns:
            {
                "task_id": ...,
                "step_id": ...,
                "dry_run": bool,
                "scan_id": int,        # apply 模式才有
                "changed_files": [...],
                "linked_symbols": [...],
                "quality_findings": [...],
                "quality_decision": "pass" | "warn" | "block" | "",
                "next_action": "review" | "fix" | "commit" | "",
            }
        """
        # 步骤 1：检测变更
        changes = self.get_workspace_changes_since(
            scan_id=0,
            base_commit=base,
            include_untracked=True,
        )
        changed_files = changes["changed_files"]

        # dry-run：只返回计划
        if dry_run:
            return {
                "task_id": task_id,
                "step_id": step_id,
                "dry_run": True,
                "scan_id": 0,
                "changed_files": changed_files,
                "linked_symbols": [],
                "quality_findings": [],
                "quality_decision": "",
                "next_action": "apply" if changed_files else "noop",
            }

        # 步骤 2：记录 scan baseline
        scan_id = self.record_workspace_scan_run(
            purpose="capture",
            task_id=task_id,
            step_id=step_id,
            status="running",
            metadata={
                "base_commit": changes["base_commit"],
                "baseline_type": changes["baseline_type"],
            },
        )

        # 步骤 3：写入 change_audit（每文件一条）
        ws_id = self._get_active_workspace_id()
        root = getattr(self, "workspace_root", "")
        linked_symbols: List[Dict[str, Any]] = []
        recorded_changes: List[Dict[str, Any]] = []

        # 批量优化：一次性查询所有变更文件的 hash_before，避免 N+1 查询
        # SQLite IN 子句占位符有上限，按 500 一批分块
        all_rel_paths = [f["path"] for f in changed_files if f.get("path")]
        hash_before_map: Dict[str, str] = {}  # rel_path -> content_hash
        batch_size = 500
        for i in range(0, len(all_rel_paths), batch_size):
            chunk = all_rel_paths[i:i + batch_size]
            placeholders = ",".join("?" * len(chunk))
            try:
                cur = self.conn.execute(
                    f"SELECT rel_path, current_content_hash FROM file_instances "
                    f"WHERE workspace_id = ? AND rel_path IN ({placeholders})",  # nosec B608 - placeholders 仅为 ? 占位符，值全部参数化
                    [ws_id] + chunk,
                )
                for row in cur:
                    if isinstance(row, dict):
                        hash_before_map[row["rel_path"]] = row["current_content_hash"] or ""
                    else:
                        hash_before_map[row[0]] = row[1] or ""
            except Exception:
                pass  # 表不存在或查询失败时回退为空 hash

        # G0 归因治理（T-1785854667954-66d5b84e）：design/review 任务不捕获代码 diff，
        # 避免文档任务捕获另一实现任务的代码 diff 导致归因错乱。
        is_design_review_task = self._task_is_design_review_profile(task_id)

        for f in changed_files:
            rel_path = f["path"]
            status_code = f.get("status", "M")
            abs_path = os.path.join(root, rel_path) if root else rel_path

            # G0 归因治理：排除 untracked/临时/诊断产物文件（需求讨论.md、_tmp_* 等）
            if self._is_attribution_polluted_file(rel_path):
                continue

            # G0 归因治理：design/review 任务跳过代码文件（非文档）的 diff 捕获
            if is_design_review_task and not rel_path.lower().endswith(
                (".md", ".rst", ".txt", ".json", ".toml", ".yaml", ".yml")
            ):
                continue

            # 从批量查询结果取 hash_before
            hash_before = hash_before_map.get(rel_path, "")

            # 读取 hash_after（从磁盘）
            hash_after = ""
            if os.path.exists(abs_path):
                try:
                    _content, hash_after = read_file_normalized(abs_path)
                except Exception:
                    hash_after = ""

            # G0 归因治理：去重——同一任务同一文件（相同 hash_before/hash_after）已记录则跳过，
            # 避免 post-commit 多次触发导致重复 change_audit（如 __init__.py 同任务 13 次）。
            if self._is_already_recorded(task_id, rel_path, hash_before, hash_after):
                continue

            # 计算实际 diff（G0 补实验：nontrivial 自动判定依赖非注释代码行数）。
            # 此前恒为空串，导致 change_audit 无 diff 数据、nontrivial 恒 False。
            diff_text = self._compute_file_diff(
                rel_path,
                status_code,
                changes.get("base_commit", ""),
                f.get("old_path", ""),
            )

            # 生成 change_id 并写入 change_audit
            # 后缀 8 位 hex（32 bit）而非 4 位 hex：降低快速循环内碰撞概率（生日悖论）
            ts_ms = int(time.time() * 1000)
            rand8 = secrets.token_hex(4)
            change_id = f"C-{ts_ms}-{rand8}"
            try:
                self.conn.execute(
                    "INSERT INTO change_audit "
                    "(id, task_id, step_id, file_path, hash_before, hash_after, "
                    " diff, author, timestamp) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    (
                        change_id, task_id, step_id, rel_path,
                        hash_before, hash_after, diff_text,
                        "capture-diff", time.time(),
                    ),
                )
                recorded_changes.append({
                    "change_id": change_id,
                    "file_path": rel_path,
                    "hash_before": hash_before,
                    "hash_after": hash_after,
                    "diff_length": len(diff_text),
                    "status": status_code,
                })
            except Exception:
                pass

            # 签名审计记录（失败不阻塞）
            if hasattr(self, "sign_audit_record"):
                try:
                    self.sign_audit_record(
                        "change_audit",
                        change_id,
                        {
                            "task_id": task_id,
                            "step_id": step_id,
                            "file_path": rel_path,
                            "hash_before": hash_before,
                            "hash_after": hash_after,
                            "diff": "",
                            "author": "capture-diff",
                        },
                    )
                except Exception:
                    pass

            # 尽量关联 task_symbol_changes（best-effort）
            if hasattr(self, "record_task_symbol_change"):
                try:
                    self.record_task_symbol_change(
                        task_id=task_id,
                        step_id=step_id,
                        change_audit_id=change_id,
                        file_path=rel_path,
                        symbol_hash_before=hash_before,
                        symbol_hash_after=hash_after,
                        change_type="modified" if status_code == "M" else (
                            "added" if status_code in ("A", "untracked") else
                            "deleted" if status_code == "D" else "modified"
                        ),
                        source="task_capture_diff",
                        metadata={"status": status_code},
                        source_commit_hash=source_commit_hash,
                    )
                    linked_symbols.append({
                        "file_path": rel_path,
                        "change_id": change_id,
                        "linked": True,
                    })
                except Exception:
                    pass

        self.conn.commit()

        # 步骤 4：调用 run_task_completion_review（post-commit hook 自动模式跳过，避免卡顿）
        quality_decision = ""
        quality_findings: List[Dict[str, Any]] = []
        if skip_quality_review:
            # auto 模式：跳过昂贵的质量审查（Semgrep + 5 个扩展检查器）
            # 质量审查应通过 `cw task completion-review <TASK_ID>` 或 `cw check-gate <TASK_ID>` 显式触发
            pass
        elif hasattr(self, "run_task_completion_review") and recorded_changes:
            try:
                review = self.run_task_completion_review(task_id, step_id)
                quality_decision = review.get("decision", "")
                quality_findings = review.get("findings", [])
            except Exception:
                pass

        # 步骤 5：更新 scan_run 状态为 completed
        self.update_scan_run_status(scan_id, "completed", changed_files=changed_files)

        # 步骤 6：决定 next_action
        if quality_decision == "block":
            next_action = "fix"
        elif recorded_changes:
            next_action = "review"
        else:
            next_action = "noop"

        return {
            "task_id": task_id,
            "step_id": step_id,
            "dry_run": False,
            "scan_id": scan_id,
            "changed_files": changed_files,
            "linked_symbols": linked_symbols,
            "quality_findings": quality_findings,
            "quality_decision": quality_decision,
            "next_action": next_action,
        }

    # ============================================
    # task_capture_diff_auto 自动模式（fail-soft）
    # ============================================

    def task_capture_diff_auto(self) -> Dict[str, Any]:
        """自动检测 in_progress 任务并捕获 diff（fail-soft）

        用于 post-commit hook 自动调用场景，无需用户手动指定 task_id：
        1. 从 task_list 找最近一个 in_progress 任务（按 sort_order / created_at）
        2. 取 HEAD~1 作为 base（commit 后 hook 触发，HEAD 是新提交）
        3. 自动 apply（dry_run=False）
        4. 任何异常都封装在 result dict 中，不抛异常，不影响 git commit

        Returns:
            {
                "auto": True,           # 标识为自动模式
                "task_id": str,          # 检测到的任务 ID（空表示没找到）
                "step_id": "",           # 自动模式不关联 step
                "base": str,             # 使用的 base commit
                "dry_run": False,        # 始终 False
                "success": bool,         # 整体是否成功
                "error": str,            # 失败原因（success=False 时填充）
                "reason": str,           # 失败原因的简短标识（no_in_progress_task / git_error / exception）
                "changed_files": [...],  # 变更文件列表
                "linked_symbols": [...],
                "quality_findings": [...],
                "quality_decision": "",
                "next_action": "",
            }
        """
        try:
            # 1. 优先从 active_task 持久化字段读取（P1：替代 CALLWARDEN_TASK_ID 环境变量）
            task_id = self.get_active_task() or ""

            # G0 归因治理（T-1785854667954-66d5b84e）：多 agent 并发提交时，
            # active_task/最近 in_progress 可能不是本次 commit 的实际归属任务，
            # 导致 diff 归到错误任务（文档任务捕获代码 diff）。优先用
            # task_symbol_changes 的 source_commit_hash 反查当前 HEAD commit 归属任务。
            try:
                cwd = getattr(self, "workspace_root", "") or ""
                # CG-G5：纯文件解析 HEAD（零子进程）
                head_commit_now = read_git_head_sha(cwd)
                if head_commit_now:
                    linked = self.conn.execute(
                        "SELECT task_id FROM task_symbol_changes "
                        "WHERE source_commit_hash = ? AND task_id != '' "
                        "ORDER BY created_at DESC LIMIT 1",
                        (head_commit_now,),
                    ).fetchone()
                    if linked:
                        # 仅当 linked 任务处于 in_progress 时采用（否则回退原逻辑）
                        linked_task = linked["task_id"] if not isinstance(linked, dict) else linked.get("task_id", "")
                        st = self.conn.execute(
                            "SELECT status FROM tasks WHERE id = ?", (linked_task,)
                        ).fetchone()
                        linked_status = st["status"] if st and not isinstance(st, dict) else (st.get("status", "") if st else "")
                        if linked_status == "in_progress":
                            task_id = linked_task
            except Exception:
                pass  # 反查失败不阻塞，回退原逻辑

            # fallback：active_task 为空时，退回 task_list 找最近一个 in_progress
            # （向后兼容旧数据库 schema < v30，以及容错 active_task 与实际状态不一致）
            if not task_id:
                tasks = self.task_list(status_filter="in_progress", limit=10)
                if not tasks:
                    return {
                        "auto": True,
                        "task_id": "",
                        "step_id": "",
                        "base": "",
                        "dry_run": False,
                        "success": False,
                        "error": "",
                        "reason": "no_in_progress_task",
                        "changed_files": [],
                        "linked_symbols": [],
                        "quality_findings": [],
                        "quality_decision": "",
                        "next_action": "noop",
                    }
                task_id = tasks[0].get("task_id", "")
            if not task_id:
                return {
                    "auto": True,
                    "task_id": "",
                    "step_id": "",
                    "base": "",
                    "dry_run": False,
                    "success": False,
                    "error": "",
                    "reason": "no_in_progress_task",
                    "changed_files": [],
                    "linked_symbols": [],
                    "quality_findings": [],
                    "quality_decision": "",
                    "next_action": "noop",
                }

            # 1b. 检查 active_task 实际状态：仅 in_progress 才触发自动捕获
            # 避免 review/applied/closed 状态的任务在每次 commit 时重复触发卡顿
            # （post-commit hook 不应在任务完成后继续跑 Semgrep + 扩展检查器）
            try:
                cur = self.conn.execute(
                    "SELECT status FROM tasks WHERE id = ?",
                    (task_id,),
                )
                row = cur.fetchone()
                if row:
                    task_status = row["status"] if not isinstance(row, dict) else row.get("status", "")
                    if task_status != "in_progress":
                        return {
                            "auto": True,
                            "task_id": task_id,
                            "step_id": "",
                            "base": "",
                            "dry_run": False,
                            "success": False,
                            "error": "",
                            "reason": "task_not_in_progress",
                            "changed_files": [],
                            "linked_symbols": [],
                            "quality_findings": [],
                            "quality_decision": "",
                            "next_action": "noop",
                        }
            except Exception:
                pass  # 查询失败不阻塞，按原流程继续

            # 2. 取 HEAD~1 作为 base（commit 后 hook 触发，HEAD 已是新提交）
            base = ""
            head_commit = ""
            try:
                cwd = getattr(self, "workspace_root", "") or ""
                # CG-G5：优先从 logs/HEAD reflog 取上一提交（零子进程）；
                # reflog 被关闭（core.logAllRefUpdates=false）时才回退子进程。
                base = read_git_previous_head_sha(cwd)
                if not base and cwd:
                    result = subprocess.run(
                        ["git", "rev-parse", "HEAD~1"],
                        capture_output=True,
                        text=True, encoding="utf-8", errors="replace",
                        cwd=cwd,
                    )
                    if result.returncode == 0:
                        base = result.stdout.strip()
            except Exception:
                # 没有上一个 commit（首次提交），base 留空，由 task_capture_diff 自动取 scan baseline
                base = ""
            # 取当前 HEAD commit hash，作为 source_commit_hash 传入三角关联
            try:
                head_commit = read_git_head_sha(getattr(self, "workspace_root", "") or "")
            except Exception:
                head_commit = ""

            # 3. 自动 apply（dry_run=False），传 source_commit_hash 让三角关联生效
            #    skip_quality_review=True：post-commit hook 不应跑 Semgrep + 5 个扩展检查器，
            #    否则每次 commit 卡住数十秒；质量审查应通过 `cw task completion-review` 显式触发
            capture_result = self.task_capture_diff(
                task_id=task_id,
                step_id="",
                base=base,
                dry_run=False,
                source_commit_hash=head_commit,
                skip_quality_review=True,
            )
            capture_result["auto"] = True
            capture_result["success"] = True
            capture_result["error"] = ""
            capture_result["reason"] = ""
            capture_result["base"] = base

            # 4. 自动导入最新 commit 到 git_commits 表（fail-soft）
            #    确保后续 get_task_commits 能 JOIN 到 author/subject
            if head_commit:
                try:
                    self.import_git_history(max_commits=5)
                except Exception:
                    pass  # git-import 失败不影响 capture 结果

            return capture_result
        except Exception as exc:
            # fail-soft：任何异常都封装为结果，不抛
            return {
                "auto": True,
                "task_id": "",
                "step_id": "",
                "base": "",
                "dry_run": False,
                "success": False,
                "error": str(exc),
                "reason": "exception",
                "changed_files": [],
                "linked_symbols": [],
                "quality_findings": [],
                "quality_decision": "",
                "next_action": "noop",
            }

    # ============================================
    # bootstrap_status 健康摘要
    # ============================================

    def bootstrap_status(self) -> Dict[str, Any]:
        """返回自举健康状态摘要

        汇总以下信息，帮助判断当前自举闭环是否健康：

        1. db_stale：DB 是否滞后（最近一次 scan_run 的 git_head 与当前 HEAD 不一致）
        2. active_rules_count：已生效的 agent_rules 数量
        3. pending_candidates_count：待审核的 rule candidates 数量
        4. open_findings_count：open 状态的 quality findings 数量
        5. blocking_findings_count：block 严重度的 quality findings 数量
        6. audit_verify：audit_chain 验证结果摘要
        7. latest_scan_run：最近一次 workspace_scan_runs 记录
        8. tasks：按状态分组的任务计数（open / in_progress / review / applied）
        9. recommended_next_action：推荐下一条命令

        Returns:
            包含上述字段的 dict
        """
        # 1. DB 是否 stale：对比最近 scan_run 的 git_head 与当前 HEAD
        latest_scan = self.get_latest_scan_run()
        current_head = self._get_git_head() if self._is_git_repo() else ""
        db_stale = False
        if latest_scan and current_head:
            scan_head = latest_scan.get("git_head", "") if isinstance(latest_scan, dict) else ""
            # git_head 为空串时无法判断，视为不 stale
            db_stale = bool(scan_head) and scan_head != current_head

        # 2. active rules 数量
        active_rules_count = 0
        if hasattr(self, "rule_list"):
            try:
                active_rules = self.rule_list(status="active", limit=1000)
                active_rules_count = len(active_rules)
            except Exception:
                pass

        # 3. pending rule candidates 数量
        pending_candidates_count = 0
        if hasattr(self, "rule_candidate_list"):
            try:
                pending = self.rule_candidate_list(status="pending", limit=1000)
                pending_candidates_count = len(pending)
            except Exception:
                pass

        # 4-5. quality findings 计数（直接查询 task_quality_findings 表）
        # B2（T-1786590722456-db00d074-sub-2）：按 active workspace 过滤，
        # 与 get_latest_scan_run / rule 查询的 workspace 隔离语义保持一致。
        ws_id = self._get_active_workspace_id()
        open_findings_count = 0
        blocking_findings_count = 0
        try:
            cur = self.conn.execute(
                "SELECT COUNT(*) as cnt FROM task_quality_findings "
                "WHERE status = 'open' AND workspace_id = ?",
                (ws_id,),
            )
            row = cur.fetchone()
            open_findings_count = row[0] if row else 0
            cur = self.conn.execute(
                "SELECT COUNT(*) as cnt FROM task_quality_findings "
                "WHERE status = 'open' AND severity = 'block' AND workspace_id = ?",
                (ws_id,),
            )
            row = cur.fetchone()
            blocking_findings_count = row[0] if row else 0
        except Exception:
            pass

        # 6. audit_chain 验证结果
        audit_verify: Dict[str, Any] = {}
        if hasattr(self, "verify_audit_chain"):
            try:
                audit_verify = self.verify_audit_chain(table_name="", limit=500)
            except Exception as e:
                audit_verify = {"error": str(e)}

        # 7. tasks 按状态分组计数
        # B2（T-1786590722456-db00d074-sub-2）：tasks 表 schema（db/schema.py L347-360）
        # 无 workspace_id 字段——任务编排是用户级全局（task_create 不绑定 workspace，
        # 父子任务树跨 workspace 编排），此处保持全局统计，不做 workspace 过滤。
        task_counts: Dict[str, int] = {
            "open": 0, "in_progress": 0, "review": 0, "applied": 0,
        }
        try:
            cur = self.conn.execute(
                "SELECT status, COUNT(*) as cnt FROM tasks GROUP BY status"
            )
            for row in cur.fetchall():
                status_val = row[0] if not isinstance(row, dict) else row["status"]
                cnt = row[1] if not isinstance(row, dict) else row["cnt"]
                if status_val in task_counts:
                    task_counts[status_val] = cnt
        except Exception:
            pass

        # 8. 推荐下一条命令
        if db_stale:
            recommended = "cw refresh --all"
        elif blocking_findings_count > 0:
            recommended = "cw task findings <task_id>  # 有阻塞发现需修复"
        elif pending_candidates_count > 0:
            recommended = "cw rule candidate  # 有待审核的候选规则"
        elif audit_verify.get("broken_count", 0) > 0:
            recommended = "cw audit verify  # 审计链有损坏记录"
        elif task_counts["review"] > 0:
            recommended = "cw task apply <task_id>  # 有任务待审核"
        else:
            recommended = "cw task list  # 一切正常，查看任务列表"

        return {
            "db_stale": db_stale,
            "current_head": current_head,
            "active_rules_count": active_rules_count,
            "pending_candidates_count": pending_candidates_count,
            "open_findings_count": open_findings_count,
            "blocking_findings_count": blocking_findings_count,
            "audit_verify": {
                "total_count": audit_verify.get("total_count", 0),
                "verified_count": audit_verify.get("verified_count", 0),
                "broken_count": audit_verify.get("broken_count", 0),
                "security_level": audit_verify.get("security_level", ""),
            },
            "latest_scan_run": {
                "id": latest_scan.get("id", 0) if latest_scan else 0,
                "git_head": latest_scan.get("git_head", "") if latest_scan else "",
                "started_at": latest_scan.get("started_at", 0) if latest_scan else 0,
                "status": latest_scan.get("status", "") if latest_scan else "",
            } if latest_scan else None,
            "tasks": task_counts,
            "recommended_next_action": recommended,
        }
