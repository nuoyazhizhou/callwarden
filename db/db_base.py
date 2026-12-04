"""
db.py
=====

代码知识图谱数据库核心类。

提供数据库基础操作、源码解析、版本管理、查询接口等核心功能。
通过 Mixin 模式扩展调用链分析、缺陷检测、覆盖率统计等高级功能。
"""

from __future__ import annotations
# R5-P0-1: 彻底断开顶层 parsers 导入（frozen bundle 排除 callwarden.parsers）
# ModuleResolver / CallResolver / RustParser 都在 _try_init_resolvers /
# _try_init_rust_parser 中懒加载。frozen 包无 callwarden.parsers 时，
# CodeGraphDB 仍可初始化，仅 Rust mod_decls 提取降级。
from .schema import (
    SCHEMA_VERSION,
    SCHEMA_TABLES_SQL,
    SCHEMA_INDEXES_SQL,
    ensure_session_fts_schema,
)
from .. import config as _config_module

import os
import re
import sqlite3
import threading
import time
from typing import Any, Dict, List, Optional

from ..config import (
    norm_path, detect_project_root, get_default_workspace_name, get_project_db_path,
    workspace_identity_key,
)
from ..i18n import t

# 计算项目根目录（callwarden 包自身的根目录）
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PACKAGES_DIR = os.path.dirname(SCRIPT_DIR)  # callwarden/ 根目录
PROJECT_ROOT = PACKAGES_DIR

# 为 config 模块补充 PROJECT_ROOT（兼容其他模块的导入）
if not hasattr(_config_module, 'PROJECT_ROOT'):
    _config_module.PROJECT_ROOT = PROJECT_ROOT


# ============================================
# git HEAD 纯文件解析（CG-G5：零子进程）
# ============================================
#
# daemon 侧（Rust）已统一走 gix；Python 侧原先用 `git rev-parse HEAD` 子进程，
# 在 Windows 上每次派生都有进程创建 + AV 扫描成本。HEAD 解析只需要几个小文件读：
#   HEAD →（ref:）loose ref → packed-refs；worktree 经 commondir 定位主仓 refs。

def _is_hex_sha(value: str) -> bool:
    """40 位小写十六进制对象 id。"""
    return len(value) == 40 and all(c in "0123456789abcdef" for c in value)


def resolve_git_dir(workspace_root: str) -> Optional[str]:
    """定位 workspace 的 git dir（``.git`` 目录或 ``.git`` 指针文件）；非仓库返回 None。"""
    entry = os.path.join(workspace_root, ".git")
    if os.path.isdir(entry):
        return entry
    if os.path.isfile(entry):
        try:
            with open(entry, "r", encoding="utf-8") as f:
                first_line = f.readline().strip()
        except (OSError, UnicodeDecodeError):
            return None
        if first_line.startswith("gitdir:"):
            gitdir = first_line[len("gitdir:"):].strip()
            if not os.path.isabs(gitdir):
                gitdir = os.path.join(workspace_root, gitdir)
            gitdir = os.path.normpath(gitdir)
            return gitdir if os.path.isdir(gitdir) else None
    return None


def _git_common_dir(git_dir: str) -> str:
    """worktree 的 refs 在主仓：``<git_dir>/commondir`` 指向它。"""
    try:
        with open(os.path.join(git_dir, "commondir"), "r", encoding="utf-8") as f:
            common = f.readline().strip()
        if common:
            if not os.path.isabs(common):
                common = os.path.join(git_dir, common)
            common = os.path.normpath(common)
            if os.path.isdir(common):
                return common
    except (OSError, UnicodeDecodeError):
        pass
    return git_dir


def _read_head_ref_sha(git_dir: str, ref: str) -> str:
    """读取 ref 的 sha：loose ref → packed-refs；缺失返回空串。"""
    common = _git_common_dir(git_dir)
    for base in (common, git_dir):
        try:
            with open(os.path.join(base, *ref.split("/")), "r", encoding="utf-8") as f:
                sha = f.readline().strip()
            if _is_hex_sha(sha):
                return sha
        except (OSError, UnicodeDecodeError):
            pass
    for base in (common, git_dir):
        try:
            with open(os.path.join(base, "packed-refs"), "r", encoding="utf-8") as f:
                for line in f:
                    line = line.strip()
                    if not line or line.startswith("#") or line.startswith("^"):
                        continue
                    parts = line.split(" ", 1)
                    if len(parts) == 2 and parts[1] == ref and _is_hex_sha(parts[0]):
                        return parts[0]
        except (OSError, UnicodeDecodeError):
            pass
    return ""


def read_git_head_sha(workspace_root: str) -> str:
    """当前 HEAD 的 commit sha（零子进程）；非仓库 / unborn / 读取失败返回空串。"""
    if not workspace_root:
        return ""
    git_dir = resolve_git_dir(workspace_root)
    if git_dir is None:
        return ""
    try:
        with open(os.path.join(git_dir, "HEAD"), "r", encoding="utf-8") as f:
            head = f.readline().strip()
    except (OSError, UnicodeDecodeError):
        return ""
    if head.startswith("ref:"):
        return _read_head_ref_sha(git_dir, head[len("ref:"):].strip())
    return head if _is_hex_sha(head) else ""


def read_git_previous_head_sha(workspace_root: str) -> str:
    """HEAD~1 的 commit sha：优先读 ``logs/HEAD`` reflog 最后一条的 old sha。

    post-commit hook 场景下最后一条 reflog 正是「本次提交」，其 old 即 HEAD~1
    （与 ``git rev-parse HEAD~1`` 等价）。reflog 被关闭 / 缺失时返回空串，
    由调用方决定是否回退子进程。
    """
    if not workspace_root:
        return ""
    git_dir = resolve_git_dir(workspace_root)
    if git_dir is None:
        return ""
    try:
        with open(os.path.join(git_dir, "logs", "HEAD"), "r", encoding="utf-8") as f:
            lines = [line.strip() for line in f if line.strip()]
    except (OSError, UnicodeDecodeError):
        return ""
    if not lines:
        return ""
    parts = lines[-1].split()
    if len(parts) >= 2 and _is_hex_sha(parts[0]):
        return parts[0]
    return ""


# Role Worker 三表 DDL（v60 schema compat，Python/Rust 同形）。抽成语句元组而非
# executescript：executescript 会隐式提交外层事务，破坏 _migrate_schema 原子回滚。
ROLE_WORKER_SCHEMA_STATEMENTS = (
    """
    CREATE TABLE IF NOT EXISTS role_workers (
        role_worker_id TEXT PRIMARY KEY,
        owner_key TEXT NOT NULL,
        role TEXT NOT NULL CHECK(role IN ('executor','reviewer','adjudicator')),
        credential_hash TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','revoked')),
        created_at REAL NOT NULL,
        revoked_at REAL NOT NULL DEFAULT 0,
        revocation_reason TEXT NOT NULL DEFAULT ''
    )
    """,
    """
    CREATE INDEX IF NOT EXISTS idx_role_workers_owner
        ON role_workers(owner_key, status)
    """,
    """
    CREATE TABLE IF NOT EXISTS role_worker_instances (
        role_instance_id TEXT PRIMARY KEY,
        role_worker_id TEXT NOT NULL REFERENCES role_workers(role_worker_id),
        owner_key TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'active',
        created_at REAL NOT NULL,
        retired_at REAL NOT NULL DEFAULT 0
    )
    """,
    """
    CREATE INDEX IF NOT EXISTS idx_role_worker_instances_worker
        ON role_worker_instances(role_worker_id, status)
    """,
    """
    CREATE TABLE IF NOT EXISTS role_runtime_provenance (
        event_id TEXT PRIMARY KEY,
        workspace_id INTEGER NOT NULL,
        task_id TEXT NOT NULL DEFAULT '',
        action_type TEXT NOT NULL,
        role_worker_id TEXT NOT NULL,
        role_instance_id TEXT NOT NULL,
        role_session_id TEXT NOT NULL,
        runtime_payload_json TEXT NOT NULL DEFAULT '{}',
        recorded_at REAL NOT NULL
    )
    """,
    """
    CREATE INDEX IF NOT EXISTS idx_role_runtime_provenance_task
        ON role_runtime_provenance(task_id, recorded_at)
    """,
)


def ensure_role_worker_schema(conn: sqlite3.Connection) -> None:
    """P0-L：Role Worker 三表幂等补齐（v60 schema compat，不写授权逻辑）。

    与 Rust `sqlite_query::ensure_role_worker_v60_compat` 及 `db/schema.py` SCHEMA_SQL
    同形；仅做 schema 兼容（CREATE TABLE IF NOT EXISTS），授权/业务判定一律在
    Rust daemon 权威路径，不在 Python 侧实现。
    """
    for statement in ROLE_WORKER_SCHEMA_STATEMENTS:
        conn.execute(statement)
    conn.commit()


# ============================================
# C6：迁移注册表缺口的共享工具
# ============================================
# _get_migrations 曾只登记 2..52、59、61，v53-v58/v60 的迁移实现存在却未注册，
# 导致 _migrate_schema 静默跳过、库被打标 v61 却缺表缺列（fail-open）。这里把
# 迁移补建对象的 DDL 收敛到 canonical SCHEMA_TABLES_SQL 单一真相源，避免迁移
# 手写 DDL 与 schema 双写漂移。

_CREATE_TABLE_RE = re.compile(
    r"CREATE\s+(?:VIRTUAL\s+)?TABLE\s+IF\s+NOT\s+EXISTS\s+([A-Za-z_][A-Za-z0-9_]*)",
    re.IGNORECASE,
)
_CANONICAL_TABLE_STATEMENTS: Optional[Dict[str, str]] = None

# v57 向既有任务协同表补入的 provenance/normalization 列，与 SCHEMA_SQL 同形。
TASK_CONTRACT_V57_COLUMNS: Dict[str, List[tuple]] = {
    "task_contract_revisions": [
        ("normalization_version", "TEXT DEFAULT ''"),
        ("normalization_rules_hash", "TEXT DEFAULT ''"),
    ],
    "task_verdict_events": [
        ("step_id", "TEXT DEFAULT ''"),
        ("role_contract_lineage_id", "TEXT DEFAULT ''"),
        ("role_contract_revision_id", "TEXT DEFAULT ''"),
        ("role_contract_revision", "INTEGER DEFAULT 0"),
        ("role_contract_hash", "TEXT DEFAULT ''"),
        ("canonicalization_version", "TEXT DEFAULT ''"),
        ("canonicalization_rules_hash", "TEXT DEFAULT ''"),
        ("normalization_version", "TEXT DEFAULT ''"),
        ("normalization_rules_hash", "TEXT DEFAULT ''"),
    ],
    "task_gate_decisions": [
        ("step_id", "TEXT DEFAULT ''"),
        ("role_contract_lineage_id", "TEXT DEFAULT ''"),
        ("role_contract_revision_id", "TEXT DEFAULT ''"),
        ("role_contract_revision", "INTEGER DEFAULT 0"),
        ("role_contract_hash", "TEXT DEFAULT ''"),
        ("canonicalization_version", "TEXT DEFAULT ''"),
        ("canonicalization_rules_hash", "TEXT DEFAULT ''"),
        ("normalization_version", "TEXT DEFAULT ''"),
        ("normalization_rules_hash", "TEXT DEFAULT ''"),
    ],
}


def canonical_table_statements() -> Dict[str, str]:
    """从 canonical SCHEMA_TABLES_SQL 提取 {表名: CREATE 语句}（懒加载缓存）。

    迁移补建的表必须与全新库 canonical 建表逐字一致；以 SCHEMA_TABLES_SQL 为
    唯一来源，避免迁移侧手写 DDL 漂移（C6 的 v53-v58 缺表即源于此）。
    """
    global _CANONICAL_TABLE_STATEMENTS
    if _CANONICAL_TABLE_STATEMENTS is not None:
        return _CANONICAL_TABLE_STATEMENTS

    tables: Dict[str, str] = {}
    buffer: List[str] = []
    for line in SCHEMA_TABLES_SQL.splitlines():
        buffer.append(line)
        if not line.rstrip().endswith(";"):
            continue
        statement = "\n".join(buffer).strip()
        buffer = []
        match = _CREATE_TABLE_RE.search(statement)
        if match:
            tables[match.group(1).lower()] = statement
    _CANONICAL_TABLE_STATEMENTS = tables
    return tables


def table_exists(conn: sqlite3.Connection, name: str) -> bool:
    """表是否存在（sqlite_master 探测，供幂等迁移/兼容列使用）。"""
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)
    ).fetchone()
    return row is not None


def ensure_canonical_tables(conn: sqlite3.Connection, *table_names: str) -> None:
    """按 canonical DDL 幂等补建指定表（缺失 DDL 即 fail-closed 抛错）。"""
    statements = canonical_table_statements()
    unknown = [name for name in table_names if name.lower() not in statements]
    if unknown:
        raise RuntimeError(
            "canonical SCHEMA_TABLES_SQL 缺少表定义 fail-closed: %s"
            % ", ".join(unknown)
        )
    for name in table_names:
        conn.execute(statements[name.lower()])


def ensure_table_columns(
    conn: sqlite3.Connection, table: str, columns: List[tuple]
) -> None:
    """幂等补列：表不存在直接跳过（合成/极简库兼容），已有列不重复 ALTER。"""
    if not table_exists(conn, table):
        return
    existing = {row[1] for row in conn.execute("PRAGMA table_info(%s)" % table)}
    for column, definition in columns:
        if column not in existing:
            conn.execute("ALTER TABLE %s ADD COLUMN %s %s" % (table, column, definition))


def _ensure_task_contract_v57_columns(conn: sqlite3.Connection) -> None:
    """为三张任务协同表幂等补齐 v57 provenance/normalization 列。"""
    for table, columns in TASK_CONTRACT_V57_COLUMNS.items():
        ensure_table_columns(conn, table, columns)


# v62（T-1795466678317-5f23dbcc）：SOP 节点模型扩展列（与 _migrate_v61_to_v62
# 同构）。陈旧 callwarden_core.pyd 内嵌 v61 schema 可能把缺列库打标为当前版本；
# 本兜底在 _ensure_compat_columns 中无条件执行（幂等），保证 Python 治理层的
# node_type/attempt 等列在任何二进制组合下都存在。
TASK_STEPS_V62_COLUMNS: List[tuple] = [
    ("node_type", "TEXT NOT NULL DEFAULT 'agent'"),
    ("gate_prompt", "TEXT DEFAULT ''"),
    ("sub_task_id", "TEXT DEFAULT ''"),
    ("reject_to_step_id", "TEXT DEFAULT ''"),
    ("max_reworks", "INTEGER NOT NULL DEFAULT 0"),
    ("max_attempts", "INTEGER NOT NULL DEFAULT 1"),
    ("retry_strategy", "TEXT DEFAULT ''"),
    ("attempt", "INTEGER NOT NULL DEFAULT 0"),
    ("rework_count", "INTEGER NOT NULL DEFAULT 0"),
    ("feedback", "TEXT DEFAULT ''"),
    ("gate_result", "TEXT DEFAULT ''"),
]
CHANGE_AUDIT_V62_COLUMNS: List[tuple] = [
    ("attempt", "INTEGER NOT NULL DEFAULT 0"),
]


def _ensure_task_steps_v62_columns(conn: sqlite3.Connection) -> None:
    """task_steps/change_audit 幂等补齐 v62 SOP 节点模型列。"""
    ensure_table_columns(conn, "task_steps", TASK_STEPS_V62_COLUMNS)
    ensure_table_columns(conn, "change_audit", CHANGE_AUDIT_V62_COLUMNS)


# S1（ADR-002 §4/§5）：PKI / principal 授权表属于扩展 schema（与 db_toolchain /
# db_jobs / db_clone_groups 同策略）：DDL 不进 SCHEMA_SQL、不 bump SCHEMA_VERSION，
# 由 ensure_pki_schema 在每次启动幂等创建。原因：Rust storage.rs 以 include_str!
# 嵌入 db/schema.py 的 SCHEMA_SQL 并计算 canonical checksum；把仅 daemon 使用的
# 扩展表放进 canonical 会强制重建所有已安装二进制，S1 不改 Rust canonical schema。
#
# daemon 是这些表的唯一写者；Python 侧只补 schema，不写授权/证书数据。
# rust_ext/src/daemon/pki_handlers.rs 的 ensure 语句必须与本 DDL 同形。
#
# 首次 TLS 启动的 owner 迁移契约（由 daemon 执行，幂等）：
#   1) 为 daemon owner 建立 pki_principals(kind='service', status='active')；
#   2) 对每个既有 workspace 插入 workspace_principal_grants(role='owner')，
#      主键 (workspace_id, principal_id) 保证重复启动不产生新行；
#   3) 仅对首次插入的 grant 写 audit_chain：
#      table_name='pki_owner_migration', record_id='ws:<workspace_id>'，
#      payload 含旧 owner_uid 与新 principal_id；已存在则跳过（不重复审计）。
PKI_TABLE_NAMES = (
    "pki_principals",
    "pki_issued_certs",
    "pki_revocations",
    "pki_enrollment_tokens",
    "workspace_principal_grants",
)

PKI_SCHEMA_STATEMENTS = (
    """
    CREATE TABLE IF NOT EXISTS pki_principals (
        principal_id TEXT PRIMARY KEY,
        kind TEXT NOT NULL CHECK(kind IN ('human','agent','service')),
        display_name TEXT NOT NULL DEFAULT '',
        status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','revoked')),
        created_at REAL NOT NULL,
        updated_at REAL NOT NULL,
        note TEXT NOT NULL DEFAULT ''
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_pki_principals_status "
    "ON pki_principals(status, kind)",
    """
    CREATE TABLE IF NOT EXISTS pki_issued_certs (
        cert_serial TEXT PRIMARY KEY,
        principal_id TEXT NOT NULL,
        fingerprint_sha256 TEXT NOT NULL,
        issued_at REAL NOT NULL,
        not_before REAL NOT NULL,
        not_after REAL NOT NULL,
        status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','revoked')),
        revoked_at REAL NOT NULL DEFAULT 0,
        issued_by TEXT NOT NULL DEFAULT '',
        source TEXT NOT NULL DEFAULT 'enroll'
            CHECK(source IN ('enroll','renew','rotate')),
        subject_san TEXT NOT NULL DEFAULT ''
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_pki_issued_certs_principal "
    "ON pki_issued_certs(principal_id, status)",
    "CREATE INDEX IF NOT EXISTS idx_pki_issued_certs_not_after "
    "ON pki_issued_certs(not_after)",
    "CREATE INDEX IF NOT EXISTS idx_pki_issued_certs_fingerprint "
    "ON pki_issued_certs(fingerprint_sha256)",
    """
    CREATE TABLE IF NOT EXISTS pki_revocations (
        cert_serial TEXT PRIMARY KEY,
        principal_id TEXT NOT NULL,
        revoked_at REAL NOT NULL,
        reason TEXT NOT NULL DEFAULT '',
        actor_principal_id TEXT NOT NULL DEFAULT '',
        audit_record_id TEXT NOT NULL DEFAULT ''
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_pki_revocations_principal "
    "ON pki_revocations(principal_id, revoked_at)",
    """
    CREATE TABLE IF NOT EXISTS pki_enrollment_tokens (
        token_id TEXT PRIMARY KEY,
        secret_hash TEXT NOT NULL,
        principal_id TEXT NOT NULL,
        workspace_ids_json TEXT NOT NULL DEFAULT '[]',
        issued_at REAL NOT NULL,
        expires_at REAL NOT NULL,
        status TEXT NOT NULL DEFAULT 'pending'
            CHECK(status IN ('pending','consumed','expired','revoked')),
        consumed_at REAL NOT NULL DEFAULT 0,
        issued_by TEXT NOT NULL DEFAULT ''
    )
    """,
    "CREATE UNIQUE INDEX IF NOT EXISTS idx_pki_enrollment_tokens_secret "
    "ON pki_enrollment_tokens(secret_hash)",
    "CREATE INDEX IF NOT EXISTS idx_pki_enrollment_tokens_principal "
    "ON pki_enrollment_tokens(principal_id, status)",
    "CREATE INDEX IF NOT EXISTS idx_pki_enrollment_tokens_expires "
    "ON pki_enrollment_tokens(expires_at)",
    """
    CREATE TABLE IF NOT EXISTS workspace_principal_grants (
        workspace_id INTEGER NOT NULL,
        principal_id TEXT NOT NULL,
        role TEXT NOT NULL CHECK(role IN ('owner','agent','readonly','governance')),
        granted_at REAL NOT NULL,
        granted_by TEXT NOT NULL DEFAULT '',
        revoked_at REAL NOT NULL DEFAULT 0,
        PRIMARY KEY (workspace_id, principal_id)
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_workspace_principal_grants_principal "
    "ON workspace_principal_grants(principal_id, role)",
)


def ensure_pki_schema(conn: sqlite3.Connection) -> None:
    """S1：PKI / principal 授权表幂等补齐（只补 schema，不写授权数据）。

    扩展 schema，可重复执行；daemon 是这些表的数据写者。首次 TLS 启动的
    owner 迁移（workspace owner_uid → owner principal + audit_chain
    `pki_owner_migration`）由 daemon 的 pki 启动路径执行，不在 Python 侧落
    业务行（I6 审计仍走 daemon）。
    """
    for statement in PKI_SCHEMA_STATEMENTS:
        conn.execute(statement)
    conn.commit()


# S3（ADR-002 §8.2）：远端写治理表（write_grants / write_audit_events）与 S1 PKI
# 同策略：属于 daemon 扩展 schema，DDL 不进 SCHEMA_SQL、不 bump SCHEMA_VERSION，
# 由 ensure_write_governance_schema 在每次启动幂等创建。原因：Rust storage.rs 以
# include_str! 嵌入 db/schema.py 的 SCHEMA_SQL 并计算 canonical checksum；把仅
# daemon 使用的扩展表放进 canonical 会强制重建所有已安装二进制。
#
# daemon 是这些表的唯一写者：write.grant 写入 grant（同 (workspace_id, path) 的
# 活跃逻辑租约由部分唯一索引保证），write.commit 原子消费 grant 并更新索引；
# Python 侧只补 schema，不写 grant/审计业务行。write_audit_events 只允许 INSERT，
# UPDATE/DELETE 由触发器 ABORT（fail-closed）；每条事件同时由 daemon 写入
# audit_chain（table_name='remote_write_events'，record_id=event_id）形成哈希链。
WRITE_GOVERNANCE_TABLE_NAMES = (
    "write_grants",
    "write_audit_events",
)

WRITE_GOVERNANCE_SCHEMA_STATEMENTS = (
    """
    CREATE TABLE IF NOT EXISTS write_grants (
        grant_id TEXT PRIMARY KEY,
        workspace_id INTEGER NOT NULL,
        db_workspace_id INTEGER NOT NULL DEFAULT 0,
        path TEXT NOT NULL,
        task_id TEXT NOT NULL,
        step_id TEXT NOT NULL,
        principal_id TEXT NOT NULL,
        base_hash TEXT NOT NULL,
        intent TEXT NOT NULL DEFAULT '',
        allowed_paths_json TEXT NOT NULL DEFAULT '[]',
        status TEXT NOT NULL DEFAULT 'active'
            CHECK(status IN ('active','consumed','expired','revoked')),
        consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0,1)),
        created_at REAL NOT NULL,
        expires_at REAL NOT NULL,
        consumed_at REAL NOT NULL DEFAULT 0,
        new_hash TEXT NOT NULL DEFAULT '',
        request_id TEXT NOT NULL DEFAULT ''
    )
    """,
    # S3-07：同 (workspace_id, path) 只允许一个未消费的活跃 grant（逻辑租约）。
    # 过期 grant 由 daemon 在同一事务内先置 status='expired' 再签发新 grant。
    "CREATE UNIQUE INDEX IF NOT EXISTS idx_write_grants_active_path "
    "ON write_grants(workspace_id, path) "
    "WHERE status = 'active' AND consumed = 0",
    "CREATE INDEX IF NOT EXISTS idx_write_grants_principal "
    "ON write_grants(workspace_id, principal_id, status)",
    "CREATE INDEX IF NOT EXISTS idx_write_grants_task "
    "ON write_grants(workspace_id, task_id, step_id)",
    "CREATE INDEX IF NOT EXISTS idx_write_grants_expires "
    "ON write_grants(workspace_id, expires_at)",
    """
    CREATE TABLE IF NOT EXISTS write_audit_events (
        event_id INTEGER PRIMARY KEY AUTOINCREMENT,
        workspace_id INTEGER NOT NULL,
        db_workspace_id INTEGER NOT NULL DEFAULT 0,
        event_type TEXT NOT NULL CHECK(event_type IN ('grant','commit','reject')),
        outcome TEXT NOT NULL CHECK(outcome IN ('allow','deny')),
        grant_id TEXT NOT NULL DEFAULT '',
        principal_id TEXT NOT NULL DEFAULT '',
        task_id TEXT NOT NULL DEFAULT '',
        step_id TEXT NOT NULL DEFAULT '',
        path TEXT NOT NULL DEFAULT '',
        base_hash TEXT NOT NULL DEFAULT '',
        new_hash TEXT NOT NULL DEFAULT '',
        reason_code TEXT NOT NULL DEFAULT '',
        request_id TEXT NOT NULL DEFAULT '',
        detail_json TEXT NOT NULL DEFAULT '{}',
        audit_record_id TEXT NOT NULL DEFAULT '',
        recorded_at REAL NOT NULL
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_write_audit_events_grant "
    "ON write_audit_events(workspace_id, grant_id, event_id)",
    "CREATE INDEX IF NOT EXISTS idx_write_audit_events_path "
    "ON write_audit_events(workspace_id, path, event_id)",
    "CREATE INDEX IF NOT EXISTS idx_write_audit_events_type "
    "ON write_audit_events(workspace_id, event_type, event_id)",
    # S3-09：审计事件只追加，任何 DELETE 直接 ABORT。
    """
    CREATE TRIGGER IF NOT EXISTS trg_write_audit_events_no_delete
    BEFORE DELETE ON write_audit_events
    BEGIN
        SELECT RAISE(ABORT, 'write_audit_events is append-only');
    END
    """,
)


def ensure_write_governance_schema(conn: sqlite3.Connection) -> None:
    """S3：远端写治理表幂等补齐（只补 schema，不写 grant/审计数据）。

    扩展 schema，可重复执行；daemon 是唯一写者。write.grant / write.commit 的
    授权、租约、消费与审计判定全部在 Rust daemon 权威路径，不在 Python 侧实现。
    """
    for statement in WRITE_GOVERNANCE_SCHEMA_STATEMENTS:
        conn.execute(statement)
    # S3 修复（review F3）：grant/审计与 file_instances 的 workspace id 空间不同。
    # workspace_id 保留 registry 自增 id（ACL 身份），db_workspace_id 记录 codegraph
    # 侧 id（file_instances 关联键）。旧表用 ADD COLUMN 增量补齐。
    for table, column, decl in (
        ("write_grants", "db_workspace_id", "INTEGER NOT NULL DEFAULT 0"),
        ("write_audit_events", "db_workspace_id", "INTEGER NOT NULL DEFAULT 0"),
    ):
        existing = {row[1] for row in conn.execute(f"PRAGMA table_info({table})")}
        if column not in existing:
            conn.execute(f"ALTER TABLE {table} ADD COLUMN {column} {decl}")
    # review F5：audit_record_id 是写入后一次性回填的链回链列，必须允许单独
    # UPDATE；其余业务列保持 append-only。触发器在 ALTER 之后创建，避免旧库
    # 缺 db_workspace_id 列时 CREATE TRIGGER 失败。
    conn.execute("DROP TRIGGER IF EXISTS trg_write_audit_events_no_update")
    conn.execute(
        """
        CREATE TRIGGER trg_write_audit_events_no_update
        BEFORE UPDATE OF workspace_id, db_workspace_id, event_type, outcome, grant_id,
            principal_id, task_id, step_id, path, base_hash, new_hash, reason_code,
            request_id, detail_json, recorded_at
        ON write_audit_events
        BEGIN
            SELECT RAISE(ABORT, 'write_audit_events is append-only');
        END
        """
    )
    conn.commit()


SYMBOL_RATIONALE_SCHEMA_STATEMENTS = (
    """
    CREATE TABLE IF NOT EXISTS symbol_rationale (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_version_id INTEGER NOT NULL,
        file_instance_id INTEGER NOT NULL DEFAULT 0,
        symbol_hash TEXT NOT NULL DEFAULT '',
        qualified_name TEXT NOT NULL DEFAULT '',
        line INTEGER NOT NULL DEFAULT 0,
        prefix TEXT NOT NULL DEFAULT '',
        text TEXT NOT NULL DEFAULT ''
    )
    """,
    "CREATE INDEX IF NOT EXISTS idx_symbol_rationale_version_qualified "
    "ON symbol_rationale(file_version_id, qualified_name)",
    "CREATE INDEX IF NOT EXISTS idx_symbol_rationale_hash "
    "ON symbol_rationale(symbol_hash)",
)


def ensure_symbol_rationale_schema(conn: sqlite3.Connection) -> None:
    """rationale 语义注释表幂等补齐（扩展 schema，不 bump SCHEMA_VERSION）。

    与 PKI / write governance 同策略：DDL 不进 canonical SCHEMA_SQL，避免
    storage.rs 的 canonical checksum 校验强制重建已安装二进制。写入方是 Python
    建图入库路径（db_build._save_rationale_for_version），查询方是
    db_query.get_symbol / get_symbol_content_by_hash。
    """
    for statement in SYMBOL_RATIONALE_SCHEMA_STATEMENTS:
        conn.execute(statement)
    conn.commit()


def _migrate_v1_to_v2(conn: sqlite3.Connection):
    """v1 -> v2: 新增 Semgrep 相关表和索引"""
    conn.execute("""
        CREATE TABLE IF NOT EXISTS semgrep_findings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_id INTEGER NOT NULL,
            rule_id TEXT NOT NULL,
            rule_name TEXT DEFAULT '',
            message TEXT DEFAULT '',
            severity TEXT DEFAULT 'INFO',
            confidence TEXT DEFAULT 'UNKNOWN',
            language TEXT DEFAULT '',
            start_line INTEGER DEFAULT 0,
            end_line INTEGER DEFAULT 0,
            col INTEGER DEFAULT 0,
            end_col INTEGER DEFAULT 0,
            snippet TEXT DEFAULT '',
            fix TEXT DEFAULT '',
            symbol_id INTEGER DEFAULT 0,
            symbol_qualified TEXT DEFAULT '',
            scanned_at REAL DEFAULT 0
        )
    """)

    conn.execute("""
        CREATE TABLE IF NOT EXISTS semgrep_scans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scan_type TEXT DEFAULT 'full',
            config TEXT DEFAULT '',
            started_at REAL NOT NULL,
            completed_at REAL DEFAULT 0,
            total_findings INTEGER DEFAULT 0,
            status TEXT DEFAULT 'pending'
        )
    """)

    # 索引
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_file ON semgrep_findings(file_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_symbol ON semgrep_findings(symbol_qualified)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_severity ON semgrep_findings(severity)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_rule ON semgrep_findings(rule_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_lang ON semgrep_findings(language)")


def _migrate_v2_to_v3(conn: sqlite3.Connection):
    """v2 -> v3: hash 为主、path 为副、多工作区、删除标记

    迁移逻辑：
    - 创建 workspaces 表，插入默认工作区
    - 创建 file_contents 表，从现有 file_versions 中去重 content_hash 填充
    - 创建 file_instances 表，将旧 files 表数据迁移过来
    - 改造 symbols 表：新增 file_instance_id 替代 file_id，新增 symbol_hash
    - 改造 comments 表：symbol_hash 替代 symbol_id
    - 改造 calls 表：caller_id 关联新 symbols.id
    - 改造 file_versions 表：file_instance_id 替代 file_id，新增 is_deleted
    - 改造 file_symbol_versions 表：新增 is_deleted
    - 改造 semgrep_findings 表：file_instance_id 替代 file_id，新增 content_hash
    - 改造 semgrep_scans 表：新增 workspace_id
    - 更新所有索引

    注意：SQLite 不支持 DROP COLUMN，采用重命名旧表+建新表+迁移数据的方式
    """
    now = time.time()

    def _ensure_empty_hash_row(table: str) -> None:
        """确保 (content_hash='') 占位行存在（D3）。

        本函数后续回填对「无 current 版本 / 无内容匹配」的行用
        ``COALESCE(..., '')`` 兜底，而 ``content_hash`` 上有外键指向
        ``file_contents`` / ``symbol_contents``；连接默认 ``foreign_keys=ON``
        时缺 '' 行会直接 ``IntegrityError: FOREIGN KEY constraint failed``。

        列集合按目标表自身的 NOT NULL 约束推导（文本给 ''、数值给 0），
        因此不依赖具体 schema 版本的列定义。表或 content_hash 列不存在时
        直接返回（等价于修复前行为，不引入新失败）。
        """
        info = list(conn.execute("PRAGMA table_info(%s)" % table))
        if "content_hash" not in [r[1] for r in info]:
            return
        cols, vals = ["content_hash"], [""]
        for r in info:
            name, decl_type, not_null, dflt = r[1], (r[2] or ""), r[3], r[4]
            if name == "content_hash" or not not_null or dflt is not None:
                continue
            cols.append(name)
            is_num = decl_type.upper().startswith(("INT", "REAL", "NUM", "FLOA", "DOUB"))
            vals.append(0 if is_num else "")
        conn.execute(
            "INSERT OR IGNORE INTO %s (%s) VALUES (%s)"
            % (table, ", ".join(cols), ", ".join(["?"] * len(vals))),
            vals,
        )

    # ---- 1. 创建 workspaces 表 ----
    conn.execute("""
        CREATE TABLE IF NOT EXISTS workspaces (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT UNIQUE NOT NULL,
            root_path TEXT UNIQUE NOT NULL,
            created_at REAL NOT NULL,
            is_active INTEGER DEFAULT 0,
            description TEXT DEFAULT ''
        )
    """)

    # 插入默认工作区（用 PROJECT_ROOT 作为根目录）
    default_name = os.path.basename(os.path.normpath(PROJECT_ROOT))
    conn.execute(
        "INSERT OR IGNORE INTO workspaces (name, root_path, created_at, is_active, description) VALUES (?, ?, ?, 1, '默认工作区（迁移自 v2）')",
        (default_name, norm_path(PROJECT_ROOT), now),
    )

    # ---- 2. 创建 file_contents 表 ----
    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_contents (
            content_hash TEXT PRIMARY KEY,
            language TEXT DEFAULT '',
            total_lines INTEGER DEFAULT 0,
            first_seen_at REAL NOT NULL
        )
    """)

    # 从 file_versions 中去重 content_hash 填充
    conn.execute("""
        INSERT OR IGNORE INTO file_contents (content_hash, language, total_lines, first_seen_at)
        SELECT DISTINCT fv.content_hash, '', fv.total_lines, fv.parsed_at
        FROM file_versions fv
        WHERE fv.content_hash IS NOT NULL AND fv.content_hash != ''
    """)

    # 空 hash 占位行（D3）：本函数后续 file_instances / symbols / comments 回填
    # 对「无 current 版本」「无内容匹配」的行用 COALESCE(..., '') 兜底，而上面
    # 填充 file_contents 时已显式排除空串。连接默认 foreign_keys=ON
    # （CW_USE_RUST_STORAGE 未显式关闭时），缺失 '' 占位行会让回填直接
    # `IntegrityError: FOREIGN KEY constraint failed`。与 D1
    # （db_build.py::_register_file_db 新库首文件注册）同类根因。
    conn.execute(
        "INSERT OR IGNORE INTO file_contents "
        "(content_hash, language, total_lines, first_seen_at) VALUES ('', '', 0, ?)",
        (now,),
    )
    # symbol_contents 是 v2 既有表（本函数不建），列集按表自身 NOT NULL 约束推导
    _ensure_empty_hash_row("symbol_contents")

    # ---- 3. 创建 file_instances 表（替代 files） ----
    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_instances (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            rel_path TEXT NOT NULL,
            abs_path TEXT NOT NULL,
            current_content_hash TEXT DEFAULT '',
            mtime REAL NOT NULL,
            total_lines INTEGER DEFAULT 0,
            last_parsed REAL DEFAULT 0,
            status TEXT DEFAULT 'pending',
            module_path TEXT DEFAULT '',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (current_content_hash) REFERENCES file_contents(content_hash),
            UNIQUE(workspace_id, rel_path)
        )
    """)

    # 迁移 files 表数据到 file_instances
    conn.execute("""
        INSERT INTO file_instances (workspace_id, rel_path, abs_path, current_content_hash, mtime, total_lines, last_parsed, status, module_path)
        SELECT
            1 as workspace_id,
            f.path as rel_path,
            f.abs_path,
            COALESCE((
                SELECT fv.content_hash FROM file_versions fv
                WHERE fv.file_id = f.id AND fv.is_current = 1
                LIMIT 1
            ), '') as current_content_hash,
            f.mtime,
            COALESCE((
                SELECT fv.total_lines FROM file_versions fv
                WHERE fv.file_id = f.id AND fv.is_current = 1
                LIMIT 1
            ), 0) as total_lines,
            COALESCE((
                SELECT fv.parsed_at FROM file_versions fv
                WHERE fv.file_id = f.id AND fv.is_current = 1
                LIMIT 1
            ), 0) as last_parsed,
            f.status,
            f.module_path
        FROM files f
    """)

    # ---- 4. 改造 symbols 表 ----
    # 重命名旧表
    conn.execute("ALTER TABLE symbols RENAME TO symbols_old_v2")

    # 创建新表
    conn.execute("""
        CREATE TABLE IF NOT EXISTS symbols (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            symbol_hash TEXT NOT NULL,
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            visibility TEXT DEFAULT 'private',
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            start_col INTEGER DEFAULT 0,
            end_col INTEGER DEFAULT 0,
            signature TEXT DEFAULT '',
            has_comment INTEGER DEFAULT 0,
            comment_status TEXT DEFAULT 'pending',
            module_path TEXT DEFAULT '',
            qualified_name TEXT DEFAULT '',
            depth INTEGER DEFAULT -1,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id),
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)

    # 迁移数据：file_id -> file_instance_id，symbol_hash 从 file_symbol_versions 获取
    conn.execute("""
        INSERT INTO symbols (file_instance_id, symbol_hash, name, kind, visibility, start_line, end_line, start_col, end_col, signature, has_comment, comment_status, module_path, qualified_name, depth)
        SELECT
            fi.id as file_instance_id,
            COALESCE(sc.content_hash, '') as symbol_hash,
            s.name,
            s.kind,
            s.visibility,
            s.start_line,
            s.end_line,
            s.start_col,
            s.end_col,
            s.signature,
            s.has_comment,
            s.comment_status,
            s.module_path,
            s.qualified_name,
            s.depth
        FROM symbols_old_v2 s
        JOIN file_instances fi ON fi.workspace_id = 1 AND fi.rel_path = (
            SELECT f.path FROM files f WHERE f.id = s.file_id
        )
        LEFT JOIN symbol_contents sc ON sc.qualified_name = s.qualified_name
        LEFT JOIN file_symbol_versions fsv ON fsv.qualified_name = s.qualified_name
        LEFT JOIN file_versions fv ON fv.id = fsv.file_version_id AND fv.file_id = s.file_id
        GROUP BY s.id
    """)

    # 注意：symbols_old_v2 仍被第 6 步 calls 回填用于
    # old caller_id → qualified_name 的映射，不能在此删除；
    # DROP 延迟到 calls 回填完成之后（见第 6 步末尾）。

    # ---- 5. 改造 comments 表 ----
    # 检查旧 comments 表是否存在（v2 可能没有）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='comments'")
    if cur.fetchone():
        conn.execute("ALTER TABLE comments RENAME TO comments_old_v2")

    # 创建新表
    conn.execute("""
        CREATE TABLE IF NOT EXISTS comments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            symbol_hash TEXT NOT NULL,
            comment_type TEXT DEFAULT 'doc',
            content TEXT DEFAULT '',
            created_at REAL NOT NULL,
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)

    # 迁移旧数据（如果有的话）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='comments_old_v2'")
    if cur.fetchone():
        conn.execute("""
            INSERT INTO comments (symbol_hash, comment_type, content, created_at)
            SELECT
                COALESCE(sc.content_hash, '') as symbol_hash,
                c.comment_type,
                c.content,
                c.created_at
            FROM comments_old_v2 c
            LEFT JOIN symbol_contents sc ON sc.qualified_name = (
                SELECT s.qualified_name FROM symbols s WHERE s.id = c.symbol_id
            )
            WHERE c.symbol_id IS NOT NULL
        """)
        conn.execute("DROP TABLE comments_old_v2")

    # ---- 6. 改造 calls 表 ----
    conn.execute("ALTER TABLE calls RENAME TO calls_old_v2")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS calls (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            caller_id INTEGER NOT NULL,
            caller_name TEXT NOT NULL,
            caller_module TEXT NOT NULL,
            callee_name TEXT NOT NULL,
            callee_module TEXT DEFAULT '',
            callee_qualified TEXT DEFAULT '',
            callee_file TEXT DEFAULT '',
            callee_id INTEGER DEFAULT 0,
            call_line INTEGER DEFAULT 0,
            is_cross_file INTEGER DEFAULT 0,
            FOREIGN KEY (caller_id) REFERENCES symbols(id)
        )
    """)

    # 迁移 calls：通过 qualified_name 重新关联新 symbols.id
    conn.execute("""
        INSERT INTO calls (caller_id, caller_name, caller_module, callee_name, callee_module, callee_qualified, callee_file, callee_id, call_line, is_cross_file)
        SELECT
            COALESCE(s_caller.id, 0) as caller_id,
            c.caller_name,
            c.caller_module,
            c.callee_name,
            c.callee_module,
            c.callee_qualified,
            c.callee_file,
            COALESCE(s_callee.id, 0) as callee_id,
            c.call_line,
            c.is_cross_file
        FROM calls_old_v2 c
        LEFT JOIN symbols s_caller ON s_caller.qualified_name = (
            SELECT s2.qualified_name FROM symbols_old_v2 s2 WHERE s2.id = c.caller_id
        )
        LEFT JOIN symbols s_callee ON s_callee.qualified_name = c.callee_qualified
        WHERE s_caller.id IS NOT NULL
    """)

    conn.execute("DROP TABLE calls_old_v2")
    # calls 回填是 symbols_old_v2 的最后一个消费者，此处才可安全删除
    conn.execute("DROP TABLE symbols_old_v2")

    # ---- 7. 改造 file_versions 表 ----
    conn.execute("ALTER TABLE file_versions RENAME TO file_versions_old_v2")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_versions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            version_num INTEGER NOT NULL,
            content_hash TEXT NOT NULL,
            mtime REAL NOT NULL,
            total_lines INTEGER DEFAULT 0,
            parsed_at REAL NOT NULL,
            is_current INTEGER DEFAULT 1,
            is_deleted INTEGER DEFAULT 0,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id),
            FOREIGN KEY (content_hash) REFERENCES file_contents(content_hash)
        )
    """)

    # 迁移数据：file_id -> file_instance_id
    conn.execute("""
        INSERT INTO file_versions (file_instance_id, version_num, content_hash, mtime, total_lines, parsed_at, is_current, is_deleted)
        SELECT
            fi.id as file_instance_id,
            fv.version_num,
            fv.content_hash,
            fv.mtime,
            fv.total_lines,
            fv.parsed_at,
            fv.is_current,
            0 as is_deleted
        FROM file_versions_old_v2 fv
        JOIN file_instances fi ON fi.workspace_id = 1 AND fi.rel_path = (
            SELECT f.path FROM files f WHERE f.id = fv.file_id
        )
    """)

    # 注意：file_versions_old_v2 仍被第 8 步 file_symbol_versions 回填使用
    # （old file_version_id → file_id 的映射），不能在此删除；
    # DROP 延迟到第 8 步回填完成之后。

    # ---- 8. 改造 file_symbol_versions 表 ----
    conn.execute(
        "ALTER TABLE file_symbol_versions RENAME TO file_symbol_versions_old_v2")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_symbol_versions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_version_id INTEGER NOT NULL,
            symbol_hash TEXT NOT NULL,
            qualified_name TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            module_path TEXT DEFAULT '',
            depth INTEGER DEFAULT -1,
            is_deleted INTEGER DEFAULT 0,
            FOREIGN KEY (file_version_id) REFERENCES file_versions(id),
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)

    # 迁移数据：通过 file_id 关联新 file_version_id
    conn.execute("""
        INSERT INTO file_symbol_versions (file_version_id, symbol_hash, qualified_name, start_line, end_line, module_path, depth, is_deleted)
        SELECT
            fv_new.id as file_version_id,
            fsv.symbol_hash,
            fsv.qualified_name,
            fsv.start_line,
            fsv.end_line,
            fsv.module_path,
            fsv.depth,
            0 as is_deleted
        FROM file_symbol_versions_old_v2 fsv
        JOIN file_versions_old_v2 fv_old ON fv_old.id = fsv.file_version_id
        JOIN file_versions fv_new ON fv_new.file_instance_id = (
            SELECT fi.id FROM file_instances fi
            WHERE fi.workspace_id = 1 AND fi.rel_path = (
                SELECT f.path FROM files f WHERE f.id = fv_old.file_id
            )
        ) AND fv_new.version_num = fv_old.version_num
    """)

    conn.execute("DROP TABLE file_symbol_versions_old_v2")
    # file_symbol_versions 回填是 file_versions_old_v2 的最后一个消费者
    conn.execute("DROP TABLE file_versions_old_v2")

    # ---- 9. 改造 semgrep_findings 表 ----
    conn.execute(
        "ALTER TABLE semgrep_findings RENAME TO semgrep_findings_old_v2")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS semgrep_findings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            content_hash TEXT DEFAULT '',
            rule_id TEXT NOT NULL,
            rule_name TEXT DEFAULT '',
            message TEXT DEFAULT '',
            severity TEXT DEFAULT 'INFO',
            confidence TEXT DEFAULT 'UNKNOWN',
            language TEXT DEFAULT '',
            start_line INTEGER DEFAULT 0,
            end_line INTEGER DEFAULT 0,
            snippet TEXT DEFAULT '',
            fix TEXT DEFAULT '',
            symbol_id INTEGER DEFAULT 0,
            symbol_qualified TEXT DEFAULT '',
            scanned_at REAL DEFAULT 0,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id),
            UNIQUE(content_hash, rule_id, start_line)
        )
    """)

    # 迁移数据
    conn.execute("""
        INSERT INTO semgrep_findings (file_instance_id, content_hash, rule_id, rule_name, message, severity, confidence, language, start_line, end_line, snippet, fix, symbol_id, symbol_qualified, scanned_at)
        SELECT
            fi.id as file_instance_id,
            COALESCE(fi.current_content_hash, '') as content_hash,
            sf.rule_id,
            sf.rule_name,
            sf.message,
            sf.severity,
            sf.confidence,
            sf.language,
            sf.start_line,
            sf.end_line,
            sf.snippet,
            sf.fix,
            sf.symbol_id,
            sf.symbol_qualified,
            sf.scanned_at
        FROM semgrep_findings_old_v2 sf
        JOIN file_instances fi ON fi.workspace_id = 1 AND fi.rel_path = (
            SELECT f.path FROM files f WHERE f.id = sf.file_id
        )
    """)

    conn.execute("DROP TABLE semgrep_findings_old_v2")

    # ---- 10. 改造 semgrep_scans 表 ----
    conn.execute("ALTER TABLE semgrep_scans RENAME TO semgrep_scans_old_v2")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS semgrep_scans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scan_type TEXT DEFAULT 'full',
            config TEXT DEFAULT '',
            workspace_id INTEGER DEFAULT 0,
            started_at REAL NOT NULL,
            completed_at REAL DEFAULT 0,
            total_findings INTEGER DEFAULT 0,
            files_scanned INTEGER DEFAULT 0,
            status TEXT DEFAULT 'running'
        )
    """)

    # 迁移数据
    conn.execute("""
        INSERT INTO semgrep_scans (scan_type, config, workspace_id, started_at, completed_at, total_findings, files_scanned, status)
        SELECT scan_type, config, 1 as workspace_id, started_at, completed_at, total_findings, 0 as files_scanned, status
        FROM semgrep_scans_old_v2
    """)

    conn.execute("DROP TABLE semgrep_scans_old_v2")

    # ---- 11. 删除旧 files 表 ----
    conn.execute("DROP TABLE IF EXISTS files")

    # ---- 12. 创建所有索引 ----
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_workspaces_active ON workspaces(is_active)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_contents_lang ON file_contents(language)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_instances_workspace ON file_instances(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_instances_hash ON file_instances(current_content_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_instances_relpath ON file_instances(rel_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_file ON symbols(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_hash ON symbols(symbol_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_name ON symbols(name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_kind ON symbols(kind)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_qualified ON symbols(qualified_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_module ON symbols(module_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calls_caller ON calls(caller_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calls_callee ON calls(callee_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calls_callee_id_resolved "
        "ON calls(callee_id) WHERE callee_id > 0"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_comments_hash ON comments(symbol_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_versions_instance ON file_versions(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_versions_hash ON file_versions(content_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_versions_current ON file_versions(is_current)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_file ON file_symbol_versions(file_version_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_hash ON file_symbol_versions(symbol_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_qualified ON file_symbol_versions(qualified_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_call_versions_file ON call_versions(file_version_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_call_versions_caller ON call_versions(caller_qualified)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_instance ON semgrep_findings(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_hash ON semgrep_findings(content_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_rule ON semgrep_findings(rule_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_severity ON semgrep_findings(severity)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_symbol ON semgrep_findings(symbol_qualified)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_language ON semgrep_findings(language)")


def _migrate_v3_to_v4(conn: sqlite3.Connection):
    """v3 -> v4: Git 集成：关联 commit，查看变更影响

    - 创建 git_commits 表：存储 commit 信息（hash、message、author、time）
    - 创建 git_file_changes 表：关联 commit 和文件变更
    - 创建 git_symbol_changes 表：关联 commit 和符号变更
    - 为 file_versions 添加 commit_hash 字段
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS git_commits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT UNIQUE NOT NULL,
            message TEXT DEFAULT '',
            author TEXT DEFAULT '',
            email TEXT DEFAULT '',
            timestamp REAL NOT NULL,
            workspace_id INTEGER NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)

    conn.execute("""
        CREATE TABLE IF NOT EXISTS git_file_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT NOT NULL,
            file_instance_id INTEGER NOT NULL,
            change_type TEXT NOT NULL,
            old_content_hash TEXT DEFAULT '',
            new_content_hash TEXT DEFAULT '',
            FOREIGN KEY (commit_hash) REFERENCES git_commits(commit_hash),
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id)
        )
    """)

    conn.execute("""
        CREATE TABLE IF NOT EXISTS git_symbol_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            commit_hash TEXT NOT NULL,
            symbol_hash TEXT NOT NULL,
            change_type TEXT NOT NULL,
            old_content TEXT DEFAULT '',
            new_content TEXT DEFAULT '',
            FOREIGN KEY (commit_hash) REFERENCES git_commits(commit_hash),
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)

    conn.execute(
        "ALTER TABLE file_versions ADD COLUMN commit_hash TEXT DEFAULT ''")

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_commits_hash ON git_commits(commit_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_commits_workspace ON git_commits(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_commits_timestamp ON git_commits(timestamp)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_file_changes_commit ON git_file_changes(commit_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_file_changes_file ON git_file_changes(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_symbol_changes_commit ON git_symbol_changes(commit_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_git_symbol_changes_symbol ON git_symbol_changes(symbol_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_file_versions_commit ON file_versions(commit_hash)")


def _migrate_v4_to_v5(conn: sqlite3.Connection):
    """v4 -> v5: 添加向量嵌入表（sqlite-vec）

    - 创建 symbol_embeddings 表：按 symbol_hash 关联符号内容，存储语义向量
    - 默认模型 jina-v2-base-code，维度 768
    - 新增 model_version 索引便于按模型筛选
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS symbol_embeddings (
            symbol_hash TEXT PRIMARY KEY,
            embedding BLOB NOT NULL,
            model_version TEXT NOT NULL DEFAULT 'jina-v2-base-code',
            dim INTEGER NOT NULL DEFAULT 768,
            embedded_at REAL NOT NULL,
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_embeddings_model ON symbol_embeddings(model_version)")


def _migrate_v5_to_v6(conn: sqlite3.Connection):
    """v5 -> v6: 添加符号摘要表

    - 创建 symbol_summaries 表：按 symbol_hash 关联符号内容，存储 AI 生成的摘要
    - 支持版本化（version 字段），同一符号可保留多版本历史摘要
    - is_current 标记当前使用的摘要版本
    - 新增 hash 和 current 索引便于按符号查询和过滤当前摘要
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS symbol_summaries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            symbol_hash TEXT NOT NULL,
            summary TEXT NOT NULL,
            model TEXT DEFAULT 'manual',
            version INTEGER NOT NULL DEFAULT 1,
            is_current INTEGER NOT NULL DEFAULT 1,
            created_at REAL NOT NULL,
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_summaries_hash ON symbol_summaries(symbol_hash)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_summaries_current ON symbol_summaries(is_current)")


def _migrate_v6_to_v7(conn: sqlite3.Connection):
    """v6 -> v7: 添加任务管理表（任务驱动 MCP 的核心）

    - 创建 tasks 表：管理 agent 创建的结构化任务
    - 创建 task_steps 表：每个任务包含多个有序步骤
    - 创建 change_audit 表：记录每个步骤对文件的修改（hash + diff）
    - 新增 task_steps 的 task_id / status 索引和 change_audit 的 task_id 索引
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS tasks (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            description TEXT DEFAULT '',
            creator TEXT NOT NULL DEFAULT 'agent',
            status TEXT NOT NULL DEFAULT 'open',
            created_at REAL NOT NULL,
            updated_at REAL NOT NULL,
            closed_at REAL
        )
    """)

    conn.execute("""
        CREATE TABLE IF NOT EXISTS task_steps (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            step_index INTEGER NOT NULL,
            action TEXT NOT NULL,
            target_file TEXT DEFAULT '',
            target_symbol TEXT DEFAULT '',
            check_items TEXT DEFAULT '',
            status TEXT NOT NULL DEFAULT 'pending',
            result TEXT DEFAULT '',
            created_at REAL NOT NULL,
            completed_at REAL,
            FOREIGN KEY (task_id) REFERENCES tasks(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_steps_task ON task_steps(task_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_steps_status ON task_steps(status)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS change_audit (
            id TEXT PRIMARY KEY,
            task_id TEXT NOT NULL,
            step_id TEXT,
            file_path TEXT NOT NULL,
            hash_before TEXT DEFAULT '',
            hash_after TEXT DEFAULT '',
            diff TEXT DEFAULT '',
            author TEXT NOT NULL DEFAULT 'agent',
            timestamp REAL NOT NULL,
            FOREIGN KEY (task_id) REFERENCES tasks(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_audit_task ON change_audit(task_id)")


def _migrate_v7_to_v8(conn: sqlite3.Connection):
    """v7 -> v8: 添加文件所有权表

    - 创建 file_ownership 表：记录每个文件实例的负责人
    - source 字段标识来源（codeowners / git_blame）
    - 同时保留最近一次 commit 的作者信息，便于综合判断负责人
    - 新增 file_instance_id 索引便于按文件查询所有权
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_ownership (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            owner TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'codeowners',
            confidence REAL DEFAULT 1.0,
            last_commit_hash TEXT DEFAULT '',
            last_commit_author TEXT DEFAULT '',
            last_commit_time REAL,
            updated_at REAL NOT NULL,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_ownership_file ON file_ownership(file_instance_id)")


def _migrate_v8_to_v9(conn: sqlite3.Connection):
    """v8 -> v9: 添加覆盖率数据表

    - 创建 coverage_data 表：存储从 LCOV/Cobertura 报告导入的行级覆盖率数据
    - file_instance_id 关联到 file_instances，symbol_id 关联到 symbols（可为空）
    - report_source 标识来源（lcov / cobertura）
    - 新增 file_instance_id / symbol_id / report_source 索引便于按文件、符号、来源查询
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS coverage_data (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            symbol_id INTEGER,
            line_start INTEGER NOT NULL,
            line_end INTEGER NOT NULL,
            hit_count INTEGER DEFAULT 0,
            report_source TEXT DEFAULT 'lcov',
            imported_at REAL NOT NULL,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id),
            FOREIGN KEY (symbol_id) REFERENCES symbols(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_coverage_file ON coverage_data(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_coverage_symbol ON coverage_data(symbol_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_coverage_source ON coverage_data(report_source)")


def _migrate_v9_to_v10(conn: sqlite3.Connection):
    """v9 -> v10: 守护者架构表（生产安全护栏 + 变更影响 + 演化智能 + 缺陷知识库）

    - 创建 guardrail_rules 表：可阻断的规则定义
    - 创建 guardrail_findings 表：规则扫描结果
    - 创建 change_impacts 表：跨层变更影响记录
    - 创建 evolution_metrics 表：演化指标缓存
    - 创建 defect_patterns 表：缺陷模式库
    - 创建 defect_fixes 表：缺陷修复案例
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS guardrail_rules (
            rule_id TEXT PRIMARY KEY,
            category TEXT NOT NULL,
            severity TEXT NOT NULL DEFAULT 'warn',
            pattern TEXT NOT NULL,
            action TEXT NOT NULL DEFAULT 'warn',
            description TEXT DEFAULT '',
            is_builtin INTEGER DEFAULT 0,
            created_at REAL NOT NULL
        )
    """)
    conn.execute("""
        CREATE TABLE IF NOT EXISTS guardrail_findings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            rule_id TEXT NOT NULL,
            file_path TEXT NOT NULL,
            symbol_hash TEXT DEFAULT '',
            severity TEXT NOT NULL DEFAULT 'warn',
            status TEXT NOT NULL DEFAULT 'open',
            message TEXT DEFAULT '',
            detected_at REAL NOT NULL,
            resolved_at REAL,
            FOREIGN KEY (rule_id) REFERENCES guardrail_rules(rule_id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_rule ON guardrail_findings(rule_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_file ON guardrail_findings(file_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_severity ON guardrail_findings(severity)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_status ON guardrail_findings(status)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS change_impacts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_symbol TEXT NOT NULL,
            impact_type TEXT NOT NULL,
            target_symbol TEXT NOT NULL,
            target_layer TEXT NOT NULL DEFAULT 'code',
            confidence REAL DEFAULT 1.0,
            detected_at REAL NOT NULL
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_change_impacts_source ON change_impacts(source_symbol)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_change_impacts_layer ON change_impacts(target_layer)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS evolution_metrics (
            symbol_hash TEXT PRIMARY KEY,
            change_count INTEGER DEFAULT 0,
            defect_count INTEGER DEFAULT 0,
            hotspot_score REAL DEFAULT 0.0,
            first_seen REAL,
            last_changed_at REAL,
            updated_at REAL NOT NULL,
            FOREIGN KEY (symbol_hash) REFERENCES symbol_contents(content_hash)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_evolution_hotspot ON evolution_metrics(hotspot_score)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS defect_patterns (
            pattern_id TEXT PRIMARY KEY,
            category TEXT NOT NULL,
            description TEXT NOT NULL,
            detection_rule TEXT DEFAULT '',
            fix_template TEXT DEFAULT '',
            severity TEXT DEFAULT 'warn',
            learned_from TEXT DEFAULT '',
            case_count INTEGER DEFAULT 0,
            created_at REAL NOT NULL
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_defect_patterns_category ON defect_patterns(category)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_defect_patterns_severity ON defect_patterns(severity)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS defect_fixes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pattern_id TEXT,
            symbol_hash TEXT DEFAULT '',
            before_hash TEXT DEFAULT '',
            after_hash TEXT DEFAULT '',
            fix_diff TEXT DEFAULT '',
            effectiveness REAL DEFAULT 0.0,
            created_at REAL NOT NULL,
            FOREIGN KEY (pattern_id) REFERENCES defect_patterns(pattern_id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_defect_fixes_pattern ON defect_fixes(pattern_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_defect_fixes_symbol ON defect_fixes(symbol_hash)")


def _migrate_v10_to_v11(conn: sqlite3.Connection):
    """v10 -> v11: Token 节省账本表

    - 创建 token_savings_ledger 表：记录每次 Agent 操作（RAG / 调用链 / 摘要 / 注释恢复）节省的 token 数
    - 用于宣传利器（"已为你节省 N tokens"）和优化依据（哪些操作节省最多）
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS token_savings_ledger (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            operation TEXT NOT NULL,
            workspace_id INTEGER,
            agent_task_id TEXT DEFAULT '',
            original_tokens INTEGER DEFAULT 0,
            actual_tokens INTEGER DEFAULT 0,
            tokens_saved INTEGER DEFAULT 0,
            savings_pct REAL DEFAULT 0.0,
            detail TEXT DEFAULT '',
            created_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_token_savings_op ON token_savings_ledger(operation)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_token_savings_workspace ON token_savings_ledger(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_token_savings_created ON token_savings_ledger(created_at)")


def _migrate_v11_to_v12(conn: sqlite3.Connection):
    """v11 -> v12: 安全文件编辑审计表（Agent OS 核心：propose_edit 安全编辑流水线）

    - 创建 file_edit_audit 表：记录 Agent 通过 propose_edit 提交的每一次编辑
    - 字段包含 file_hash_before/after（SHA-256 校验）、diff_summary、status 状态机
    - status 流转：pending -> applied / reverted / failed
    - 关联 workspace_id 和 agent_task_id，便于按工作区/任务追溯
    - 新增 file_path / status / agent_task_id 三个索引，支持按文件、状态、任务查询
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS file_edit_audit (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER,
            file_path TEXT NOT NULL,
            operation TEXT NOT NULL,
            file_hash_before TEXT DEFAULT '',
            file_hash_after TEXT DEFAULT '',
            symbol_hash TEXT DEFAULT '',
            agent_task_id TEXT DEFAULT '',
            diff_summary TEXT DEFAULT '',
            status TEXT DEFAULT 'pending',
            created_at REAL NOT NULL,
            applied_at REAL DEFAULT 0,
            reverted_at REAL DEFAULT 0,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_edit_audit_file ON file_edit_audit(file_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_edit_audit_status ON file_edit_audit(status)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_edit_audit_task ON file_edit_audit(agent_task_id)")


def _migrate_v12_to_v13(conn: sqlite3.Connection):
    """v12 -> v13: 跨仓库分析表

    - 创建 cross_repo_deps 表：记录仓库间的依赖关系（import / call / shared_symbol）
    - 用于跨仓库影响分析、共享代码识别、依赖变更传播追踪
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS cross_repo_deps (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_workspace_id INTEGER NOT NULL,
            target_workspace_id INTEGER NOT NULL,
            dependency_type TEXT NOT NULL,
            source_symbol_hash TEXT DEFAULT '',
            target_symbol_hash TEXT DEFAULT '',
            evidence TEXT DEFAULT '',
            confidence REAL DEFAULT 0.0,
            detected_at REAL NOT NULL,
            FOREIGN KEY (source_workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (target_workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_cross_repo_source ON cross_repo_deps(source_workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_cross_repo_target ON cross_repo_deps(target_workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_cross_repo_type ON cross_repo_deps(dependency_type)")


def _migrate_v13_to_v14(conn: sqlite3.Connection):
    """v13 -> v14: 归档表（类 Java GC 老年代）

    - 创建 archived_files 表：被 .gitignore / .callwardenignore 命中的文件迁出主表
    - 保留 file_instance_id 关联和符号/调用数统计，便于取消 ignore 后复活
    - file_instances.status 新增 'archived' 状态（无需 ALTER，status 是 TEXT）
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS archived_files (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_instance_id INTEGER NOT NULL,
            workspace_id INTEGER NOT NULL,
            rel_path TEXT NOT NULL,
            abs_path TEXT NOT NULL,
            content_hash TEXT DEFAULT '',
            symbol_count INTEGER DEFAULT 0,
            call_count INTEGER DEFAULT 0,
            archive_reason TEXT DEFAULT '',
            archived_at REAL NOT NULL,
            FOREIGN KEY (file_instance_id) REFERENCES file_instances(id),
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_archived_files_instance ON archived_files(file_instance_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_archived_files_workspace ON archived_files(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_archived_files_path ON archived_files(rel_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_archived_files_hash ON archived_files(content_hash)")


def _migrate_v14_to_v15(conn: sqlite3.Connection):
    """v14 -> v15: 父子任务支持

    - tasks 表增加 parent_id / depth / sort_order 三列
    - 已有任务默认 parent_id='', depth=0, sort_order=0
    - 增加 parent_id 和 status 索引，加速任务树遍历
    """
    # SQLite 不支持 ADD COLUMN IF NOT EXISTS，用 PRAGMA table_info 检测
    cur = conn.execute("PRAGMA table_info(tasks)")
    cols = {row[1] for row in cur.fetchall()}

    if "parent_id" not in cols:
        conn.execute("ALTER TABLE tasks ADD COLUMN parent_id TEXT DEFAULT ''")
    if "depth" not in cols:
        conn.execute(
            "ALTER TABLE tasks ADD COLUMN depth INTEGER NOT NULL DEFAULT 0")
    if "sort_order" not in cols:
        conn.execute(
            "ALTER TABLE tasks ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0")

    # 已有任务设置默认值
    conn.execute(
        "UPDATE tasks SET parent_id = '' WHERE parent_id IS NULL OR parent_id = ''")
    conn.execute("UPDATE tasks SET depth = 0 WHERE depth IS NULL")
    conn.execute("UPDATE tasks SET sort_order = 0 WHERE sort_order IS NULL")

    # 索引
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_tasks_parent ON tasks(parent_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status)")


def _migrate_v15_to_v16(conn: sqlite3.Connection):
    """v15 -> v16: 外部符号表（标准库 + 第三方包）

    - external_symbols: 存储项目外部的符号信息
    - package_versions: 记录已导入的包及其版本
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS external_symbols (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            package_name TEXT NOT NULL,
            package_version TEXT DEFAULT '',
            module_path TEXT NOT NULL,
            qualified_name TEXT NOT NULL UNIQUE,
            symbol_name TEXT NOT NULL,
            symbol_kind TEXT DEFAULT 'fn',
            signature TEXT DEFAULT '',
            docstring TEXT DEFAULT '',
            source_file TEXT DEFAULT '',
            imported_at REAL NOT NULL DEFAULT (strftime('%s', 'now'))
        )
    """)

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_external_symbols_name ON external_symbols(symbol_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_external_symbols_qualified ON external_symbols(qualified_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_external_symbols_package ON external_symbols(package_name)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_external_symbols_module ON external_symbols(module_path)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS package_versions (
            package_name TEXT NOT NULL,
            package_version TEXT NOT NULL,
            installed_at REAL NOT NULL DEFAULT (strftime('%s', 'now')),
            PRIMARY KEY (package_name, package_version)
        )
    """)


def _migrate_v16_to_v17(conn: sqlite3.Connection):
    """v16 -> v17: 任务-符号变更归因表"""
    conn.execute("""
        CREATE TABLE IF NOT EXISTS task_symbol_changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER,
            task_id TEXT NOT NULL,
            step_id TEXT DEFAULT '',
            edit_audit_id INTEGER DEFAULT 0,
            change_audit_id TEXT DEFAULT '',
            file_path TEXT NOT NULL,
            qualified_name TEXT DEFAULT '',
            symbol_name TEXT DEFAULT '',
            symbol_hash_before TEXT DEFAULT '',
            symbol_hash_after TEXT DEFAULT '',
            change_type TEXT NOT NULL DEFAULT 'modified',
            source TEXT NOT NULL DEFAULT 'manual',
            metadata TEXT DEFAULT '',
            created_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (task_id) REFERENCES tasks(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_task ON task_symbol_changes(task_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_step ON task_symbol_changes(step_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_edit ON task_symbol_changes(edit_audit_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_file ON task_symbol_changes(file_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_before ON task_symbol_changes(symbol_hash_before)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_after ON task_symbol_changes(symbol_hash_after)")


def _migrate_v17_to_v18(conn: sqlite3.Connection):
    """v17 -> v18: 外部包冷数据追踪字段"""
    cur = conn.execute("PRAGMA table_info(package_versions)")
    cols = {row[1] for row in cur.fetchall()}

    if "last_seen_at" not in cols:
        conn.execute(
            "ALTER TABLE package_versions ADD COLUMN last_seen_at REAL NOT NULL DEFAULT 0")
        conn.execute(
            "UPDATE package_versions SET last_seen_at = installed_at WHERE last_seen_at IS NULL OR last_seen_at = 0")
    if "last_used_at" not in cols:
        conn.execute(
            "ALTER TABLE package_versions ADD COLUMN last_used_at REAL DEFAULT 0")
    if "import_source" not in cols:
        conn.execute(
            "ALTER TABLE package_versions ADD COLUMN import_source TEXT DEFAULT 'external'")


def _migrate_v18_to_v19(conn: sqlite3.Connection):
    """v18 -> v19: GC retention 策略表"""
    conn.execute("""
        CREATE TABLE IF NOT EXISTS gc_policies (
            workspace_id INTEGER PRIMARY KEY,
            older_than_days INTEGER NOT NULL DEFAULT 365,
            keep_versions INTEGER NOT NULL DEFAULT 100,
            include_external INTEGER NOT NULL DEFAULT 0,
            external_stale_days INTEGER NOT NULL DEFAULT 365,
            backup_enabled INTEGER NOT NULL DEFAULT 1,
            vacuum_enabled INTEGER NOT NULL DEFAULT 0,
            updated_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)


def _migrate_v19_to_v20(conn: sqlite3.Connection):
    """v19 -> v20: GC 运行审计表

    记录每次 retention/archive/purge 的策略参数、候选数量、实删数量、
    备份路径、起止时间和状态，便于事后追溯"为什么少了数据"。
    使用 CREATE TABLE IF NOT EXISTS 保证旧库重复执行幂等。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS gc_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER,
            operation TEXT NOT NULL,
            dry_run INTEGER NOT NULL DEFAULT 0,
            policy_json TEXT DEFAULT '',
            candidate_counts TEXT DEFAULT '{}',
            deleted_counts TEXT DEFAULT '{}',
            backup_path TEXT DEFAULT '',
            backup_size INTEGER DEFAULT 0,
            started_at REAL NOT NULL,
            completed_at REAL,
            status TEXT NOT NULL DEFAULT 'running',
            error TEXT DEFAULT '',
            operator TEXT DEFAULT 'cli',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_gc_runs_workspace ON gc_runs(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_gc_runs_operation ON gc_runs(operation)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_gc_runs_status ON gc_runs(status)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_gc_runs_started ON gc_runs(started_at)")


def _migrate_v20_to_v21(conn: sqlite3.Connection):
    """v20 -> v21: 任务质量门禁发现表

    承载任务完成门禁发现，区别于通用 guardrail_findings：
    把 Semgrep、复杂度、调用链一致性、scope violation、i18n 硬编码等
    质量问题挂到 task/step 上，使 open error/block finding 阻止任务进入 done。
    使用 CREATE TABLE IF NOT EXISTS 保证旧库重复执行幂等。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS task_quality_findings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER,
            task_id TEXT NOT NULL,
            step_id TEXT DEFAULT '',
            finding_type TEXT NOT NULL,
            severity TEXT NOT NULL DEFAULT 'warn',
            status TEXT NOT NULL DEFAULT 'open',
            message TEXT NOT NULL,
            evidence TEXT DEFAULT '',
            source TEXT DEFAULT '',
            created_at REAL NOT NULL,
            resolved_at REAL,
            resolved_by TEXT DEFAULT '',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (task_id) REFERENCES tasks(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_quality_task ON task_quality_findings(task_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_quality_step ON task_quality_findings(step_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_quality_status ON task_quality_findings(status)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_quality_severity ON task_quality_findings(severity)")


def _migrate_v21_to_v22(conn: sqlite3.Connection):
    """v21 -> v22: 审计签名链表

    为关键审计表（task_quality_findings / change_audit / file_edit_audit 等）
    生成可验证的 hash/HMAC 链，防止误改或有意篡改。
    每条记录包含 payload_hash + prev_signature + record_signature，形成链式结构。
    第一阶段使用 SHA-256 链（signing_key_id='local'）；第二阶段可切换到 HMAC。
    使用 CREATE TABLE IF NOT EXISTS 保证旧库重复执行幂等。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS audit_chain (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            table_name TEXT NOT NULL,
            record_id TEXT NOT NULL,
            operation TEXT NOT NULL DEFAULT 'insert',
            payload_hash TEXT NOT NULL,
            prev_signature TEXT DEFAULT '',
            record_signature TEXT NOT NULL,
            signing_key_id TEXT DEFAULT 'local',
            signed_at REAL NOT NULL
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_audit_chain_table_record ON audit_chain(table_name, record_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_audit_chain_signature ON audit_chain(record_signature)")


def _migrate_v22_to_v23(conn: sqlite3.Connection):
    """v22 -> v23: Agent Rule Memory 表

    新增三张表，承载"项目规则记忆"全链路：
    - agent_rule_candidates: 候选规则（默认 pending，需 accept 后才生效）
    - agent_rules: 已接受规则（status=active 才参与上下文注入和 AGENTS.md 同步）
    - agent_rule_sync_log: 同步日志（记录每次 AGENTS.md 同步的摘要，便于审计追溯）

    设计原则：
    1. 候选规则不直接生效，避免误注入到 Agent 上下文。
    2. accepted 规则通过 get_applicable_rules 按 scope 匹配后注入到
       task_next_step / work_next_job / get_symbol / file_symbol_content。
    3. AGENTS.md 同步默认 dry-run，apply 时只改 marker block，不触碰人工维护内容。

    使用 CREATE TABLE IF NOT EXISTS 保证旧库重复执行幂等。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS agent_rule_candidates (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            rule_text TEXT NOT NULL,
            scope_json TEXT DEFAULT '{}',
            severity TEXT DEFAULT 'info',
            source TEXT DEFAULT 'manual',
            evidence_json TEXT DEFAULT '{}',
            confidence REAL DEFAULT 0.0,
            status TEXT DEFAULT 'pending',
            created_at REAL NOT NULL,
            reviewed_at REAL,
            reviewer TEXT DEFAULT '',
            linked_rule_id TEXT DEFAULT ''
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rule_candidates_status ON agent_rule_candidates(status)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rule_candidates_source ON agent_rule_candidates(source)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rule_candidates_severity ON agent_rule_candidates(severity)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS agent_rules (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            rule_text TEXT NOT NULL,
            scope_json TEXT DEFAULT '{}',
            severity TEXT DEFAULT 'info',
            status TEXT DEFAULT 'active',
            source_candidate_id TEXT DEFAULT '',
            evidence_json TEXT DEFAULT '{}',
            created_at REAL NOT NULL,
            updated_at REAL NOT NULL,
            synced_to_agents_md INTEGER DEFAULT 0,
            sync_hash TEXT DEFAULT ''
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rules_status ON agent_rules(status)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rules_severity ON agent_rules(severity)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rules_synced ON agent_rules(synced_to_agents_md)")

    conn.execute("""
        CREATE TABLE IF NOT EXISTS agent_rule_sync_log (
            id TEXT PRIMARY KEY,
            target_path TEXT NOT NULL,
            rule_ids_json TEXT DEFAULT '[]',
            before_hash TEXT DEFAULT '',
            after_hash TEXT DEFAULT '',
            dry_run INTEGER DEFAULT 1,
            created_at REAL NOT NULL,
            actor TEXT DEFAULT 'agent'
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rule_sync_log_target ON agent_rule_sync_log(target_path)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_rule_sync_log_created ON agent_rule_sync_log(created_at)")


def _migrate_v23_to_v24(conn: sqlite3.Connection):
    """v23 -> v24: tasks 表新增 applied_at 字段

    任务状态机设计为 open → in_progress → review → applied → closed，
    但之前只实现了 open → in_progress → review，缺少 review → applied → closed 转换。

    新增 applied_at 字段记录 review → applied 的审核通过时间，与 closed_at 配合
    完成完整状态机。设计原则：写代码的 Agent 不能自己 applied/closed，必须由其他
    会话的 LLM 审核 applied 和 closed，避免奖励函数激励直接 close。

    使用 PRAGMA table_info 检测字段是否存在，保证幂等。
    """
    cur = conn.execute("PRAGMA table_info(tasks)")
    cols = {row[1] for row in cur.fetchall()}
    if "applied_at" not in cols:
        conn.execute("ALTER TABLE tasks ADD COLUMN applied_at REAL")


def _migrate_v24_to_v25(conn: sqlite3.Connection):
    """v24 -> v25: 新增 workspace_scan_runs 表（自举扫描基线）

    自举闭环需要记录每次 capture/review 的基线（commit / status_hash / mtime / manifest），
    用于判断两次扫描之间真实变更了哪些文件，并关联 task/step。

    设计决策：
    - 不在 workspaces 表加字段，而是新建独立 scan run 表（一个 workspace 可有多次扫描）
    - Git 项目优先用 git_head + git_status_hash；非 Git 项目回退到 root_mtime + manifest_hash
    - 第一阶段不实现 workspace_scan_files（逐文件 manifest 表），优先复用 file_instances.mtime

    使用 CREATE TABLE IF NOT EXISTS 保证幂等。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS workspace_scan_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            purpose TEXT NOT NULL DEFAULT 'bootstrap',
            task_id TEXT DEFAULT '',
            step_id TEXT DEFAULT '',
            baseline_type TEXT NOT NULL DEFAULT 'git',
            git_head TEXT DEFAULT '',
            git_merge_base TEXT DEFAULT '',
            git_status_hash TEXT DEFAULT '',
            root_mtime REAL DEFAULT 0,
            file_count INTEGER DEFAULT 0,
            manifest_hash TEXT DEFAULT '',
            changed_files_json TEXT DEFAULT '[]',
            metadata_json TEXT DEFAULT '{}',
            started_at REAL NOT NULL,
            completed_at REAL,
            status TEXT DEFAULT 'running',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_workspace_scan_runs_workspace
        ON workspace_scan_runs(workspace_id, purpose, started_at)
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_workspace_scan_runs_task
        ON workspace_scan_runs(task_id, step_id)
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_workspace_scan_runs_git_head
        ON workspace_scan_runs(git_head)
    """)


def _migrate_v25_to_v26(conn: sqlite3.Connection):
    """v25 -> v26: symbols 表新增 UNIQUE 索引 + UPSERT 支持

    问题背景：
    - symbols 表缺少 (file_instance_id, name, start_line) 的 UNIQUE 约束
    - 并发写入或重复 refresh 时可能产生重复符号行，导致查询返回重复结果
    - 改用 UPSERT（INSERT ... ON CONFLICT ... DO UPDATE）可避免重复插入

    迁移步骤：
    1. 清理已存在的重复行（按 file_instance_id + name + start_line 分组，保留最小 id）
    2. 创建 UNIQUE INDEX idx_symbols_unique

    幂等性：CREATE UNIQUE INDEX IF NOT EXISTS 保证可重复执行。
    防御性：symbols 表不存在时跳过（兼容合成测试库）。
    """
    # 检查 symbols 表是否存在（防御性：合成测试库可能未创建此表）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='symbols'"
    )
    if not cur.fetchone():
        return  # symbols 表不存在，跳过迁移

    # 1. 清理重复行：保留每组 (file_instance_id, name, start_line) 中 id 最小的行
    conn.execute("""
        DELETE FROM symbols
        WHERE id NOT IN (
            SELECT MIN(id) FROM symbols
            GROUP BY file_instance_id, name, start_line
        )
    """)
    # 2. 创建 UNIQUE 索引
    conn.execute("""
        CREATE UNIQUE INDEX IF NOT EXISTS idx_symbols_unique
        ON symbols(file_instance_id, name, start_line)
    """)


def _migrate_v26_to_v27(conn: sqlite3.Connection):
    """v26 -> v27: 新增 clone_pairs 表（重复代码检测）

    问题背景：
    - 缺少重复代码（克隆）检测结果存储，无法支持重构决策
    - 基于 tree-sitter token 序列的 Type-1/2/3 克隆检测需要持久化结果

    迁移步骤：
    1. 创建 clone_pairs 表（含 5 个索引 + 1 个 UNIQUE 索引）

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 保证可重复执行。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS clone_pairs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            symbol_a_id INTEGER NOT NULL,
            symbol_b_id INTEGER NOT NULL,
            clone_type INTEGER NOT NULL,
            similarity REAL NOT NULL,
            token_hash TEXT NOT NULL DEFAULT '',
            lines_a INTEGER DEFAULT 0,
            lines_b INTEGER DEFAULT 0,
            detected_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (symbol_a_id) REFERENCES symbols(id),
            FOREIGN KEY (symbol_b_id) REFERENCES symbols(id)
        )
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_clone_pairs_workspace
        ON clone_pairs(workspace_id, detected_at)
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_clone_pairs_symbol_a
        ON clone_pairs(symbol_a_id)
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_clone_pairs_symbol_b
        ON clone_pairs(symbol_b_id)
    """)
    conn.execute("""
        CREATE INDEX IF NOT EXISTS idx_clone_pairs_type
        ON clone_pairs(clone_type, similarity)
    """)
    conn.execute("""
        CREATE UNIQUE INDEX IF NOT EXISTS idx_clone_pairs_unique
        ON clone_pairs(workspace_id, symbol_a_id, symbol_b_id, clone_type)
    """)


def _migrate_v27_to_v28(conn: sqlite3.Connection):
    """v27 -> v28: file_versions 表新增 ast_cache 字段（AST 增量索引）

    问题背景：
    - 大文件每次 refresh 都要全量重新解析 AST，性能瓶颈明显
    - tree-sitter 支持增量解析（parse(prev_tree, new_content)），但需要持久化上一次的 AST
    - 缺少 AST 序列化存储字段，无法跨进程/会话复用上一次的解析结果

    迁移步骤：
    1. file_versions 表新增 ast_cache BLOB 字段，存储 tree-sitter AST 序列化字节流

    幂等性：使用 PRAGMA table_info 检测字段是否存在，保证可重复执行。
    防御性：file_versions 表不存在时跳过（兼容合成测试库）。
    """
    # 检查 file_versions 表是否存在（防御性：合成测试库可能未创建此表）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='file_versions'"
    )
    if not cur.fetchone():
        return  # file_versions 表不存在，跳过迁移

    # 检查 ast_cache 字段是否已存在（幂等性）
    cur = conn.execute("PRAGMA table_info(file_versions)")
    cols = {row[1] for row in cur.fetchall()}
    if "ast_cache" not in cols:
        conn.execute(
            "ALTER TABLE file_versions ADD COLUMN ast_cache BLOB DEFAULT NULL")


def _migrate_v28_to_v29(conn: sqlite3.Connection):
    """v28 -> v29: 新增 audit_key_rotations 表（审计签名密钥轮换）

    问题背景：
    - audit_chain 的签名密钥（HMAC key）固定不变，无法轮换
    - 密钥泄露后无法切换到新密钥，旧记录也无法用旧密钥验证
    - 缺少密钥轮换记录，无法按时间点选择对应密钥验证

    迁移步骤：
    1. 创建 audit_key_rotations 表，记录每次轮换的 key_id / key_secret / rotated_at / is_active

    幂等性：使用 CREATE TABLE IF NOT EXISTS，保证可重复执行。
    """
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS audit_key_rotations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key_id TEXT NOT NULL UNIQUE,
            key_secret TEXT NOT NULL,
            rotated_at REAL NOT NULL,
            is_active INTEGER NOT NULL DEFAULT 0
        )
        """
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_audit_key_rotations_active "
        "ON audit_key_rotations(is_active)"
    )


def _migrate_v29_to_v30(conn: sqlite3.Connection):
    """v29 -> v30: workspaces 表新增 active_task_id 字段（active task 持久化）

    问题背景：
    - task_capture_diff_auto 依赖 CALLWARDEN_TASK_ID 环境变量，但该变量无自动传播机制
    - 子进程无法反向修改父 shell 的环境变量，用户每次切换任务都要手动 export
    - 默认安装下 post-commit hook 闭环实际是关的（用户忘记 export 时静默跳过）

    迁移步骤：
    1. workspaces 表新增 active_task_id 字段（TEXT，默认空串）
    2. 新增 idx_workspaces_active_task 索引

    幂等性：用 PRAGMA table_info 检测字段是否存在，已存在则跳过 ALTER TABLE。
    """
    cur = conn.execute("PRAGMA table_info(workspaces)")
    cols = {row[1] for row in cur.fetchall()}
    if "active_task_id" not in cols:
        conn.execute(
            "ALTER TABLE workspaces ADD COLUMN active_task_id TEXT DEFAULT ''"
        )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_workspaces_active_task "
        "ON workspaces(active_task_id)"
    )


def _migrate_v30_to_v31(conn: sqlite3.Connection):
    """v30 -> v31: FTS5 全文索引（symbols_fts 虚拟表 + 同步触发器）

    P2 优化：search_symbols 从 LIKE '%query%' 全表扫改为 FTS5 子串匹配。
    trigram tokenizer 把文本拆成 3-gram，支持任意子串匹配（camelCase/snake_case
    都能命中），比 LIKE 全表扫快。

    迁移步骤：
    1. 创建 symbols_fts 外部内容虚拟表（content='symbols'，trigram 分词）
    2. 创建 3 个同步触发器（AFTER INSERT/UPDATE/DELETE ON symbols）
    3. 用 rebuild 命令从 symbols 表全量导入到 FTS5 索引

    幂等性：用 CREATE ... IF NOT EXISTS，已存在则跳过。
    """
    conn.execute(
        "CREATE VIRTUAL TABLE IF NOT EXISTS symbols_fts USING fts5("
        "name, qualified_name, content='symbols', content_rowid='id', tokenize='trigram')"
    )
    # 检查 symbols 表是否存在（极简旧库可能缺基础表）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='symbols'"
    )
    if not cur.fetchone():
        return  # symbols 表不存在，跳过触发器和 rebuild（全新库通过 SCHEMA_SQL 创建）
    conn.executescript(
        """
        CREATE TRIGGER IF NOT EXISTS symbols_fts_ai AFTER INSERT ON symbols BEGIN
            INSERT INTO symbols_fts(rowid, name, qualified_name)
            VALUES (new.id, new.name, new.qualified_name);
        END;
        CREATE TRIGGER IF NOT EXISTS symbols_fts_ad AFTER DELETE ON symbols BEGIN
            INSERT INTO symbols_fts(symbols_fts, rowid, name, qualified_name)
            VALUES ('delete', old.id, old.name, old.qualified_name);
        END;
        CREATE TRIGGER IF NOT EXISTS symbols_fts_au AFTER UPDATE ON symbols BEGIN
            INSERT INTO symbols_fts(symbols_fts, rowid, name, qualified_name)
            VALUES ('delete', old.id, old.name, old.qualified_name);
            INSERT INTO symbols_fts(rowid, name, qualified_name)
            VALUES (new.id, new.name, new.qualified_name);
        END;
        """
    )
    # 重建索引：rebuild 命令会清空 FTS5 索引并从 symbols 表全量导入
    # 外部内容表的 rebuild 直接读取 content table，无需手动 INSERT
    conn.execute("INSERT INTO symbols_fts(symbols_fts) VALUES('rebuild')")


def _migrate_v31_to_v32(conn: sqlite3.Connection):
    """v31 -> v32: P6 索引精简 — 删除 idx_calls_callee

    GraphStore CSR 内存索引已覆盖 get_callers 查询路径（callee_name → caller_ids），
    WHERE callee_name=? 查询走内存短路，SQL 降级路径仅在 callwarden_core 未安装时触发。

    删除 idx_calls_callee 的收益：
    - 减少 1/3 calls 表索引写入开销（每次 INSERT 少维护一个 B-tree）
    - 减少 ~56MB 索引存储（1M 符号 / 7M 边场景）

    保留的索引：
    - idx_calls_caller（JOIN/DELETE 高频使用）
    - idx_calls_callee_qualified（blast_radius/cross_layer_impact 影响分析专用）

    幂等性：DROP INDEX IF EXISTS，不存在则跳过。
    """
    conn.execute("DROP INDEX IF EXISTS idx_calls_callee")


def _migrate_v32_to_v33(conn: sqlite3.Connection):
    """v32 -> v33: 用整数部分索引替代反向调用长文本索引

    已解析调用通过 callee_id 连接目标符号。整数 key 比 qualified_name 文本 key
    更紧凑，部分索引同时排除 callee_id=0 的未解析调用。先建新索引再删除旧索引，
    迁移失败回滚后仍保留原查询能力。

    Fail-soft：极简库（如测试构造的 v21 库）可能没有 calls 表，此时跳过索引操作。
    DROP INDEX IF EXISTS 本身对缺失表安全，但 CREATE INDEX ON calls(...) 要求表存在。
    """
    calls_exists = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='calls'"
    ).fetchone() is not None
    if not calls_exists:
        return  # calls 表不存在（极简库或迁移中间态），跳过索引操作
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calls_callee_id_resolved "
        "ON calls(callee_id) WHERE callee_id > 0"
    )
    conn.execute("DROP INDEX IF EXISTS idx_calls_callee_qualified")


def _migrate_v33_to_v34(conn: sqlite3.Connection):
    """v33 -> v34: 创建 test_case_relations + test_runs 表

    静态扫描能力补全（子任务1+2）所需的两张表：
    - test_case_relations: test_fn ↔ tested_fn 关联（direct_call / name_convention / indirect）
    - test_runs: CI 测试运行结果（passed/failed/skipped/error），来源 JUnit XML 导入

    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v33 库。
    使用 CREATE TABLE/INDEX IF NOT EXISTS，幂等可重复执行。
    """
    # test_case_relations 表
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS test_case_relations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            test_fn_id INTEGER NOT NULL,
            tested_fn_id INTEGER NOT NULL,
            match_method TEXT NOT NULL,
            confidence TEXT NOT NULL DEFAULT 'mid',
            detected_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (test_fn_id) REFERENCES symbols(id),
            FOREIGN KEY (tested_fn_id) REFERENCES symbols(id)
        )
        """
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_case_relations_ws "
        "ON test_case_relations(workspace_id, tested_fn_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_case_relations_test "
        "ON test_case_relations(test_fn_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_case_relations_tested "
        "ON test_case_relations(tested_fn_id)"
    )
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_test_case_relations_unique "
        "ON test_case_relations(workspace_id, test_fn_id, tested_fn_id, match_method)"
    )

    # test_runs 表
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS test_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            test_fn_id INTEGER NOT NULL,
            test_name TEXT NOT NULL,
            test_class TEXT DEFAULT '',
            test_file TEXT DEFAULT '',
            status TEXT NOT NULL,
            duration_ms REAL DEFAULT 0,
            error_message TEXT DEFAULT '',
            error_type TEXT DEFAULT '',
            ci_run_id TEXT DEFAULT '',
            ci_url TEXT DEFAULT '',
            run_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (test_fn_id) REFERENCES symbols(id)
        )
        """
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_runs_workspace "
        "ON test_runs(workspace_id, run_at)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_runs_test "
        "ON test_runs(test_fn_id, run_at)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_runs_status "
        "ON test_runs(status, run_at)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_test_runs_ci "
        "ON test_runs(ci_run_id)"
    )


def _migrate_v34_to_v35(conn: sqlite3.Connection):
    """v34 -> v35: task_symbol_changes 加 source_commit_hash 字段 + 索引

    打通 task_id ↔ commit_id ↔ symbol_hash 三角关联：
    - task_symbol_changes 已有 task_id ↔ symbol_hash（v17）
    - git_symbol_changes 已有 commit_id ↔ symbol_hash（v4）
    - 新增 source_commit_hash 字段让 task_symbol_changes 也能查到 commit_id

    全新数据库已通过 SCHEMA_SQL 创建（含 source_commit_hash 列），本迁移只补齐既有 v34 库。
    Fail-soft：极简库可能没有 task_symbol_changes 表，跳过。
    """
    # 检查表是否存在（极简库可能没有）
    tsc_exists = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='task_symbol_changes'"
    ).fetchone() is not None
    if not tsc_exists:
        return
    # 检查字段是否已存在（幂等）
    cur = conn.execute("PRAGMA table_info(task_symbol_changes)")
    columns = {row[1] for row in cur.fetchall()}
    if "source_commit_hash" not in columns:
        conn.execute(
            "ALTER TABLE task_symbol_changes ADD COLUMN source_commit_hash TEXT DEFAULT ''"
        )
    # 索引幂等
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_symbol_changes_commit "
        "ON task_symbol_changes(source_commit_hash)"
    )


def _migrate_v35_to_v36(conn: sqlite3.Connection):
    """v35 -> v36: git_file_changes 加 lines_added / lines_deleted 字段

    churn_analysis 用真实 git 行数变更替代 file_versions 相邻版本差值近似。
    全新数据库已通过 SCHEMA_SQL 创建（含 lines_added / lines_deleted），
    本迁移只补齐既有 v35 库。
    Fail-soft：极简库可能没有 git_file_changes 表（未导入 git 历史），跳过。
    """
    # 检查表是否存在（极简库可能没有 git 历史）
    gfc_exists = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='git_file_changes'"
    ).fetchone() is not None
    if not gfc_exists:
        return
    cur = conn.execute("PRAGMA table_info(git_file_changes)")
    gfc_columns = {row[1] for row in cur.fetchall()}
    if "lines_added" not in gfc_columns:
        conn.execute(
            "ALTER TABLE git_file_changes ADD COLUMN lines_added INTEGER DEFAULT 0")
    if "lines_deleted" not in gfc_columns:
        conn.execute(
            "ALTER TABLE git_file_changes ADD COLUMN lines_deleted INTEGER DEFAULT 0")


def _migrate_v36_to_v37(conn: sqlite3.Connection):
    """v36 -> v37: 创建 destructive_operations 表

    L2 破坏性 git 操作记录：force push / reset --hard 等破坏性操作历史。
    软门禁设计：记录但不阻止（与 L1 软门禁一致），pre-push hook 自动写入。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v36 库。
    """
    conn.execute("""
        CREATE TABLE IF NOT EXISTS destructive_operations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            operation_type TEXT NOT NULL,
            local_ref TEXT DEFAULT '',
            local_sha TEXT DEFAULT '',
            remote_ref TEXT DEFAULT '',
            remote_sha TEXT DEFAULT '',
            commit_hash TEXT DEFAULT '',
            task_id TEXT DEFAULT '',
            blocked INTEGER DEFAULT 0,
            message TEXT DEFAULT '',
            created_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
    """)
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_destructive_ops_workspace ON destructive_operations(workspace_id)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_destructive_ops_type ON destructive_operations(operation_type)")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_destructive_ops_created ON destructive_operations(created_at)")


def _migrate_v37_to_v38(conn: sqlite3.Connection):
    """v37 -> v38: get_stats 加速索引（by_kind / depth_distribution GROUP BY 优化）

    背景：100K 符号 get_stats 209ms，其中 by_kind GROUP BY 26ms + depth_distribution GROUP BY 42ms
    占 33%。两个 GROUP BY 都因 JOIN file_instances 过滤 workspace 后无法走索引顺序扫描，需 TEMP B-TREE 排序。

    新增 2 个索引：
    - idx_symbols_kind_file (kind, file_instance_id)：让 by_kind GROUP BY 走 covering index，
      配合 IN 子查询让优化器选此索引（而非 idx_symbols_file），避免 TEMP B-TREE for GROUP BY。
    - idx_symbols_depth_file_fn (depth, file_instance_id) WHERE kind IN ('fn', 'test_fn') AND depth >= 0：
      部分索引，让 depth_distribution GROUP BY 走索引扫描，跳过非 fn/test_fn 符号。

    配合 ANALYZE：SQLite 优化器需要 sqlite_stat1 统计信息才会选新索引。
    无 ANALYZE 时优化器倾向走 idx_symbols_file（已熟悉），新索引不会被选中。
    100K 符号实测 ANALYZE 一次约 78ms，但 by_kind 23→6ms + depth 35→15ms（每次 get_stats 节省 37ms），
    跑 3 次 get_stats 即回本。

    EXPLAIN 实测（100K 符号）：
    - by_kind 旧 SQL（JOIN）: 26ms → 新 SQL（IN 子查询）+ 新索引 + ANALYZE: 6ms（4.3x 加速）
    - depth 旧 SQL（JOIN）: 42ms → 新 SQL（IN 子查询）+ 新索引 + ANALYZE: 15ms（2.8x 加速）

    全新数据库已通过 SCHEMA_INDEXES_SQL 创建索引，本迁移只补齐既有 v37 库，并跑 ANALYZE。
    """
    # 空库（如 v21 初始 DB）可能还没有 symbols 表，先检查再建索引
    has_symbols = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='symbols'"
    ).fetchone()
    if not has_symbols:
        return
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_symbols_kind_file ON symbols(kind, file_instance_id)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_symbols_depth_file_fn ON symbols(depth, file_instance_id) WHERE kind IN ('fn', 'test_fn') AND depth >= 0")
    # ANALYZE 让优化器收集 sqlite_stat1 统计信息，否则不会选新索引
    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass  # 某些 SQLite 版本/模式不支持 ANALYZE，忽略


def _migrate_v38_to_v39(conn: sqlite3.Connection):
    """v38 -> v39: call_chain_up/down BFS 加速索引（callee_qualified 查询）

    背景：call_chain_up/get_call_chain_down 的 BFS 按 callee_qualified（找上游）或
    caller_qualified（找下游）查找 call_versions。旧索引只有 idx_call_versions_caller
    (caller_qualified)，按 callee_qualified 查找时全表扫描。

    100K 符号实测：
    - 单层 BFS SQL（按 callee_qualified IN (...) 查）: 6.87ms
    - 加 idx_call_versions_callee_current 后: 0.01ms（687x 加速）

    索引设计：
    - (callee_qualified, file_version_id) 复合键：让 IN 查询走 covering index，
      无需回表查 file_version_id（用于 JOIN file_versions 过滤 is_current）
    - 部分索引 WHERE caller_qualified != '': 过滤空 caller 行（约占 10-20%），
      减少索引体积；下游查询走 idx_call_versions_caller 不受影响。

    全新数据库已通过 SCHEMA_INDEXES_SQL 创建索引，本迁移只补齐既有 v38 库，并跑 ANALYZE。
    """
    # 空库（如 v21 初始 DB）可能还没有 call_versions 表，先检查再建索引
    has_table = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='call_versions'"
    ).fetchone()
    if not has_table:
        return
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_call_versions_callee_current "
        "ON call_versions(callee_qualified, file_version_id) "
        "WHERE caller_qualified != ''"
    )
    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v39_to_v40(conn: sqlite3.Connection):
    """v39 -> v40: A14 增量扫描 — semgrep_findings 加 scan_id 字段 + 索引

    背景：A14 评审缺陷 — 旧 schema 中 semgrep_findings 没有与 semgrep_scans 关联的字段，
    无法识别某条 finding 属于哪次扫描，导致增量扫描无法清理变更文件的 stale 记录。

    修复：新增 scan_id INTEGER DEFAULT 0 列（向后兼容旧数据为 0），并加索引让按 scan_id
    清理走索引扫描。增量扫描流程：
    1) 调用 IncrementalAnalyzer.get_changed_files() 取变更文件列表
    2) 在 save_semgrep_findings 内 INSERT semgrep_scans(scan_type='incremental')
    3) 把 scan_id 写入每条 finding 的 scan_id 字段
    4) 扫描完成后按 file_instance_id 删除该批变更文件的旧 findings（保留本次新增）

    幂等性：用 PRAGMA table_info 检测字段是否存在，已存在则跳过 ALTER TABLE。
    全新数据库已通过 SCHEMA_SQL 创建字段，本迁移只补齐既有 v39 库。
    """
    # 空库（如 v21 初始 DB）可能还没有 semgrep_findings 表，先检查
    has_table = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='semgrep_findings'"
    ).fetchone()
    if not has_table:
        return
    # 检测 scan_id 列是否已存在（幂等）
    cur = conn.execute("PRAGMA table_info(semgrep_findings)")
    columns = {row["name"] for row in cur.fetchall()}
    if "scan_id" not in columns:
        conn.execute(
            "ALTER TABLE semgrep_findings ADD COLUMN scan_id INTEGER DEFAULT 0"
        )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semgrep_scan_id ON semgrep_findings(scan_id)"
    )
    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v40_to_v41(conn: sqlite3.Connection):
    """v40 -> v41: P1-2 跨仓库依赖去重 — cross_repo_deps 加 UNIQUE 索引

    背景：复审报告 P1-2（feature-matrix-code-reaudit-2026-07-21.md §127-131）指出
    cross_repo_deps 表无 UNIQUE 约束，detect_cross_repo_deps 每次扫描都追加新行，
    重复扫描持续追加记录。

    修复：基于 (source_workspace_id, target_workspace_id, source_symbol_hash,
    target_symbol_hash, dependency_type) 五元组创建 UNIQUE 索引。
    配合 db_cross_repo.py 的 INSERT OR IGNORE 实现幂等写入。

    幂等性：CREATE UNIQUE INDEX IF NOT EXISTS 自动跳过已存在的索引。
    全新数据库已通过 SCHEMA_SQL 创建索引，本迁移只补齐既有 v40 库。

    数据清理：若既有库中已有重复记录（多次扫描追加的），CREATE UNIQUE INDEX 会失败。
    本迁移先尝试创建索引；若失败，先按五元组去重（保留最大 id 即最新记录），
    再创建索引。
    """
    # 空库（如 v21 初始 DB）可能还没有 cross_repo_deps 表，先检查
    has_table = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='cross_repo_deps'"
    ).fetchone()
    if not has_table:
        return
    # 先尝试直接创建 UNIQUE 索引（无重复记录时一次成功）
    try:
        conn.execute(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_cross_repo_unique "
            "ON cross_repo_deps(source_workspace_id, target_workspace_id, "
            "source_symbol_hash, target_symbol_hash, dependency_type)"
        )
        try:
            conn.execute("ANALYZE")
        except sqlite3.OperationalError:
            pass
        return
    except sqlite3.IntegrityError:
        # 有重复记录，需要先去重
        pass

    # 去重：按五元组保留最大 id（最新记录）
    conn.execute(
        """
        DELETE FROM cross_repo_deps
        WHERE id NOT IN (
            SELECT MAX(id) FROM cross_repo_deps
            GROUP BY source_workspace_id, target_workspace_id,
                     source_symbol_hash, target_symbol_hash, dependency_type
        )
        """
    )

    # 去重后再创建 UNIQUE 索引
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_cross_repo_unique "
        "ON cross_repo_deps(source_workspace_id, target_workspace_id, "
        "source_symbol_hash, target_symbol_hash, dependency_type)"
    )
    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v41_to_v42(conn: sqlite3.Connection):
    """v41 -> v42: 迁移回滚配置表（rollback_config）

    背景：全量 Rust 迁移自举计划 Phase 0 子任务 4 新增 rollback_config 表，
    每个功能子任务在 wire-production step 登记生产入口、回滚入口和回滚窗口。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v41 库。
    """
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS rollback_config (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER,
            task_id TEXT NOT NULL,
            feature_name TEXT NOT NULL,
            phase INTEGER NOT NULL,
            production_entry TEXT NOT NULL,
            rollback_entry TEXT NOT NULL,
            rollback_flag INTEGER NOT NULL DEFAULT 0,
            rollback_window_until TEXT DEFAULT '',
            config_blob TEXT DEFAULT '',
            created_at REAL NOT NULL,
            updated_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (task_id) REFERENCES tasks(id)
        )
        """
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_rollback_config_task ON rollback_config(task_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_rollback_config_feature ON rollback_config(feature_name)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_rollback_config_flag ON rollback_config(rollback_flag)"
    )
    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v42_to_v43(conn: sqlite3.Connection):
    """v42 -> v43: P1 multi-llm-contract-collaboration schema

    新增 8 张表（5 张不可变事件表 + Verifier_Registry + Verifier_Revocation_Record +
    保留窗口配置），覆盖 Requirements 1.7/2.6-2.9/4.3-4.6/6.1/6.3/6.6/6.11-6.13/
    6.16-6.17/6.20/6.23/7.2-7.3/8.4-8.5/13.10。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v42 库。

    不回填猜测的历史绑定（tasks.md 4.1）：旧 test_runs 保持原数据，
    由查询层派生 historical_unbound。
    """
    # 1. task_contract_revisions
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_contract_revisions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            contract_id TEXT NOT NULL,
            revision INTEGER NOT NULL,
            contract_hash TEXT NOT NULL,
            profile TEXT NOT NULL,
            task_id TEXT NOT NULL,
            workspace_id INTEGER,
            envelope_payload TEXT NOT NULL,
            created_at REAL NOT NULL,
            created_by TEXT DEFAULT '',
            UNIQUE(contract_id, revision)
        )
        """
    )
    # 2. task_role_view_events
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_role_view_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            event_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            contract_hash TEXT NOT NULL,
            event_type TEXT NOT NULL,
            view_type TEXT DEFAULT '',
            view_version TEXT DEFAULT '',
            disclosure_phase TEXT DEFAULT '',
            view_manifest_hash TEXT DEFAULT '',
            allowlist_definition_hash TEXT DEFAULT '',
            event_payload TEXT DEFAULT '',
            referenced_verdict_id TEXT DEFAULT '',
            authored_by TEXT DEFAULT '',
            authored_at REAL NOT NULL,
            workspace_id INTEGER
        )
        """
    )
    # 3. task_verdict_events
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_verdict_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            verdict_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            contract_hash TEXT NOT NULL,
            phase TEXT NOT NULL,
            view_manifest_hash TEXT DEFAULT '',
            snapshot_id TEXT DEFAULT '',
            reviewer_identity TEXT DEFAULT '',
            clause_results TEXT DEFAULT '',
            findings TEXT DEFAULT '',
            overall TEXT DEFAULT '',
            attestation TEXT DEFAULT '',
            amendment_ref TEXT DEFAULT '',
            submitted_at REAL NOT NULL,
            workspace_id INTEGER
        )
        """
    )
    # 4. task_evidence_events
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_evidence_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            evidence_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            contract_hash TEXT NOT NULL,
            evidence_type TEXT NOT NULL,
            event_type TEXT NOT NULL DEFAULT 'evidence_appended',
            commit_hash TEXT DEFAULT '',
            workspace_snapshot_id TEXT DEFAULT '',
            file_hashes TEXT DEFAULT '',
            symbol_hashes TEXT DEFAULT '',
            graph_refresh_version TEXT DEFAULT '',
            verifier_name TEXT DEFAULT '',
            verifier_version TEXT DEFAULT '',
            verifier_config_hash TEXT DEFAULT '',
            producer_identity TEXT DEFAULT '',
            produced_at REAL NOT NULL,
            payload_hash TEXT DEFAULT '',
            invalidation_reason TEXT DEFAULT '',
            original_evidence_ref TEXT DEFAULT '',
            workspace_id INTEGER
        )
        """
    )
    # 5. task_gate_decisions
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_gate_decisions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            decision_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            contract_hash TEXT NOT NULL,
            gate_snapshot_s0 TEXT DEFAULT '',
            gate_snapshot_s1 TEXT DEFAULT '',
            requested_transition TEXT DEFAULT '',
            decision TEXT NOT NULL,
            reason TEXT DEFAULT '',
            clause_decisions TEXT DEFAULT '',
            verifier_triples TEXT DEFAULT '',
            resolved_stage_toggle_set TEXT DEFAULT '',
            independence_policy_value TEXT DEFAULT '',
            independence_waiver_marker TEXT DEFAULT '',
            event_type TEXT NOT NULL DEFAULT 'gate_decision',
            decision_time REAL NOT NULL,
            workspace_id INTEGER
        )
        """
    )
    # 6. verifier_registry
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS verifier_registry (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            version TEXT NOT NULL,
            config_hash TEXT NOT NULL,
            trust_status TEXT NOT NULL DEFAULT 'trusted',
            registration_time REAL NOT NULL,
            registered_by TEXT DEFAULT '',
            description TEXT DEFAULT '',
            UNIQUE(name, version, config_hash)
        )
        """
    )
    # 7. verifier_revocation_records
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS verifier_revocation_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            verifier_name TEXT NOT NULL,
            verifier_version TEXT NOT NULL,
            verifier_config_hash TEXT NOT NULL,
            revocation_reason TEXT NOT NULL,
            initiating_actor_identity TEXT DEFAULT '',
            revocation_time REAL NOT NULL,
            UNIQUE(verifier_name, verifier_version, verifier_config_hash)
        )
        """
    )
    # 8. evidence_retention_config
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS evidence_retention_config (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scope TEXT NOT NULL DEFAULT 'global',
            workspace_id INTEGER,
            retention_window_days INTEGER NOT NULL DEFAULT 365,
            archive_location TEXT DEFAULT '',
            archive_format TEXT DEFAULT 'jsonl',
            auto_archive INTEGER NOT NULL DEFAULT 0,
            created_at REAL NOT NULL,
            updated_at REAL NOT NULL,
            UNIQUE(scope, workspace_id)
        )
        """
    )

    # P1 索引（幂等）
    _p1_indexes = [
        "CREATE INDEX IF NOT EXISTS idx_contract_revisions_contract ON task_contract_revisions(contract_id, revision)",
        "CREATE INDEX IF NOT EXISTS idx_contract_revisions_task ON task_contract_revisions(task_id)",
        "CREATE INDEX IF NOT EXISTS idx_contract_revisions_hash ON task_contract_revisions(contract_hash)",
        "CREATE INDEX IF NOT EXISTS idx_role_view_events_task ON task_role_view_events(task_id)",
        "CREATE INDEX IF NOT EXISTS idx_role_view_events_contract ON task_role_view_events(contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_role_view_events_type ON task_role_view_events(event_type)",
        "CREATE INDEX IF NOT EXISTS idx_role_view_events_verdict ON task_role_view_events(referenced_verdict_id)",
        "CREATE INDEX IF NOT EXISTS idx_verdict_events_task ON task_verdict_events(task_id)",
        "CREATE INDEX IF NOT EXISTS idx_verdict_events_contract ON task_verdict_events(contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_verdict_events_phase ON task_verdict_events(phase)",
        "CREATE INDEX IF NOT EXISTS idx_verdict_events_amendment ON task_verdict_events(amendment_ref) WHERE amendment_ref != ''",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_task ON task_evidence_events(task_id)",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_contract ON task_evidence_events(contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_type ON task_evidence_events(evidence_type)",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_event_type ON task_evidence_events(event_type)",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_verifier ON task_evidence_events(verifier_name, verifier_version)",
        "CREATE INDEX IF NOT EXISTS idx_evidence_events_original ON task_evidence_events(original_evidence_ref) WHERE original_evidence_ref != ''",
        "CREATE INDEX IF NOT EXISTS idx_gate_decisions_task ON task_gate_decisions(task_id)",
        "CREATE INDEX IF NOT EXISTS idx_gate_decisions_contract ON task_gate_decisions(contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_gate_decisions_decision ON task_gate_decisions(decision)",
        "CREATE INDEX IF NOT EXISTS idx_gate_decisions_transition ON task_gate_decisions(requested_transition)",
        "CREATE INDEX IF NOT EXISTS idx_gate_decisions_event_type ON task_gate_decisions(event_type)",
        "CREATE INDEX IF NOT EXISTS idx_verifier_registry_triple ON verifier_registry(name, version, config_hash)",
        "CREATE INDEX IF NOT EXISTS idx_verifier_registry_status ON verifier_registry(trust_status)",
        "CREATE INDEX IF NOT EXISTS idx_verifier_revocation_triple ON verifier_revocation_records(verifier_name, verifier_version, verifier_config_hash)",
        "CREATE INDEX IF NOT EXISTS idx_verifier_revocation_time ON verifier_revocation_records(revocation_time)",
    ]
    for sql in _p1_indexes:
        try:
            conn.execute(sql)
        except sqlite3.OperationalError:
            pass

    # 插入默认全局保留窗口配置（如果不存在）
    now = time.time()
    try:
        conn.execute(
            """
            INSERT OR IGNORE INTO evidence_retention_config
                (scope, workspace_id, retention_window_days, archive_location,
                 archive_format, auto_archive, created_at, updated_at)
            VALUES ('global', NULL, 365, '', 'jsonl', 0, ?, ?)
            """,
            (now, now),
        )
    except sqlite3.OperationalError:
        pass

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v43_to_v44(conn: sqlite3.Connection):
    """v43 -> v44: P2 artifact/interface 依赖与环检测 schema

    新增 5 张表（task_dependencies/artifact_identities/interface_identities/
    interface_provider_selections/dependency_edges）+ 索引，覆盖
    Requirements 9.1-9.9, 13.7, 13.10。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v43 库。

    表语义：
    - task_dependencies：四类依赖声明（requires_existing/requires_artifact/
      provides_interface/requires_interface），is_informational=true 不阻断（Req 9.8）。
    - artifact_identities：provider 产出的 artifact identity/hash/freshness（Req 9.3）。
    - interface_identities：interface identity/version/hash（Req 9.4-9.5）。
    - interface_provider_selections：多 provider 匹配时显式选择（Req 9.9）。
    - dependency_edges：硬依赖图边（provider→consumer），环检测输入（Req 9.6）。
    """
    # 1. task_dependencies
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_dependencies (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            dependency_type TEXT NOT NULL,
            target_ref TEXT NOT NULL,
            target_task_id TEXT DEFAULT '',
            is_informational INTEGER NOT NULL DEFAULT 0,
            declared_at REAL NOT NULL,
            UNIQUE(workspace_id, task_id, contract_id, contract_revision, dependency_type, target_ref)
        )
        """
    )
    # 2. artifact_identities
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS artifact_identities (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            artifact_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            artifact_type TEXT NOT NULL,
            artifact_ref TEXT NOT NULL,
            artifact_hash TEXT DEFAULT '',
            freshness_status TEXT NOT NULL DEFAULT 'producing',
            produced_at REAL,
            workspace_snapshot_id TEXT DEFAULT '',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
        """
    )
    # 3. interface_identities
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS interface_identities (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            interface_id TEXT NOT NULL UNIQUE,
            interface_name TEXT NOT NULL,
            version TEXT NOT NULL,
            interface_hash TEXT DEFAULT '',
            provider_task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            published_at REAL NOT NULL,
            UNIQUE(workspace_id, interface_name, version)
        )
        """
    )
    # 4. interface_provider_selections
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS interface_provider_selections (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            consumer_task_id TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            interface_name TEXT NOT NULL,
            selected_provider_task_id TEXT NOT NULL,
            selected_at REAL NOT NULL,
            UNIQUE(workspace_id, consumer_task_id, contract_id, contract_revision, interface_name)
        )
        """
    )
    # 5. dependency_edges
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS dependency_edges (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            provider_task_id TEXT NOT NULL,
            consumer_task_id TEXT NOT NULL,
            edge_type TEXT NOT NULL,
            source_type TEXT NOT NULL,
            contract_id TEXT NOT NULL,
            contract_revision INTEGER NOT NULL,
            is_hard INTEGER NOT NULL DEFAULT 1,
            created_at REAL NOT NULL,
            UNIQUE(workspace_id, provider_task_id, consumer_task_id, contract_id, contract_revision, source_type)
        )
        """
    )

    # P2 索引（幂等）
    _p2_indexes = [
        "CREATE INDEX IF NOT EXISTS idx_task_dependencies_task ON task_dependencies(workspace_id, task_id)",
        "CREATE INDEX IF NOT EXISTS idx_task_dependencies_contract ON task_dependencies(workspace_id, contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_task_dependencies_type ON task_dependencies(workspace_id, dependency_type)",
        "CREATE INDEX IF NOT EXISTS idx_task_dependencies_target ON task_dependencies(workspace_id, target_ref)",
        "CREATE INDEX IF NOT EXISTS idx_artifact_identities_task ON artifact_identities(workspace_id, task_id)",
        "CREATE INDEX IF NOT EXISTS idx_artifact_identities_contract ON artifact_identities(workspace_id, contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_artifact_identities_freshness ON artifact_identities(workspace_id, freshness_status)",
        "CREATE INDEX IF NOT EXISTS idx_interface_identities_name ON interface_identities(workspace_id, interface_name)",
        "CREATE INDEX IF NOT EXISTS idx_interface_identities_provider ON interface_identities(workspace_id, provider_task_id)",
        "CREATE INDEX IF NOT EXISTS idx_interface_identities_contract ON interface_identities(workspace_id, contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_interface_provider_selections_consumer ON interface_provider_selections(workspace_id, consumer_task_id)",
        "CREATE INDEX IF NOT EXISTS idx_interface_provider_selections_interface ON interface_provider_selections(workspace_id, interface_name)",
        "CREATE INDEX IF NOT EXISTS idx_dependency_edges_provider ON dependency_edges(workspace_id, provider_task_id)",
        "CREATE INDEX IF NOT EXISTS idx_dependency_edges_consumer ON dependency_edges(workspace_id, consumer_task_id)",
        "CREATE INDEX IF NOT EXISTS idx_dependency_edges_contract ON dependency_edges(workspace_id, contract_id, contract_revision)",
        "CREATE INDEX IF NOT EXISTS idx_dependency_edges_hard ON dependency_edges(workspace_id, is_hard) WHERE is_hard = 1",
    ]
    for sql in _p2_indexes:
        try:
            conn.execute(sql)
        except sqlite3.OperationalError:
            pass

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v44_to_v45(conn: sqlite3.Connection):
    """v44 -> v45: P3 Identity/attestation schema

    新增 3 张表（action_identities/attestation_records/
    attestation_revocation_records）+ 12 索引，覆盖
    Requirements 10.1-10.18, 13.10。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v44 库。

    表语义：
    - action_identities：每个 contract/view/verdict/evidence/gate/state_transition
      action 的 Identity 记录（agent_id/session_id/model_id/role），Req 10.1-10.4。
    - attestation_records：Daemon 签发的 Attestation，绑定 action_id、Peer_Identity、
      View_Manifest hash、Contract_Hash 与有效期窗口（valid_from/valid_until），
      Req 10.8-10.9, 14.13。issuer 必须为 daemon。
    - attestation_revocation_records：Attestation issuer 或签名密钥撤销的不可变只追加
      记录，Revocation_Mode 必填（compromised/rotated，无默认值），Req 10.10-10.17。
      撤销导致的 invalid 由查询时派生：
      - compromised：忽略 issued_at，该 issuer/key 签发的全部记录判为 invalid；
      - rotated：仅 issued_at > revoked_at 的记录判为 invalid。
    """
    # 1. action_identities（Req 10.1-10.4）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS action_identities (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            action_id TEXT NOT NULL UNIQUE,
            action_type TEXT NOT NULL,
            task_id TEXT NOT NULL,
            contract_id TEXT DEFAULT '',
            contract_revision INTEGER DEFAULT 0,
            agent_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            model_id TEXT NOT NULL,
            role TEXT NOT NULL,
            recorded_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
        """
    )
    # 2. attestation_records（Req 10.8-10.9, 14.13）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS attestation_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            attestation_id TEXT NOT NULL UNIQUE,
            action_id TEXT NOT NULL,
            issuer TEXT NOT NULL,
            signing_key_id TEXT NOT NULL,
            peer_identity TEXT NOT NULL,
            bound_verdict_id TEXT DEFAULT '',
            bound_evidence_id TEXT DEFAULT '',
            view_manifest_hash TEXT DEFAULT '',
            contract_hash TEXT NOT NULL,
            issued_at REAL NOT NULL,
            valid_from REAL NOT NULL,
            valid_until REAL NOT NULL,
            signature TEXT NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            FOREIGN KEY (action_id) REFERENCES action_identities(action_id)
        )
        """
    )
    # 3. attestation_revocation_records（Req 10.10-10.17）
    #    Revocation_Mode 必填（无默认值），CHECK 约束限制为 compromised/rotated。
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS attestation_revocation_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            revocation_id TEXT NOT NULL UNIQUE,
            issuer TEXT NOT NULL,
            signing_key_id TEXT NOT NULL,
            revocation_mode TEXT NOT NULL,
            revocation_reason TEXT NOT NULL,
            initiating_actor TEXT NOT NULL,
            revoked_at REAL NOT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id),
            CHECK (revocation_mode IN ('compromised', 'rotated'))
        )
        """
    )

    # P3 索引（幂等）
    _p3_indexes = [
        "CREATE INDEX IF NOT EXISTS idx_action_identities_task ON action_identities(workspace_id, task_id)",
        "CREATE INDEX IF NOT EXISTS idx_action_identities_session ON action_identities(workspace_id, session_id)",
        "CREATE INDEX IF NOT EXISTS idx_action_identities_agent ON action_identities(workspace_id, agent_id)",
        "CREATE INDEX IF NOT EXISTS idx_action_identities_role ON action_identities(workspace_id, role)",
        "CREATE INDEX IF NOT EXISTS idx_action_identities_action_type ON action_identities(workspace_id, action_type)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_records_action ON attestation_records(workspace_id, action_id)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_records_issuer ON attestation_records(workspace_id, issuer)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_records_signing_key ON attestation_records(workspace_id, signing_key_id)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_records_issued_at ON attestation_records(workspace_id, issued_at)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_revocation_issuer ON attestation_revocation_records(workspace_id, issuer)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_revocation_signing_key ON attestation_revocation_records(workspace_id, signing_key_id)",
        "CREATE INDEX IF NOT EXISTS idx_attestation_revocation_mode ON attestation_revocation_records(workspace_id, revocation_mode)",
    ]
    for sql in _p3_indexes:
        try:
            conn.execute(sql)
        except sqlite3.OperationalError:
            pass

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v45_to_v46(conn: sqlite3.Connection):
    """v45 -> v46: P4 assignment/安全 lease schema

    新增 3 张表（task_assignments/task_leases/task_lease_events）+ 部分唯一索引，
    覆盖 Requirements 11.1-11.13, 13.4-13.10, 14.6, 14.11-14.12, 14.30-14.32。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v45 库。

    表语义：
    - task_assignments：task+role+holder Identity 绑定（Req 11.1），不把
      workspace active_task_id 当作 assignment authority（Req 11.1, 13.4）。
    - task_leases：当前与历史 Lease。只存 token hash（sha256），永不存 raw token
      （Req 11.2）；acquired/expires/renewed/released 一律由权威时钟写入（Req 14.11），
      客户端时间戳只作参考元数据（Req 14.12）；fencing counter 单调递增（Req 11.3）；
      partial UNIQUE 索引（WHERE status='active'）保证同 task+role 只有一个当前 lease。
    - task_lease_events：append-only 审计事件（acquire/renew/release），raw token
      永不落库（Req 11.6, 11.12）。
    """
    # 1. task_assignments（Req 11.1）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_assignments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            assignment_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            role TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            model_id TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            created_at REAL NOT NULL,
            revoked_at REAL DEFAULT NULL,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
        """
    )
    # 2. task_leases（Req 11.2-11.9）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_leases (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            lease_id TEXT NOT NULL UNIQUE,
            task_id TEXT NOT NULL,
            role TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            model_id TEXT NOT NULL,
            token_hash TEXT NOT NULL,
            fencing_counter INTEGER NOT NULL,
            acquired_at REAL NOT NULL,
            expires_at REAL NOT NULL,
            renewed_at REAL DEFAULT NULL,
            released_at REAL DEFAULT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
        """
    )
    # 3. task_lease_events（Req 11.6, 11.12）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_lease_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            event_id TEXT NOT NULL UNIQUE,
            lease_id TEXT NOT NULL,
            task_id TEXT NOT NULL,
            role TEXT NOT NULL,
            event_type TEXT NOT NULL,
            fencing_counter INTEGER NOT NULL,
            event_at REAL NOT NULL,
            actor_agent_id TEXT NOT NULL,
            actor_session_id TEXT NOT NULL,
            actor_model_id TEXT NOT NULL,
            detail TEXT DEFAULT '',
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id)
        )
        """
    )

    # P4 索引：同 task+role 只有一个当前 lease（Req 11.2）
    _p4_indexes = [
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_task_leases_active_unique "
        "ON task_leases(workspace_id, task_id, role) WHERE status = 'active'",
        "CREATE INDEX IF NOT EXISTS idx_task_assignments_task ON task_assignments(workspace_id, task_id, role)",
        "CREATE INDEX IF NOT EXISTS idx_task_leases_task ON task_leases(workspace_id, task_id, role)",
        "CREATE INDEX IF NOT EXISTS idx_task_lease_events_lease ON task_lease_events(workspace_id, lease_id)",
        "CREATE INDEX IF NOT EXISTS idx_task_lease_events_task ON task_lease_events(workspace_id, task_id, role)",
    ]
    for sql in _p4_indexes:
        try:
            conn.execute(sql)
        except sqlite3.OperationalError:
            pass

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v46_to_v47(conn: sqlite3.Connection):
    """v46 -> v47: Windows daemon 协同 TaskCollabStore 权威表

    新增 2 张表（task_events / agent_registrations）+ 索引，供 Rust daemon
    TaskCollabStore 直接复用 Call Warden 权威 schema，不再由 Rust 内嵌 DDL 旁路建表。

    幂等性：CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS 自动跳过已存在对象。
    全新数据库已通过 SCHEMA_SQL 创建，本迁移只补齐既有 v46 库。

    表语义：
    - task_events：任务状态事件流表（协同事件追溯与状态变迁 log），
      claim/report/handoff 的所有权校验以 task_events 中最新 in_progress 记录为准。
    - agent_registrations：多 LLM Agent 协同注册表（agent 名称/能力/心跳）。
    """
    # 1. task_events（任务状态事件流表）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS task_events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT,
            task_id TEXT NOT NULL,
            workspace_id TEXT DEFAULT '',
            from_status TEXT NOT NULL,
            to_status TEXT NOT NULL,
            reason_code TEXT DEFAULT '',
            reason TEXT DEFAULT '',
            actor_identity TEXT NOT NULL,
            agent_session_id TEXT DEFAULT '',
            role TEXT DEFAULT '',
            contract_hash TEXT DEFAULT '',
            snapshot_id TEXT DEFAULT '',
            monotonic_seq INTEGER NOT NULL,
            authoritative_timestamp REAL NOT NULL,
            evidence_path TEXT DEFAULT '',
            evidence_hash TEXT DEFAULT ''
        )
        """
    )
    # 2. agent_registrations（Agent 协同注册表）
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS agent_registrations (
            agent_id TEXT PRIMARY KEY,
            agent_name TEXT NOT NULL,
            owner_key TEXT NOT NULL,
            capabilities TEXT DEFAULT '[]',
            registered_at REAL NOT NULL,
            last_heartbeat REAL NOT NULL,
            status TEXT DEFAULT 'active'
        )
        """
    )
    # 3. 索引
    _v47_indexes = [
        "CREATE INDEX IF NOT EXISTS idx_task_events_task ON task_events(task_id)",
    ]
    for sql in _v47_indexes:
        try:
            conn.execute(sql)
        except sqlite3.OperationalError:
            pass

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v47_to_v48(conn: sqlite3.Connection):
    """v47 -> v48: guardrail_findings 增加 workspace_id 归属列（W2.3 P1-1）

    背景：query.issues 的 guardrail 子查询按 file_path + symbol_hash 匹配，
    表无 workspace_id 列，共享单库多 workspace 下同路径同内容的符号会命中
    彼此的 finding（跨 workspace 数据泄露，复审 P1-1）。

    迁移步骤：
    1. guardrail_findings 增加 workspace_id INTEGER NOT NULL DEFAULT 0 列（幂等）。
    2. 新增 idx_guardrail_findings_workspace / idx_guardrail_findings_ws_file 索引。
    3. 旧数据无法安全归属（无法确定原始 workspace）：**禁止静默归入当前 workspace**。
       将 workspace_id=0 且 status='open' 的旧行置为 status='orphaned'，查询层
       fail-closed（不返回 orphan 行），直到用户显式迁移或清理。
    4. 全新数据库已通过 SCHEMA_SQL 创建 workspace_id 列与索引，本迁移只补齐既有 v47 库。

    幂等性：PRAGMA table_info 检测列、CREATE INDEX IF NOT EXISTS 保证可重复执行。
    防御性：guardrail_findings 表不存在时跳过（兼容合成测试库）。
    """
    from .schema import GUARDRAIL_STATUS_ORPHANED

    # 检查表是否存在（防御性：极简库可能没有此表）
    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='guardrail_findings'"
    )
    if not cur.fetchone():
        return

    # 幂等：检测 workspace_id 列是否已存在
    cur = conn.execute("PRAGMA table_info(guardrail_findings)")
    cols = {row[1] for row in cur.fetchall()}
    if "workspace_id" not in cols:
        conn.execute(
            "ALTER TABLE guardrail_findings ADD COLUMN workspace_id INTEGER NOT NULL DEFAULT 0"
        )

    # 索引（幂等）
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_workspace "
        "ON guardrail_findings(workspace_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_ws_file "
        "ON guardrail_findings(workspace_id, file_path, symbol_hash)"
    )

    # 旧数据 fail-closed：workspace_id=0 且 status='open' 的旧行置为 orphaned。
    # 明确不将旧数据归入当前 workspace（无可靠归属依据），也不删除数据（可审计）。
    conn.execute(
        f"UPDATE guardrail_findings SET status = '{GUARDRAIL_STATUS_ORPHANED}' "
        "WHERE workspace_id = 0 AND status = 'open'"  # nosec B608 - SQL 片段仅由代码内常量构成，值全部参数化
    )

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v48_to_v49(conn: sqlite3.Connection):
    """v48 -> v49: 修复陈旧二进制抢先打标 v48 导致缺列库无法自愈（复审 P0-1）

    背景：v48 版本号被陈旧 .pyd（内嵌 schema 无 workspace_id 列）抢先写入
    schema_version，且 Rust storage `initialize_or_migrate` 在
    current_version==expected_version 时只校验表名不校验列，主库永久停留
    "v48 无列"状态，guardrail 隔离实际未生效。

    迁移步骤：
    1. 幂等补齐 guardrail_findings.workspace_id 列（若缺失）。
    2. 补齐 idx_guardrail_findings_workspace / _ws_file 索引（幂等）。
    3. workspace_id=0 且 status='open' 的旧行置为 orphaned（fail-closed）。

    与 _migrate_v47_to_v48 功能等价，但作为独立版本号迁移存在，确保任何
    已被陈旧二进制打标为 v48 的库在升级到 v49 时强制走本路径补齐列。
    全新数据库已通过 SCHEMA_SQL 创建 workspace_id 列与索引，本迁移只补齐
    既有 v48 库。幂等：PRAGMA table_info + CREATE INDEX IF NOT EXISTS。
    """
    from .schema import GUARDRAIL_STATUS_ORPHANED

    cur = conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' AND name='guardrail_findings'"
    )
    if not cur.fetchone():
        return

    cur = conn.execute("PRAGMA table_info(guardrail_findings)")
    cols = {row[1] for row in cur.fetchall()}
    if "workspace_id" not in cols:
        conn.execute(
            "ALTER TABLE guardrail_findings ADD COLUMN workspace_id INTEGER NOT NULL DEFAULT 0"
        )

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_workspace "
        "ON guardrail_findings(workspace_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_ws_file "
        "ON guardrail_findings(workspace_id, file_path, symbol_hash)"
    )
    conn.execute(
        f"UPDATE guardrail_findings SET status = '{GUARDRAIL_STATUS_ORPHANED}' "
        "WHERE workspace_id = 0 AND status = 'open'"  # nosec B608 - SQL 片段仅由代码内常量构成，值全部参数化
    )

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v49_to_v50(conn: sqlite3.Connection):
    """v49 -> v50: Agent Identity + Role Contract（agent-task-contract-design.md §4.1/4.2）

    背景：v50 为 Agent 协同控制面（A2/A3）引入
    1. agent_registrations 扩展 Agent Identity 最小字段（agent_instance_id /
       client_id / provider / model_id / model_mode / system_fingerprint /
       runtime_hash / session_id / role），用于独立性门禁与 provenance 审计。
    2. 新增 role_contracts 冻结合同表（skill/prompt hash、allowed/forbidden
       paths、handoff_to、independence），合同变更按 revision + is_current 审计。

    幂等：PRAGMA table_info + CREATE TABLE IF NOT EXISTS + CREATE INDEX IF NOT EXISTS。
    全新数据库已通过 SCHEMA_SQL 建齐，本迁移只补齐既有 v49 库。
    """
    # 1. agent_registrations 幂等补齐 identity 列（PRAGMA table_info 探测）
    cur = conn.execute("PRAGMA table_info(agent_registrations)")
    cols = {row[1] for row in cur.fetchall()}
    for column in (
        "agent_instance_id", "client_id", "provider", "model_id", "model_mode",
        "system_fingerprint", "runtime_hash", "session_id", "role",
    ):
        if column not in cols:
            conn.execute(f"ALTER TABLE agent_registrations ADD COLUMN {column} TEXT DEFAULT ''")

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_agent_registrations_instance "
        "ON agent_registrations(agent_instance_id, role, status)"
    )

    # 2. role_contracts 冻结合同表（幂等建表 + 索引）
    conn.execute(
        "CREATE TABLE IF NOT EXISTS role_contracts ("
        "  contract_id TEXT PRIMARY KEY,"
        "  task_id TEXT NOT NULL,"
        "  step_id TEXT DEFAULT '',"
        "  role TEXT NOT NULL,"
        "  skill_id TEXT DEFAULT '',"
        "  skill_version TEXT DEFAULT '',"
        "  prompt_template_id TEXT DEFAULT '',"
        "  prompt_hash TEXT DEFAULT '',"
        "  allowed_paths TEXT DEFAULT '[]',"
        "  forbidden_paths TEXT DEFAULT '[]',"
        "  commands TEXT DEFAULT '[]',"
        "  acceptance_checks TEXT DEFAULT '[]',"
        "  required_evidence TEXT DEFAULT '[]',"
        "  handoff_to TEXT DEFAULT '',"
        "  independence TEXT DEFAULT '{}',"
        "  revision INTEGER DEFAULT 1,"
        "  is_current INTEGER DEFAULT 1,"
        "  created_at REAL NOT NULL,"
        "  created_by TEXT DEFAULT ''"
        ")"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_role_contracts_task "
        "ON role_contracts(task_id, role, is_current)"
    )

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v50_to_v51(conn: sqlite3.Connection):
    """v50 -> v51：为 workspace 固化 runtime deployment 策略。

    ``self_bootstrap`` 仅用于 CallWarden 自举工作区；普通工作区保持
    ``standard``，不会因为 daemon/RPC 文件变更而强制重启部署。
    迁移幂等，旧工作区默认 standard，避免把外部项目误判为自举项目。
    """
    cur = conn.execute("PRAGMA table_info(workspaces)")
    cols = {row[1] for row in cur.fetchall()}
    if "runtime_policy" not in cols:
        conn.execute(
            "ALTER TABLE workspaces ADD COLUMN runtime_policy TEXT NOT NULL DEFAULT 'standard'"
        )
    conn.execute(
        "UPDATE workspaces SET runtime_policy = 'standard' "
        "WHERE runtime_policy IS NULL OR runtime_policy NOT IN ('standard', 'self_bootstrap')"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_workspaces_runtime_policy "
        "ON workspaces(runtime_policy)"
    )


def _migrate_v51_to_v52(conn: sqlite3.Connection):
    """v51 -> v52: Task-domain operation store（cw-role-handoff-task-loop.md §8.1.3/§8.1.4）

    背景：v52 为 v1 task-domain mutation 的权威 operation/dedup ledger 引入
    1. canonicalization_rule_sets / canonicalization_rule_revocations 规则 registry
       （workspace capture、Role Contract 与 operation params 共用，append-only）。
    2. task_operation_ledger 权威账本（key=(workspace_instance_id, method, request_id)）。
    3. ('operation_params', 'operation-params-c14n/v1') 初始 rule row（1D1 独占追加，
       原子校验其拥有的 row；hash 失配即 fail closed，禁止静默改写或重解释）。

    幂等：CREATE TABLE IF NOT EXISTS + SELECT 探测 + INSERT OR IGNORE 语义。
    全新数据库已通过 SCHEMA_SQL 建表，本迁移只补齐既有 v51 库并播种 operation_params
    初始 rule row（Rust migrate_connection 负责 task-DB 侧的同样播种）。
    """
    # 1. 规则 registry + 撤销表（§8.1.3，幂等建表）
    conn.execute(
        "CREATE TABLE IF NOT EXISTS canonicalization_rule_sets ("
        "  rule_set_id TEXT PRIMARY KEY,"
        "  domain TEXT NOT NULL CHECK(domain IN ('workspace_capture', 'role_contract', 'operation_params')),"
        "  canonicalization_version TEXT NOT NULL,"
        "  rules_payload_json TEXT NOT NULL,"
        "  rules_c14n_version TEXT NOT NULL,"
        "  rules_hash TEXT NOT NULL,"
        "  created_by TEXT NOT NULL,"
        "  authoritative_created_at TEXT NOT NULL,"
        "  UNIQUE(domain, canonicalization_version),"
        "  UNIQUE(domain, rules_hash)"
        ")"
    )
    conn.execute(
        "CREATE TABLE IF NOT EXISTS canonicalization_rule_revocations ("
        "  revocation_id TEXT PRIMARY KEY,"
        "  rule_set_id TEXT NOT NULL UNIQUE REFERENCES canonicalization_rule_sets(rule_set_id),"
        "  reason TEXT NOT NULL,"
        "  revoked_by TEXT NOT NULL,"
        "  authoritative_revoked_at TEXT NOT NULL"
        ")"
    )

    # 2. task_operation_ledger 权威账本（§8.1.4，幂等建表）
    conn.execute(
        "CREATE TABLE IF NOT EXISTS task_operation_ledger ("
        "  workspace_instance_id TEXT NOT NULL,"
        "  method TEXT NOT NULL,"
        "  request_id TEXT NOT NULL,"
        "  params_canonicalization_version TEXT NOT NULL,"
        "  params_canonicalization_rules_hash TEXT NOT NULL,"
        "  canonical_params_hash TEXT NOT NULL,"
        "  workspace_id INTEGER NULL REFERENCES workspaces(id),"
        "  task_id TEXT NULL REFERENCES tasks(id),"
        "  role_contract_revision_id TEXT NULL,"
        "  role_contract_hash TEXT NULL,"
        "  role_contract_canonicalization_version TEXT NULL,"
        "  role_contract_canonicalization_rules_hash TEXT NULL,"
        "  response_or_error_json TEXT NOT NULL,"
        "  authoritative_created_at TEXT NOT NULL,"
        "  PRIMARY KEY(workspace_instance_id, method, request_id)"
        ")"
    )

    # 3. operation_params 初始 rule row（1D1 独占追加；原子校验，hash 失配 fail closed）
    #    payload 与 hash 由 _gen_rules_seed.py 冻结生成，Rust operation_store 常量必须一致。
    rules_payload = (
        '{"canonicalization_version":"operation-params-c14n/v1",'
        '"description":"Task-domain operation payload canonicalization for task_operation_ledger dedup",'
        '"excluded_keys":["request_id","workspace_instance_id"],'
        '"hash_algorithm":"sha256","hash_prefix":"sha256:",'
        '"key_ordering":"unicode_code_point","normalization":"unicode_nfc",'
        '"serialization":"rfc8785_json_canonicalization_scheme"}'
    )
    rules_hash = "sha256:8b7a902fd1463c8a79a6b687161b6be471ad62877d4920f4e874e11bbb2e495c"

    cur = conn.execute(
        "SELECT rules_payload_json, rules_hash FROM canonicalization_rule_sets "
        "WHERE domain = 'operation_params' AND canonicalization_version = 'operation-params-c14n/v1'"
    )
    row = cur.fetchone()
    if row is None:
        import datetime as _datetime

        conn.execute(
            "INSERT INTO canonicalization_rule_sets "
            "(rule_set_id, domain, canonicalization_version, rules_payload_json, "
            " rules_c14n_version, rules_hash, created_by, authoritative_created_at) "
            "VALUES (?, 'operation_params', 'operation-params-c14n/v1', ?, 'rules-c14n/v1', ?, "
            " 'migration-v51-to-v52', ?)",
            (
                "operation-params-c14n/v1",
                rules_payload,
                rules_hash,
                _datetime.datetime.now(_datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ"),
            ),
        )
    else:
        # 已存在必须 payload 与 hash 完全一致；任何差异都 fail closed，禁止改写或重解释。
        if row[0] != rules_payload or row[1] != rules_hash:
            raise RuntimeError(
                "operation-params-c14n/v1 rule row mismatch "
                "(payload=%s hash=%s expected_payload=%s expected_hash=%s)"
                % (row[0][:120], row[1], rules_payload[:120], rules_hash)
            )

    try:
        conn.execute("ANALYZE")
    except sqlite3.OperationalError:
        pass


def _migrate_v52_to_v53(conn: sqlite3.Connection):
    """v52 -> v53: Task workspace authority binding（cw-role-handoff-task-loop.md §8.1.1，1A）

    新增 workspace_authority_captures（append-only 权威 capture）与
    task_workspace_bindings（不可变 task→workspace 归属）两表。
    幂等：DDL 取自 canonical SCHEMA_TABLES_SQL（单一真相源），CREATE IF NOT EXISTS。
    """
    ensure_canonical_tables(
        conn, "workspace_authority_captures", "task_workspace_bindings"
    )


def _migrate_v53_to_v54(conn: sqlite3.Connection):
    """v53 -> v54: task_loop 公共能力 promotion 权威账本（§4.3 / §8.1.5，1D3B）。

    新增 task_loop_capability_promotion_events（append-only）+ workspace/request 索引。
    """
    ensure_canonical_tables(conn, "task_loop_capability_promotion_events")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_promotion_events_workspace "
        "ON task_loop_capability_promotion_events(workspace_id, request_id)"
    )


def _migrate_v54_to_v55(conn: sqlite3.Connection):
    """v54 -> v55: Role Contract lineage/c14n（§8.1.2，1B）。

    新增 role_contract_lineages（(task, workspace, role) 稳定身份）与
    role_contract_revisions（不可变 revision）。
    """
    ensure_canonical_tables(conn, "role_contract_lineages", "role_contract_revisions")


def _migrate_v55_to_v56(conn: sqlite3.Connection):
    """v55 -> v56: step→Role Contract binding（§8.1.4，1C）。

    新增 task_step_role_contract_bindings（唯一 step→Role Contract 真相源）
    与 current/revision 反查索引。
    """
    ensure_canonical_tables(conn, "task_step_role_contract_bindings")
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_step_binding_current "
        "ON task_step_role_contract_bindings("
        "workspace_id, task_id, step_id, binding_revision DESC)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_step_binding_revision_id "
        "ON task_step_role_contract_bindings(role_contract_revision_id)"
    )


def _migrate_v56_to_v57(conn: sqlite3.Connection):
    """v56 -> v57: Verdict/Gate schema 与 legacy fail-closed（§4.2/§8.1，1E）。

    新增 verdict_normalization_rules / verdict_normalization_rule_revocations 两表，
    并为 task_contract_revisions / task_verdict_events / task_gate_decisions 幂等补齐
    Role Contract 绑定 provenance 与 normalization 列（表缺失时跳过）。
    """
    ensure_canonical_tables(
        conn,
        "verdict_normalization_rules",
        "verdict_normalization_rule_revocations",
    )
    _ensure_task_contract_v57_columns(conn)


def _migrate_v57_to_v58(conn: sqlite3.Connection):
    """v57 -> v58: 补 v53-v57 表/列定义漂移（commit 030fd8c 未递增版本号）。

    v57 发布后 canonical SCHEMA_SQL 补入 11 张 v52-v57 表与 20 个新列但未 bump
    版本号，v57 库因此 checksum 失配且缺表。本迁移按版本顺序重放 v52-v57 的
    幂等补建逻辑（表 + 索引 + 列），让 v57 库无损推进到 v58（历史行不动）。
    """
    _migrate_v51_to_v52(conn)
    _migrate_v52_to_v53(conn)
    _migrate_v53_to_v54(conn)
    _migrate_v54_to_v55(conn)
    _migrate_v55_to_v56(conn)
    _migrate_v56_to_v57(conn)


def _migrate_v58_to_v59(conn: sqlite3.Connection):
    """v58 -> v59: task.supersede 治理权威 schema（T-1787277487109-758e56d0，P0-H）

    将 task_supersede_relations / task_supersede_events 纳入 checksummed canonical
    schema 并补齐 authority/durability/provenance 列：

    既有库（基础任务 T-1787203926824-9f873bfc-sub-1 已由 Rust ensure_supersede_schema
    建出 5 列基础表，且权威库已有 OLD→NEW/OLD→C 验收行）：
      - 表已存在 → PRAGMA table_info 探测缺失列，ALTER TABLE ADD COLUMN 逐个无损
        补齐（默认值写死，不动历史行）；绝不以 runtime DDL 掩盖迁移。
      - 表不存在 → CREATE TABLE IF NOT EXISTS 幂等建全量 v59 表（SCHEMA_SQL 同构）。
    随后 CREATE INDEX IF NOT EXISTS 补 workspace/supersedence 索引，并做列级
    校验（fail-closed：缺列或缺索引直接抛错，由迁移框架回滚）。

    幂等：全部 CREATE IF NOT EXISTS / 探测后 ALTER，可重复执行。
    """
    _SUPERSEDE_RELATION_COLUMNS = [
        # (name, ddl) —— 既有 5 列（superseded_task_id/superseding_task_id/reason/
        # actor/created_at）由基础任务 DDL 保证，这里只补 v59 新增列。
        ("workspace_id", "INTEGER NOT NULL DEFAULT 0"),
        ("supersedence_id", "TEXT NOT NULL DEFAULT ''"),
        ("reason_code", "TEXT NOT NULL DEFAULT 'governance_supersede'"),
        ("actor_agent_id", "TEXT NOT NULL DEFAULT ''"),
        ("actor_session_id", "TEXT NOT NULL DEFAULT ''"),
        ("actor_model_id", "TEXT NOT NULL DEFAULT ''"),
        ("actor_role", "TEXT NOT NULL DEFAULT ''"),
        ("request_id", "TEXT NOT NULL DEFAULT ''"),
        ("lease_id", "TEXT NOT NULL DEFAULT ''"),
        ("fencing_counter", "INTEGER NOT NULL DEFAULT -1"),
        ("evidence_path", "TEXT NOT NULL DEFAULT ''"),
        ("evidence_hash", "TEXT NOT NULL DEFAULT ''"),
        ("authoritative_timestamp", "REAL NOT NULL DEFAULT 0"),
    ]
    _SUPERSEDE_EVENT_COLUMNS = _SUPERSEDE_RELATION_COLUMNS  # events 表同构新增列

    def _table_exists(name: str) -> bool:
        row = conn.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)
        ).fetchone()
        return row is not None

    def _existing_columns(name: str):
        return {r[1] for r in conn.execute(f"PRAGMA table_info({name})").fetchall()}

    def _ensure_table(name: str, create_sql: str, extra_columns):
        if not _table_exists(name):
            conn.execute(create_sql)
            return
        have = _existing_columns(name)
        for col, ddl in extra_columns:
            if col not in have:
                conn.execute(f"ALTER TABLE {name} ADD COLUMN {col} {ddl}")

    _ensure_table(
        "task_supersede_relations",
        """
        CREATE TABLE IF NOT EXISTS task_supersede_relations (
            superseded_task_id TEXT NOT NULL,
            superseding_task_id TEXT NOT NULL,
            reason TEXT DEFAULT '',
            actor TEXT NOT NULL,
            created_at REAL NOT NULL,
            workspace_id INTEGER NOT NULL DEFAULT 0,
            supersedence_id TEXT NOT NULL DEFAULT '',
            reason_code TEXT NOT NULL DEFAULT 'governance_supersede',
            actor_agent_id TEXT NOT NULL DEFAULT '',
            actor_session_id TEXT NOT NULL DEFAULT '',
            actor_model_id TEXT NOT NULL DEFAULT '',
            actor_role TEXT NOT NULL DEFAULT '',
            request_id TEXT NOT NULL DEFAULT '',
            lease_id TEXT NOT NULL DEFAULT '',
            fencing_counter INTEGER NOT NULL DEFAULT -1,
            evidence_path TEXT NOT NULL DEFAULT '',
            evidence_hash TEXT NOT NULL DEFAULT '',
            authoritative_timestamp REAL NOT NULL DEFAULT 0,
            PRIMARY KEY (superseded_task_id, superseding_task_id)
        )
        """,
        _SUPERSEDE_RELATION_COLUMNS,
    )
    _ensure_table(
        "task_supersede_events",
        """
        CREATE TABLE IF NOT EXISTS task_supersede_events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT,
            superseded_task_id TEXT NOT NULL,
            superseding_task_id TEXT NOT NULL,
            reason TEXT DEFAULT '',
            actor TEXT NOT NULL,
            monotonic_seq INTEGER NOT NULL,
            authoritative_timestamp REAL NOT NULL,
            workspace_id INTEGER NOT NULL DEFAULT 0,
            supersedence_id TEXT NOT NULL DEFAULT '',
            reason_code TEXT NOT NULL DEFAULT 'governance_supersede',
            actor_agent_id TEXT NOT NULL DEFAULT '',
            actor_session_id TEXT NOT NULL DEFAULT '',
            actor_model_id TEXT NOT NULL DEFAULT '',
            actor_role TEXT NOT NULL DEFAULT '',
            request_id TEXT NOT NULL DEFAULT '',
            lease_id TEXT NOT NULL DEFAULT '',
            fencing_counter INTEGER NOT NULL DEFAULT -1,
            evidence_path TEXT NOT NULL DEFAULT '',
            evidence_hash TEXT NOT NULL DEFAULT ''
        )
        """,
        _SUPERSEDE_EVENT_COLUMNS,
    )

    # 索引（幂等）
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_relations_superseding "
        "ON task_supersede_relations(superseding_task_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_relations_workspace "
        "ON task_supersede_relations(workspace_id, superseded_task_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_relations_supersedence "
        "ON task_supersede_relations(supersedence_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_events_superseded "
        "ON task_supersede_events(superseded_task_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_events_superseding "
        "ON task_supersede_events(superseding_task_id)"
    )
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_task_supersede_events_workspace "
        "ON task_supersede_events(workspace_id, superseded_task_id)"
    )

    # 列/索引校验（fail-closed：缺列或缺索引抛错，迁移框架回滚）
    _verify_supersede_v59_schema(conn)


def _verify_supersede_v59_schema(conn: sqlite3.Connection):
    """task_supersede v59 必备列/索引校验（fail-closed，供迁移与测试复用）。

    任一必备列或索引缺失即抛 RuntimeError（由迁移框架回滚）；绝不以 runtime
    DDL 掩盖迁移。
    """
    required_relations = {"superseded_task_id", "superseding_task_id", "reason", "actor",
                          "created_at", "workspace_id", "supersedence_id", "reason_code",
                          "actor_agent_id", "actor_session_id", "actor_model_id",
                          "actor_role", "request_id", "lease_id", "fencing_counter",
                          "evidence_path", "evidence_hash", "authoritative_timestamp"}
    # events 表无 created_at（基础列：event_id/superseded/superseding/reason/actor/
    # monotonic_seq/authoritative_timestamp + v59 新增列）
    required_events = {"event_id", "superseded_task_id", "superseding_task_id", "reason",
                       "actor", "monotonic_seq", "authoritative_timestamp",
                       "workspace_id", "supersedence_id", "reason_code",
                       "actor_agent_id", "actor_session_id", "actor_model_id",
                       "actor_role", "request_id", "lease_id", "fencing_counter",
                       "evidence_path", "evidence_hash"}

    def _existing_columns(name: str):
        return {r[1] for r in conn.execute(f"PRAGMA table_info({name})").fetchall()}

    missing_r = required_relations - _existing_columns("task_supersede_relations")
    missing_e = required_events - _existing_columns("task_supersede_events")
    if missing_r or missing_e:
        raise RuntimeError(
            "task_supersede v59 迁移后缺列 fail-closed: relations={} events={}".format(
                sorted(missing_r), sorted(missing_e)
            )
        )
    for idx in ("idx_task_supersede_relations_workspace",
                "idx_task_supersede_relations_supersedence",
                "idx_task_supersede_events_workspace"):
        row = conn.execute(
            "SELECT 1 FROM sqlite_master WHERE type='index' AND name=?", (idx,)
        ).fetchone()
        if row is None:
            raise RuntimeError(f"task_supersede v59 索引缺失 fail-closed: {idx}")


def _migrate_v59_to_v60(conn: sqlite3.Connection):
    """v59 -> v60: A′ quality-gate hardening（severity）+ Role Worker 三表。

    task_quality_findings 幂等补齐 severity 列与索引（canonical 同形）；Role Worker
    三表为 v60 compat 域（与 Rust `ensure_role_worker_v60_compat` 同形，只补 schema）。
    合成/极简库缺 task_quality_findings 时跳过该表补列，交由 canonical schema 负责。
    """
    if table_exists(conn, "task_quality_findings"):
        ensure_table_columns(
            conn, "task_quality_findings", [("severity", "TEXT NOT NULL DEFAULT 'warn'")]
        )
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_task_quality_severity "
            "ON task_quality_findings(severity)"
        )
    for statement in ROLE_WORKER_SCHEMA_STATEMENTS:
        conn.execute(statement)


def _migrate_v60_to_v61(conn: sqlite3.Connection):
    """v60 -> v61: raw 边按名查询加速（P3-4，T-1793284203427-56a164bc）

    新增 idx_calls_callee_name_raw 部分索引 (callee_name) WHERE callee_id = 0，
    覆盖增量建图边重算与 query 面按名字解析 raw 边；既有库全表扫描 calls 的
    计划缺陷由此根治。

    幂等：CREATE INDEX IF NOT EXISTS 可重复执行；随后校验索引存在，缺失则
    fail-closed 抛错由迁移框架回滚。合成/极简测试库可能没有 calls 表，此时
    跳过建索引（表由 canonical schema 负责）。
    """
    if conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='calls'"
    ).fetchone() is None:
        return
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calls_callee_name_raw "
        "ON calls(callee_name) WHERE callee_id = 0"
    )
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='index' AND name=?",
        ("idx_calls_callee_name_raw",),
    ).fetchone()
    if row is None:
        raise RuntimeError(
            "calls v61 索引缺失 fail-closed: idx_calls_callee_name_raw"
        )


def _migrate_v61_to_v62(conn: sqlite3.Connection):
    """v61 -> v62: SOP 节点模型扩展（T-1795466678317-5f23dbcc，设计 §2）

    task_steps 加列：node_type/gate_prompt/sub_task_id/reject_to_step_id/
    max_reworks/max_attempts/retry_strategy/attempt/rework_count/feedback/
    gate_result；change_audit 加列 attempt。

    旧行默认 agent/0（NOT NULL DEFAULT 写死，不动历史行），行为与 v61 完全
    一致（向后兼容）。幂等：按 PRAGMA table_info 逐列判存在再 ADD COLUMN，
    可重复执行；随后校验列存在，缺失则 fail-closed 抛错由迁移框架回滚。
    合成/极简测试库可能没有 task_steps/change_audit 表，此时跳过（表由
    canonical schema 负责）。
    """
    _V62_STEP_COLUMNS = [
        ("node_type", "TEXT NOT NULL DEFAULT 'agent'"),
        ("gate_prompt", "TEXT DEFAULT ''"),
        ("sub_task_id", "TEXT DEFAULT ''"),
        ("reject_to_step_id", "TEXT DEFAULT ''"),
        ("max_reworks", "INTEGER NOT NULL DEFAULT 0"),
        ("max_attempts", "INTEGER NOT NULL DEFAULT 1"),
        ("retry_strategy", "TEXT DEFAULT ''"),
        ("attempt", "INTEGER NOT NULL DEFAULT 0"),
        ("rework_count", "INTEGER NOT NULL DEFAULT 0"),
        ("feedback", "TEXT DEFAULT ''"),
        ("gate_result", "TEXT DEFAULT ''"),
    ]
    _V62_AUDIT_COLUMNS = [
        ("attempt", "INTEGER NOT NULL DEFAULT 0"),
    ]

    def _existing_columns(name: str):
        return {r[1] for r in conn.execute(f"PRAGMA table_info({name})").fetchall()}

    for table, columns in (
        ("task_steps", _V62_STEP_COLUMNS),
        ("change_audit", _V62_AUDIT_COLUMNS),
    ):
        row = conn.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)
        ).fetchone()
        if row is None:
            continue
        have = _existing_columns(table)
        for col, ddl in columns:
            if col not in have:
                conn.execute(f"ALTER TABLE {table} ADD COLUMN {col} {ddl}")
        have = _existing_columns(table)
        for col, _ddl in columns:
            if col not in have:
                raise RuntimeError(
                    f"{table} v62 列缺失 fail-closed: {col}"
                )


class CodeGraphBase:
    """代码知识图谱数据库核心基类

    提供数据库连接管理、schema 迁移、工作区管理等核心功能。
    """

    def __init__(self, db_path: str = "", workspace_root: Optional[str] = None):
        """初始化代码图谱数据库实例

        工作流程：
        1. 检测并设置工作区根目录（优先使用传入路径，否则从调用路径向上探测）
        2. 计算数据库文件路径（默认 ~/.callwarden/callwarden.db 用户级统一库）
        3. 建立 SQLite 连接并应用性能优化 PRAGMA
        4. 初始化解析器、模块解析器、调用关系解析器
        5. 初始化 schema（自动版本化迁移，保留数据）
        6. 初始化工作区记录（workspaces 表，workspace_id 逻辑隔离）

        Args:
            db_path: 数据库文件路径，为空时用用户级统一路径
            workspace_root: 工作区根目录，为空时自动探测
        """
        # 自动检测项目根目录
        if workspace_root:
            self.workspace_root = norm_path(os.path.abspath(workspace_root))
        else:
            detected = detect_project_root(PROJECT_ROOT)
            self.workspace_root = detected if detected else PROJECT_ROOT

        # 单库多 workspace 架构：一个用户一个 SQLite 数据库 $HOME/.callwarden/callwarden.db
        # 项目间通过 workspaces 表的 workspace_id 字段逻辑隔离，相同文件只解析一次（CAS 共享）
        # db_path 为空时用用户级统一路径；workspace_root 仅用于 register_workspace 注册工作区
        if not db_path:
            db_path = get_project_db_path(self.workspace_root)

        self.db_path = db_path
        os.makedirs(os.path.dirname(db_path), exist_ok=True)
        # 连接重试 + busy_timeout 前置
        # 关键修复：必须在执行任何 SQL（包括 SELECT 1）之前先设置 busy_timeout，
        # 否则当 MCP Server 持有 EXCLUSIVE 锁时，SELECT 1 会立即失败（默认 0ms）。
        # busy_timeout=5000：5 秒内锁释放立即返回；超时则快速失败让上层友好提示重试，
        # 避免 CLI 卡死 30 秒（原 30000ms 过长，用户无法接受）。
        self.conn = None
        _last_err = None
        for _attempt in range(3):
            try:
                self.conn = sqlite3.connect(db_path, check_same_thread=False)
                self.conn.row_factory = sqlite3.Row
                # 前置 busy_timeout：内核级锁等待，5 秒内锁释放立即返回
                self.conn.execute("PRAGMA busy_timeout=5000")
                # P15: page_size=8192 必须在 journal_mode=WAL 之前设置
                # （WAL 文件格式与 page_size 绑定，先设 WAL 会锁定 page_size）
                # 仅对新数据库生效，已有数据库保持原 page_size
                try:
                    self.conn.execute("PRAGMA page_size=8192")
                except sqlite3.OperationalError:
                    pass  # 已有数据库无法改 page_size，忽略
                # 前置 WAL：确保 -wal/-shm 文件存在，避免 rollback journal 全库锁
                self.conn.execute("PRAGMA journal_mode=WAL")
                self.conn.execute("SELECT 1").fetchone()
                break
            except sqlite3.OperationalError as _e:
                _last_err = _e
                try:
                    if self.conn:
                        self.conn.close()
                except Exception:
                    pass
                self.conn = None
                # 仅在内核级 30 秒等待仍失败时才重试（通常是长事务或崩溃残留）
                import time as _time
                _time.sleep(0.5 * (_attempt + 1))
        if self.conn is None:
            raise _last_err if _last_err else sqlite3.OperationalError(
                "connect failed")
        # 性能优化 PRAGMA（WAL 和 busy_timeout 已在连接重试阶段前置）
        # synchronous=NORMAL：WAL 模式下仅在 checkpoint 时 fsync，比 FULL 快 5-10 倍
        # page_size=8192：8KB 页（P15 优化，已在连接重试阶段前置设置）
        # cache_size=-262144：256MB 内存页缓存（P13 优化，矩阵验证 +11.6% 收益）
        #   - 64MB→256MB 边际收益显著，256MB→512MB 收益递减（矩阵实验）
        # temp_store=MEMORY：临时表和排序在内存中完成
        # mmap_size=268435456：256MB 内存映射（矩阵实验证明加大 mmap 无收益，P14 废弃）
        # locking_mode=NORMAL：保持并发读写能力（不要用 EXCLUSIVE，会阻塞其他连接）
        # foreign_keys=OFF：入库期间关闭外键检查，避免每次 INSERT 触发引用完整性校验
        self.conn.execute("PRAGMA synchronous=NORMAL")
        self.conn.execute("PRAGMA cache_size=-262144")
        self.conn.execute("PRAGMA temp_store=MEMORY")
        self.conn.execute("PRAGMA mmap_size=268435456")
        self.conn.execute("PRAGMA locking_mode=NORMAL")
        # Rust StorageService 与业务连接使用同一套外键策略；显式关闭 Rust
        # 存储时才保留历史 bulk-build 优化。
        if os.environ.get("CW_USE_RUST_STORAGE", "1").lower() not in {"0", "false", "no", "off"}:
            self.conn.execute("PRAGMA foreign_keys=ON")
        else:
            self.conn.execute("PRAGMA foreign_keys=OFF")
        # R2-P0-3: parser/resolvers 懒加载 + guarded
        # local wheel 无 parser-reference extra（无 tree_sitter_rust）或
        # frozen bundle 排除 callwarden.parsers 时，降级为 None。
        # 生产解析走 RustParserFacade（Rust 扩展），此处仅用于 Rust mod_decls
        # 模块结构发现，不可用时 build 路径跳过 mod_decls 提取。
        self.parser = self._try_init_rust_parser()
        self.module_resolver, self.call_resolver = self._try_init_resolvers()

        # B-P7b: GraphStore 查询加速层（懒加载 + 延迟失效）
        # 首次查询时从 SQLite 加载到内存 CSR
        # 写操作后标记 _graph_store_dirty=True，下次查询时才真正失效+重载
        # 避免 Watcher 连续 refresh 多个文件时每次都清空缓存
        self._graph_store = None
        self._graph_store_dirty = False
        self._graph_store_lock = threading.RLock()
        # 快照代次戳（.cwsnap.gen）的继承：跨进程/重启复用快照时沿用上次发布
        # 的代次。若固定从 0 开始，新进程永远判旧快照失效，P5 mmap 冷启动收益
        # 在新进程里全部消失。
        self._graph_store_generation = self._read_snapshot_generation()
        self._graph_store_loading = False
        self._graph_store_load_error: Optional[str] = None

        # qname_id_map 缓存：qualified_name -> symbol_id（项目符号）+ -external_id（外部符号）
        # 避免 _write_calls_db 每文件全表扫描 symbols + external_symbols
        # 写操作后需调用 _invalidate_qname_cache() 失效
        self._qname_cache: Optional[Dict[str, int]] = None

        # 活动工作区
        self.active_workspace: Optional[Dict[str, Any]] = None

        try:
            self._init_schema()
            self._init_workspace()
        except Exception:
            # Rust fail-closed 不能遗留 Python SQLite 连接锁住损坏/不兼容库。
            try:
                self.conn.close()
            finally:
                self.conn = None
            raise

    def checkpoint_and_close(self) -> None:
        """WAL checkpoint(TRUNCATE) 后关闭连接，保证拷贝主 db 文件字节完整。

        CodeGraphBase 默认 journal_mode=WAL，直接拷主文件会丢 -wal 数据；
        S2 远端构建把临时工作库字节发布回 daemon（snapshot.upload）前用
        本方法把 WAL 合并回主文件。连接已关闭（conn is None）则无操作。
        """
        conn, self.conn = self.conn, None
        if conn is None:
            return
        try:
            conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        except Exception:
            pass
        finally:
            conn.close()

    def _try_init_rust_parser(self):
        """R2-P0-3: 懒加载 Python RustParser（仅用于 ModuleResolver 模块结构发现）。

        生产解析走 RustParserFacade（Rust 扩展），此处仅用于 Rust mod_decls 提取。
        tree_sitter_rust 不可用（local wheel 未安装 parser-reference extra）时
        返回 None，build 路径会跳过 mod_decls 提取。
        """
        try:
            from ..parsers.rust import RustParser
            return RustParser()
        except (ImportError, ModuleNotFoundError):
            return None

    def _try_init_resolvers(self):
        """R2-P0-3: 懒加载 ModuleResolver / CallResolver。

        callwarden.parsers 不可用（frozen bundle 排除）或 self.parser 为 None
        时返回 (None, None)。生产解析走 RustParserFacade，resolvers 仅用于
        Rust 模块结构发现和调用关系解析的 Python reference 路径。
        """
        if self.parser is None:
            return None, None
        try:
            from ..parsers import ModuleResolver, CallResolver
            mr = ModuleResolver(self.workspace_root)
            cr = CallResolver(mr, self.parser)
            return mr, cr
        except (ImportError, ModuleNotFoundError):
            return None, None

    def _get_workspace_id(self) -> int:
        """获取当前活动 workspace 的数字 ID（P0-2 整改：用于 GraphStore SQL 过滤）。

        Returns:
            workspace_id（>0），或 0 表示无活动 workspace（不过滤，兼容旧测试）
        """
        if self.active_workspace and "id" in self.active_workspace:
            return int(self.active_workspace["id"])
        return 0

    def _snapshot_stamp_path(self) -> str:
        """快照代次戳路径（与 .cwsnap 同目录的侧车文件）。"""
        return self.db_path + ".cwsnap.gen"

    def _read_snapshot_generation(self) -> int:
        """读取快照代次戳中的 generation，读不到按 0 处理。

        用于进程启动时继承代次（见 __init__ 中的说明）；戳格式为
        ``"<generation> <db_mtime_ns>\\n"``。
        """
        try:
            with open(self._snapshot_stamp_path(), "r", encoding="ascii") as fh:
                return int(fh.read().split()[0])
        except (OSError, ValueError, IndexError):
            return 0

    def _snapshot_is_fresh(self) -> bool:
        """快照是否与当前 DB 状态同源（代次戳 generation + 读取时 mtime）。

        B-P7b 竞态（CI 3.14 cycle 0 ``12 != 13``）：旧实现只比较
        ``snap_mtime >= db_mtime``，即「快照发布时间」与「当前 DB mtime」。
        后台线程读的是写入前的旧状态，若在写入提交后才 dump 发布，旧内容
        反而拿到更新的 mtime → 被判新鲜并被 mmap 加载，新行永久丢失。
        改为记录「读这台 DB 取快照时的状态」：
        - generation：同进程写入必走 _invalidate_graph_store 自增，挡住
          checkpoint 被阻塞（WAL 未落主库、mtime 不变）时的假新鲜；
        - db_mtime_ns：覆盖跨进程写入（其它进程不会自增本进程代次）。
        """
        if not os.path.exists(self.db_path + ".cwsnap"):
            return False
        try:
            with open(self._snapshot_stamp_path(), "r", encoding="ascii") as fh:
                gen_text, mtime_text = fh.read().split()
            return (int(gen_text) == self._graph_store_generation
                    and int(mtime_text) == os.stat(self.db_path).st_mtime_ns)
        except (OSError, ValueError):
            return False

    def _write_snapshot_stamp(self, generation: int, db_mtime_ns: int) -> None:
        """原子写入快照代次戳。

        必须在 ``os.replace`` 发布快照之后写：读者「先见新快照、后见新戳」
        只会保守判旧并重建；反过来则可能把旧快照认成新的。
        """
        stamp_path = self._snapshot_stamp_path()
        temp_path = f"{stamp_path}.{os.getpid()}.{id(self)}.{generation}.tmp"
        try:
            with open(temp_path, "w", encoding="ascii") as fh:
                fh.write(f"{generation} {db_mtime_ns}\n")
            os.replace(temp_path, stamp_path)
        finally:
            if os.path.exists(temp_path):
                try:
                    os.remove(temp_path)
                except OSError:
                    pass

    def _get_graph_store(self):
        """B-P7b: 分级懒加载 GraphStore（Rust CSR 内存索引）

        有效 snapshot 仍直接加载完整图。snapshot 缺失或过期时，
        先同步加载 symbols-only store 供符号查询，再在后台构建完整图。
        calls 未就绪时 Rust 查询明确报错，上层降级到 SQL。
        写操作后 _invalidate_graph_store() 标记 dirty，下次查询时重新加载。

        P5 优化：优先从快照文件加载（mmap 零拷贝，2.91x 加速），
        快照不存在或过期时回退到 load_from_sqlite 并自动 dump 新快照。

        Phase 2-5 wire-production：rollback_config 控制 Rust 图查询短路。
        feature=rust_graph_query 置为 1 时返回 None，所有图查询降级到 SQL。

        Returns:
            GraphStore 实例，或 None（callwarden_core 未安装 / rollback 时降级到 SQL）
        """
        # Phase 2-5 wire-production: rollback 控制
        if self.is_feature_rolled_back("rust_graph_query"):
            return None
        with self._graph_store_lock:
            if self._graph_store_dirty:
                self._graph_store = None
                self._graph_store_dirty = False
            if self._graph_store is not None:
                return self._graph_store

            try:
                from callwarden_core import GraphStore
            except ImportError:
                return None

            try:
                # 仍先 checkpoint：它会把 WAL 内容并回主库并更新 DB mtime，
                # 让跨进程写入也能被 _snapshot_is_fresh 的 mtime 项识别。
                # 干净读由 wal_aware 连接保证，不依赖 checkpoint 成功。
                self.conn.execute("PRAGMA wal_checkpoint(PASSIVE)")
                token = self._graph_store_generation
                db_mtime_ns = os.stat(self.db_path).st_mtime_ns
                snap_path = self.db_path + ".cwsnap"
                # 清理被中断/被杀进程遗留的陈旧 .cwsnap.*.tmp（T-1785824926483）
                self._sweep_stale_snapshot_tmp(snap_path)
                store = GraphStore()

                if self._snapshot_is_fresh():
                    try:
                        store.load_from_file(snap_path)
                        self._graph_store = store
                        self._graph_store_loading = False
                        self._graph_store_load_error = None
                        return store
                    except Exception:
                        pass

                # wal_aware=True：普通只读连接，能看到 PASSIVE checkpoint 被
                # 读者挡住时仍留在 WAL 里的新行（immutable=1 看不到）。
                store.load_symbols_from_sqlite(
                    self.db_path, self._get_workspace_id(), wal_aware=True)
                full_store = store.fork_symbols()
                self._graph_store = store
                self._graph_store_loading = True
                self._graph_store_load_error = None
                threading.Thread(
                    target=self._load_full_graph_store,
                    args=(full_store, token, db_mtime_ns, snap_path),
                    daemon=True,
                    name=f"cw-graph-load-{token}",
                ).start()
                return store
            except Exception as exc:
                self._graph_store = None
                self._graph_store_loading = False
                self._graph_store_load_error = str(exc)
                return None

    def _load_full_graph_store(self, full_store, token: int,
                               db_mtime_ns: int, snap_path: str) -> None:
        """后台复用符号层构建 calls，仅在 generation 和 DB mtime 均未变时发布。"""
        try:
            full_store.load_calls_from_sqlite(
                self.db_path, self._get_workspace_id(), wal_aware=True)
        except Exception as exc:
            with self._graph_store_lock:
                if token == self._graph_store_generation:
                    self._graph_store_loading = False
                    self._graph_store_load_error = str(exc)
            return

        try:
            with self._graph_store_lock:
                current_mtime_ns = os.stat(self.db_path).st_mtime_ns
                if (token != self._graph_store_generation
                        or self._graph_store_dirty
                        or current_mtime_ns != db_mtime_ns):
                    return
                self._graph_store = full_store
                self._graph_store_loading = False
                self._graph_store_load_error = None
        except OSError as exc:
            with self._graph_store_lock:
                if token == self._graph_store_generation:
                    self._graph_store_loading = False
                    self._graph_store_load_error = str(exc)
            return

        # 快照发布做代次校验 + 写代次戳：戳记录的是「这批数据读自哪一代 /
        # 哪个 DB mtime」，而不是发布时间，旧内容因此拿不到新鲜标记。
        temp_path = f"{snap_path}.{os.getpid()}.{id(self)}.{token}.tmp"
        try:
            full_store.dump_to_file(temp_path)
            with self._graph_store_lock:
                if (token == self._graph_store_generation
                        and not self._graph_store_dirty
                        and os.stat(self.db_path).st_mtime_ns == db_mtime_ns):
                    os.replace(temp_path, snap_path)
                    self._write_snapshot_stamp(token, db_mtime_ns)
        except Exception as exc:
            with self._graph_store_lock:
                if token == self._graph_store_generation:
                    self._graph_store_load_error = f"snapshot dump failed: {exc}"
        finally:
            if os.path.exists(temp_path):
                try:
                    os.remove(temp_path)
                except OSError:
                    pass

    def _sweep_stale_snapshot_tmp(self, snap_path: str,
                                  max_age_seconds: int = 3600) -> None:
        """清理被终止进程遗留的陈旧 .cwsnap.*.tmp 快照临时文件。

        快照发布先写 ``{snap_path}.{pid}.{id}.{token}.tmp`` 再原子
        ``os.replace`` 到最终路径；进程被 kill 时 finally 清理可能来不及执行，
        残留 .tmp 文件（曾累计 40+ 个）。陈旧 .tmp 不参与加载，但会污染目录
        并可能与快照发布的文件操作产生竞态，启动加载前统一清扫。

        Args:
            snap_path: 最终快照路径（db_path + ".cwsnap"）
            max_age_seconds: 超过该年龄的 .tmp 视为陈旧，默认 1 小时
        """
        try:
            import glob
            now = time.time()
            for p in glob.glob(f"{snap_path}.*.tmp"):
                try:
                    if now - os.path.getmtime(p) > max_age_seconds:
                        os.remove(p)
                except OSError:
                    pass
        except Exception:
            # 清扫失败不阻断加载（fail-soft）
            pass

    def _graph_store_status(self) -> Dict[str, Any]:
        """返回 GraphStore 分级加载状态，供 daemon 健康检查和测试使用。"""
        with self._graph_store_lock:
            state = "empty"
            if self._graph_store is not None:
                try:
                    state = self._graph_store.load_state()
                except Exception:
                    state = "unknown"
            return {
                "state": state,
                "generation": self._graph_store_generation,
                "loading": self._graph_store_loading,
                "last_error": self._graph_store_load_error,
            }

    def _wait_for_calls_ready(self, timeout: float = 2.0) -> bool:
        """等待 Rust GraphStore 的 calls 加载完成（避免 SQL fallback 全表扫描）

        背景：_get_graph_store() 第一次调用时同步加载 symbols，异步在后台线程加载 calls。
        如果 get_callers/get_callees 在 calls 加载完成前调用，会 fallback 到 SQL 全表扫描
        （100K 符号 ~200ms vs Rust CSR 0.001ms）。

        本方法在 store 处于 symbols_ready 且后台正在加载时，轮询等待最多 timeout 秒。
        如果 timeout 内 calls 加载完成返回 True；否则返回 False（调用方走 SQL fallback）。

        重要：每次轮询都重新获取 self._graph_store 引用，因为后台线程 _load_full_graph_store
        完成后会替换 self._graph_store 为 full_store。如果只持有旧 store 引用，load_state()
        永远返回 symbols_ready（旧 store 不会变 ready），导致死等 timeout。

        实测：100K calls 加载约 100-200ms，timeout=2s 充分覆盖。
        首次调用阻塞 ~100-200ms，但后续查询走 Rust 0.001ms（200000x 加速），整体收益显著。
        """
        # 首次快速检查（避免无谓等待）
        store = self._graph_store
        if store is None:
            return False
        try:
            s0 = store.load_state()
        except Exception:
            return False
        if s0 == "graph_ready":
            return True
        if not self._graph_store_loading:
            return False  # 后台线程已结束但 state 仍非 graph_ready（加载失败）
        # 轮询等待：每次重新获取 self._graph_store（后台线程会替换引用）
        deadline = time.time() + timeout
        while time.time() < deadline:
            time.sleep(0.02)
            store = self._graph_store  # 重新获取引用（可能已被替换为 full_store）
            if store is None:
                return False
            try:
                if store.load_state() == "graph_ready":
                    return True
            except Exception:
                return False
        return False

    def _invalidate_graph_store(self):
        """B-P7b: 标记 GraphStore 缓存为 dirty（延迟失效）

        在写操作（refresh_file / gc_archive / task apply 等）后调用。
        采用延迟失效策略：只标记 dirty，不立即清空缓存。
        下次查询时 _get_graph_store() 检测到 dirty 才真正清空+重载。
        这样 Watcher 连续 refresh 多个文件时不会每次都清空缓存。
        """
        with self._graph_store_lock:
            self._graph_store_generation += 1
            self._graph_store_dirty = True
            self._graph_store_loading = False
        # 同时失效 qname_id_map 缓存（symbols/external_symbols 已变更）
        self._qname_cache = None

    def _init_schema(self):
        """初始化数据库 Schema，支持版本化自动迁移（保留数据）"""
        # Rust StorageService 是 schema/migration 的生产入口。只有扩展未安装
        # 或显式 rollback 时才允许继续使用旧 Python 路径；Rust 运行时错误
        # 必须向上抛出，不能把半初始化数据库伪装成可用状态。
        rust_storage_requested = os.environ.get("CW_USE_RUST_STORAGE", "1").lower() not in {
            "0", "false", "no", "off"
        }
        rust_storage_rolled_back = self.is_feature_rolled_back("rust_storage_service")
        rust_storage_imported = False
        if self.db_path and rust_storage_requested and not rust_storage_rolled_back:
            # legacy 升级前置迁移（D2）：Rust storage_initialize_or_migrate 执行的是
            # 全量 SCHEMA_SQL，其中索引依赖各版本新增列（如 v30 的
            # workspaces.active_task_id）；旧库尚未补列时直接建索引会
            # `no such column` 失败，导致升级整体 fail-closed。先按版本链补齐列，
            # 再交给 Rust 收尾（迁移幂等，Rust 侧会再校验一次版本）。
            try:
                legacy_version = self._get_current_version()
            except Exception:  # noqa: BLE001 - 读版本失败按“非旧库”处理
                legacy_version = 0
            if 0 < legacy_version < SCHEMA_VERSION:
                self._migrate_schema(legacy_version, SCHEMA_VERSION)
            try:
                from callwarden_core import storage_initialize_or_migrate
                rust_storage_imported = True
                res = storage_initialize_or_migrate(self.db_path, SCHEMA_VERSION)
                if not res or not res.get("success") or res.get("version") != SCHEMA_VERSION:
                    raise RuntimeError(
                        f"Rust StorageService returned invalid migration report: {res!r}"
                    )
            except ImportError:
                # 开发环境/旧 wheel 没有 Rust 扩展时保留 Python 兼容路径。
                rust_storage_imported = False
            except Exception:
                raise

            if rust_storage_imported:
                # 复审 P0-2/P0-3 兜底：陈旧 .pyd（不含 missing_compat_columns）可能把
                # 缺列库打标为当前版本号。无论 Rust 返回报告如何，Python 侧都做一次
                # 列级 compat 校验+修复，确保 guardrail_findings.workspace_id 列存在，
                # 否则读路径 workspace_id 过滤会直接 no such column。
                self._ensure_compat_columns()
                # 确保辅助扩展 schema（CREATE IF NOT EXISTS）幂等执行；这些
                # 模块不属于核心 schema 版本表，但失败不能静默吞掉。
                from .db_toolchain import init_toolchain_schema
                from .db_jobs import init_jobs_schema
                from .db_clone_groups import init_clone_groups_schema
                init_toolchain_schema(self.conn)
                init_jobs_schema(self.conn)
                init_clone_groups_schema(self.conn)
                # P0-L：Role Worker 三表幂等补齐（与 Rust ensure 同形，只补 schema）。
                ensure_role_worker_schema(self.conn)
                # S1：PKI / principal 授权表幂等补齐（辅助 schema，不 bump 版本）。
                ensure_pki_schema(self.conn)
                # S3：远端写治理表幂等补齐（辅助 schema，不 bump 版本）。
                ensure_write_governance_schema(self.conn)
                # rationale 语义注释表幂等补齐（辅助 schema，不 bump 版本）。
                ensure_symbol_rationale_schema(self.conn)
                # 会话/消息 FTS5 全文索引幂等补齐（辅助 schema，不 bump 版本）。
                ensure_session_fts_schema(self.conn)
                return

        # 显式 rollback 或 Rust 扩展不存在时才进入兼容迁移路径。
        if self.db_path and not rust_storage_requested and not self.is_feature_rolled_back("sqlite_schema_migration"):
            try:
                from callwarden_core import sqlite_migrate_schema
                sqlite_migrate_schema(self.db_path)
            except ImportError:
                pass
            except Exception:
                pass
        # 确保 schema_version 表存在
        self.conn.execute("""
            CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER PRIMARY KEY,
                applied_at REAL NOT NULL,
                description TEXT DEFAULT ''
            )
        """)
        self.conn.commit()

        # 获取当前版本
        current_version = self._get_current_version()

        if current_version == 0:
            # 全新数据库：建表 + 建索引（SCHEMA_TABLES_SQL + SCHEMA_INDEXES_SQL）
            # P12 优化原为"只建表，延迟建索引"，但导致不调用 build_full_graph 的场景
            # （如测试、直接查询）索引缺失。现改为建表后立即建索引。
            # build_full_graph 入库前会调用 _drop_indexes_for_build() 清理索引避免写放大，
            # 入库后再通过 _create_indexes_after_build() 重建（幂等）。
            self.conn.executescript(SCHEMA_TABLES_SQL)
            self.conn.executescript(SCHEMA_INDEXES_SQL)
            self.conn.execute(
                "INSERT INTO schema_version (version, applied_at, description) VALUES (?, ?, ?)",
                (SCHEMA_VERSION, time.time(), "初始 schema（建表 + 建索引）"),
            )
            self.conn.commit()
        elif current_version < SCHEMA_VERSION:
            # 需要迁移：按版本顺序执行增量迁移
            self._migrate_schema(current_version, SCHEMA_VERSION)
        # current_version == SCHEMA_VERSION: 无需操作
        # 无论走哪条路径（Rust 或 Python 迁移），都做一次列级 compat 兜底修复，
        # 防止陈旧二进制把缺列库打标为当前版本号后静默放行（复审 P0-1/P0-2）。
        self._ensure_compat_columns()
        # P0-L：Python 兼容路径同样幂等补齐 Role Worker 三表（只补 schema，
        # 授权判定不在 Python 侧）。
        ensure_role_worker_schema(self.conn)
        # S1：PKI / principal 授权表幂等补齐（辅助 schema，不 bump 版本）。
        ensure_pki_schema(self.conn)
        # S3：远端写治理表幂等补齐（辅助 schema，不 bump 版本）。
        ensure_write_governance_schema(self.conn)
        # rationale 语义注释表幂等补齐（辅助 schema，不 bump 版本）。
        ensure_symbol_rationale_schema(self.conn)
        # 会话/消息 FTS5 全文索引幂等补齐（辅助 schema，不 bump 版本）。
        ensure_session_fts_schema(self.conn)

        # Phase 6/7 扩展 schema（CREATE IF NOT EXISTS，幂等）
        # 这些 schema 由独立模块管理，不进入 SCHEMA_SQL 的版本化迁移流，
        # 而是在每次启动时通过 CREATE IF NOT EXISTS 幂等创建。
        try:
            from .db_toolchain import init_toolchain_schema
            init_toolchain_schema(self.conn)
        except Exception:
            pass
        try:
            from .db_jobs import init_jobs_schema
            init_jobs_schema(self.conn)
        except Exception:
            pass
        try:
            from .db_clone_groups import init_clone_groups_schema
            init_clone_groups_schema(self.conn)
        except Exception:
            pass

    def _ensure_compat_columns(self):
        """列级 compat 兜底修复（复审 P0-1/P0-2/P0-3 响应）

        背景：陈旧二进制可能把"缺 workspace_id 列"的库打标为当前版本号，
        且 Rust storage 短路路径 / 旧 .pyd 内嵌 schema 均不会补列 → 主库
        guardrail 查询 workspace_id 过滤直接 no such column。

        本方法在 _init_schema 的两条路径（Rust storage 路径 + Python 迁移路径）
        之后都调用，幂等补齐已知的兼容列。无论版本号为何、由哪个二进制打标，
        Python 侧都保证 guardrail_findings.workspace_id 与
        workspaces.runtime_policy 列存在。

        幂等性：PRAGMA table_info 检测列 + CREATE INDEX IF NOT EXISTS。
        防御性：表不存在时跳过（兼容合成测试库）。
        """
        # Rust StorageService 可能使用旧的内嵌 schema 将数据库标记为当前版本；
        # 因此 runtime_policy 也必须在 Rust 短路返回前按列级幂等方式补齐。
        cur = self.conn.execute(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='workspaces'"
        )
        if cur.fetchone():
            cols = {row[1] for row in self.conn.execute("PRAGMA table_info(workspaces)").fetchall()}
            if "runtime_policy" not in cols:
                self.conn.execute(
                    "ALTER TABLE workspaces ADD COLUMN runtime_policy TEXT NOT NULL DEFAULT 'standard'"
                )
            self.conn.execute(
                "UPDATE workspaces SET runtime_policy = 'standard' "
                "WHERE runtime_policy IS NULL OR runtime_policy NOT IN ('standard', 'self_bootstrap')"
            )
            self.conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_workspaces_runtime_policy "
                "ON workspaces(runtime_policy)"
            )

        # v57（1E，T-1787203926824-9f873bfc）：commit 030fd8c 在 v57 发布后补入
        # task_contract_revisions / task_verdict_events / task_gate_decisions 的
        # provenance 与 normalization 绑定列但未 bump 版本号。Rust storage 迁移
        # 已负责补列；此处为 Python 兜底（幂等），防止陈旧 .pyd 把缺列库打标为
        # 当前版本时静默放行。放在 guardrail_findings 早退之前，保证即使极简库
        # 没有 guardrail_findings 也能补齐任务协同列。
        _ensure_task_contract_v57_columns(self.conn)

        # v62（T-1795466678317-5f23dbcc）：SOP 节点模型列兜底（陈旧 .pyd 防线）。
        _ensure_task_steps_v62_columns(self.conn)

        cur = self.conn.execute(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='guardrail_findings'"
        )
        if not cur.fetchone():
            return
        cur = self.conn.execute("PRAGMA table_info(guardrail_findings)")
        cols = {row[1] for row in cur.fetchall()}
        if "workspace_id" not in cols:
            self.conn.execute(
                "ALTER TABLE guardrail_findings ADD COLUMN workspace_id INTEGER NOT NULL DEFAULT 0"
            )
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_workspace "
            "ON guardrail_findings(workspace_id)"
        )
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_guardrail_findings_ws_file "
            "ON guardrail_findings(workspace_id, file_path, symbol_hash)"
        )
        # 无归属 open 旧行置为 orphaned（fail-closed，不静默归入当前 workspace）
        self.conn.execute(
            "UPDATE guardrail_findings SET status = 'orphaned' "
            "WHERE workspace_id = 0 AND status = 'open'"
        )
        self.conn.commit()

    def _create_indexes_after_build(self):
        """P12 优化：在 build_full_graph 入库完成后建立所有索引和触发器

        全新数据库通过 _init_schema() 只建了表（SCHEMA_TABLES_SQL），未建索引/触发器。
        本方法在数据入库完成后调用，执行 SCHEMA_INDEXES_SQL 一次性建立所有索引和触发器。

        收益（压测数据）：
        - 2M 符号：建表+入库 31s + 建索引 45s = 76s（vs baseline 1031s，13.5x 加速）
        - 10M 符号：建表+入库 328s + 建索引 407s = 735s（vs baseline 预估 7.5h，36x 加速）

        幂等性：所有 CREATE INDEX/TRIGGER 都使用 IF NOT EXISTS，已迁移的数据库调用此方法也无副作用。
        """
        try:
            self.conn.executescript(SCHEMA_INDEXES_SQL)
            self.conn.commit()
            # v38 新增：ANALYZE 让优化器收集 sqlite_stat1 统计信息
            # 100K 符号实测：ANALYZE ~80ms 一次性成本，但 get_stats 每次 by_kind 26→6ms + depth 42→15ms（节省 47ms/次）
            # 无 ANALYZE 时优化器倾向走 idx_symbols_file（已熟悉），不会选 idx_symbols_kind_file 等新索引
            try:
                self.conn.execute("ANALYZE")
                self.conn.commit()
            except sqlite3.OperationalError:
                pass  # 某些 SQLite 版本/模式不支持 ANALYZE，忽略
            # WAL checkpoint：避免 WAL 文件残留几 GB（11GB DB + WAL 可能膨胀）
            # TRUNCATE 模式会等待所有 reader 完成后截断 WAL 文件
            self.conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        except Exception as e:
            # 建索引失败不阻塞 build（已有数据，只是查询慢）
            # 但建议用户手动运行 `cw fts rebuild` 或重新 build
            print(f"[WARN] _create_indexes_after_build 失败: {e}，查询性能可能下降")

    def _drop_indexes_for_build(self):
        """P12 优化：build_full_graph 入库前 DROP 所有非 UNIQUE 的 idx_ 前缀索引，避免 INSERT 写放大

        _init_schema() 现在建表后立即建索引（保证非 build 场景也有索引）。
        但 build_full_graph 大规模入库时，每个 INSERT 都会触发 B-tree 索引维护（写放大），
        导致 2M 符号入库从 31s 膨胀到 1031s。本方法在入库前 DROP 所有非 UNIQUE idx_ 索引，
        入库后再通过 _create_indexes_after_build() 一次性重建。

        保留：
        - PRIMARY KEY 约束（随表创建，不可 DROP）
        - UNIQUE 约束（随表创建，不可 DROP）
        - UNIQUE INDEX（如 idx_symbols_unique，支撑 symbols 表 UPSERT 语义，删除会破坏 ON CONFLICT）
        - sqlite_autoindex_* （系统自动管理，不带 idx_ 前缀）
        """
        try:
            # 只 DROP 非 UNIQUE 的 idx_ 索引：通过 sql 字段过滤掉 CREATE UNIQUE INDEX
            # idx_symbols_unique 是 UNIQUE INDEX，支撑 symbols UPSERT（ON CONFLICT），必须保留
            rows = self.conn.execute(
                "SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%' "
                "AND (sql IS NULL OR sql NOT LIKE '%UNIQUE%')"
            ).fetchall()
            for row in rows:
                idx_name = row["name"]
                # 索引名来自 sqlite_master 系统表（非用户输入）；DROP INDEX 是 DDL，
                # 不支持绑定参数。按 SQLite 标识符规则转义双引号后以引号引用，避免拼接注入。
                quoted = idx_name.replace('"', '""')
                self.conn.execute(f'DROP INDEX IF EXISTS "{quoted}"')  # nosemgrep
            self.conn.commit()
        except Exception as e:
            print(f"[WARN] _drop_indexes_for_build 失败: {e}，入库可能有写放大")

    def _get_current_version(self) -> int:
        """获取当前数据库 schema 版本

        Phase 1-1 wire-production: 优先走 Rust 短路(callwarden_core.sqlite_query_schema_version),
        rollback_config 控制(feature=sqlite_query_schema_version);未安装或 rolled back 时降级到 Python。
        """
        # Phase 1-1 wire-production: Rust 短路 + rollback 控制
        if self.db_path and not self.is_feature_rolled_back("sqlite_query_schema_version"):
            try:
                from callwarden_core import sqlite_query_schema_version
                return sqlite_query_schema_version(self.db_path)
            except ImportError:
                pass  # callwarden_core 未安装,降级到 Python
            except Exception:
                pass  # Rust 路径异常(锁冲突 / db_path 无效等),降级到 Python
        try:
            cur = self.conn.execute(
                "SELECT MAX(version) as v FROM schema_version")
            row = cur.fetchone()
            return row["v"] if row and row["v"] is not None else 0
        except Exception:
            return 0

    def _migrate_schema(self, from_version: int, to_version: int):
        """按版本顺序执行增量迁移

        注册表缺口 fail-closed：缺失任一目标版本即抛 RuntimeError，绝不静默
        跳过（C6：v53-v58/v60 未登记曾导致库被打标 v61 却缺表缺列）。

        Args:
            from_version: 当前版本
            to_version: 目标版本
        """
        import traceback

        migrations = self._get_migrations()

        # C6 fail-closed：注册表缺口会让 _migrate_schema 静默跳过、库被打标
        # 目标版本却缺表缺列。这里在任何迁移执行前校验覆盖完整性（v1 为基线，
        # 无迁移实现，不计入缺口）。
        missing = [
            v for v in range(max(from_version + 1, 2), to_version + 1)
            if v not in migrations
        ]
        if missing:
            raise RuntimeError(
                "schema migration registry missing target versions: %s "
                "(from_version=%s to_version=%s)" % (
                    ",".join(str(v) for v in missing), from_version, to_version
                )
            )

        for v in range(from_version + 1, to_version + 1):
            migration = migrations[v]
            print(t("cli.messages.db_base_migration_start",
                  from_version=from_version, to=v, desc=migration['description']))

            try:
                self.conn.execute("BEGIN")
                migration["func"](self.conn)
                self.conn.execute(
                    "INSERT INTO schema_version (version, applied_at, description) VALUES (?, ?, ?)",
                    (v, time.time(), migration["description"]),
                )
                self.conn.commit()
            except Exception as e:
                self.conn.rollback()
                print(t("cli.messages.db_base_migration_failed", version=v, error=e))
                traceback.print_exc()
                raise

    def _get_migrations(self) -> Dict[int, Dict]:
        """获取所有版本迁移函数

        每个迁移函数接收一个 sqlite3.Connection 参数，在事务内执行。
        返回: {版本号: {"description": 描述, "func": 迁移函数}}
        """
        return {
            2: {
                "description": t("cli.messages.migration_v2", default="Add Semgrep issue and scan tables"),
                "func": _migrate_v1_to_v2,
            },
            3: {
                "description": t("cli.messages.migration_v3", default="Hash-first/path-secondary multi-workspace model with deletion markers"),
                "func": _migrate_v2_to_v3,
            },
            4: {
                "description": t("cli.messages.migration_v4", default="Git integration: associate commits and inspect change impact"),
                "func": _migrate_v3_to_v4,
            },
            5: {
                "description": t("cli.messages.migration_v5", default="Add vector embedding tables (sqlite-vec)"),
                "func": _migrate_v4_to_v5,
            },
            6: {
                "description": t("cli.messages.migration_v6", default="Add symbol summary tables (versioned AI-generated function/module summaries)"),
                "func": _migrate_v5_to_v6,
            },
            7: {
                "description": t("cli.messages.migration_v7", default="Add task management tables (tasks / task_steps / change_audit)"),
                "func": _migrate_v6_to_v7,
            },
            8: {
                "description": t("cli.messages.migration_v8", default="Add file ownership table (CODEOWNERS + git blame)"),
                "func": _migrate_v7_to_v8,
            },
            9: {
                "description": t("cli.messages.migration_v9", default="Add coverage data table (LCOV/Cobertura line coverage)"),
                "func": _migrate_v8_to_v9,
            },
            10: {
                "description": t("cli.messages.migration_v10", default="Add guardian architecture tables (guardrails, impacts, evolution metrics, defect patterns/fixes)"),
                "func": _migrate_v9_to_v10,
            },
            11: {
                "description": t("cli.messages.migration_v11", default="Add token savings ledger table"),
                "func": _migrate_v10_to_v11,
            },
            12: {
                "description": t("cli.messages.migration_v12", default="Add safe file edit audit table (propose_edit safe edit pipeline)"),
                "func": _migrate_v11_to_v12,
            },
            13: {
                "description": t("cli.messages.migration_v13", default="Add cross-repository analysis table (cross-repo dependencies)"),
                "func": _migrate_v12_to_v13,
            },
            14: {
                "description": t("cli.messages.migration_v14", default="Add archive table (files matched by ignore rules moved out of primary tables)"),
                "func": _migrate_v13_to_v14,
            },
            15: {
                "description": t("cli.messages.migration_v15", default="Add parent/child task support (parent_id/depth/sort_order task trees)"),
                "func": _migrate_v14_to_v15,
            },
            16: {
                "description": t("cli.messages.migration_v16", default="Add external symbol tables (external_symbols + package_versions for stdlib and third-party symbols)"),
                "func": _migrate_v15_to_v16,
            },
            17: {
                "description": t("cli.messages.migration_v17", default="Add task-symbol change attribution table"),
                "func": _migrate_v16_to_v17,
            },
            18: {
                "description": t("cli.messages.migration_v18", default="Add external package cold-data tracking fields"),
                "func": _migrate_v17_to_v18,
            },
            19: {
                "description": t("cli.messages.migration_v19", default="Add GC retention policy table"),
                "func": _migrate_v18_to_v19,
            },
            20: {
                "description": t("cli.messages.migration_v20", default="Add GC run audit table (records policy/candidates/deletions/backup/status per GC operation)"),
                "func": _migrate_v19_to_v20,
            },
            21: {
                "description": t("cli.messages.migration_v21", default="Add task quality findings table (task completion gate findings, distinct from guardrail_findings)"),
                "func": _migrate_v20_to_v21,
            },
            22: {
                "description": t("cli.messages.migration_v22", default="Add audit chain table (hash/HMAC chain for verifying integrity of audit records)"),
                "func": _migrate_v21_to_v22,
            },
            23: {
                "description": t("cli.messages.migration_v23", default="Add Agent Rule Memory tables (agent_rule_candidates / agent_rules / agent_rule_sync_log)"),
                "func": _migrate_v22_to_v23,
            },
            24: {
                "description": t("cli.messages.migration_v24", default="Add tasks.applied_at column for review-to-applied state transition"),
                "func": _migrate_v23_to_v24,
            },
            25: {
                "description": t("cli.messages.migration_v25", default="Add workspace_scan_runs table for bootstrap scan baseline"),
                "func": _migrate_v24_to_v25,
            },
            26: {
                "description": t("cli.messages.migration_v26", default="Add UNIQUE index on symbols(file_instance_id, name, start_line) + UPSERT support"),
                "func": _migrate_v25_to_v26,
            },
            27: {
                "description": t("cli.messages.migration_v27", default="Add clone_pairs table for duplicate code detection (Type-1/2/3)"),
                "func": _migrate_v26_to_v27,
            },
            28: {
                "description": t("cli.messages.migration_v28", default="Add file_versions.ast_cache BLOB column for AST incremental parsing"),
                "func": _migrate_v27_to_v28,
            },
            29: {
                "description": t("cli.messages.migration_v29", default="Add audit_key_rotations table for signing key rotation"),
                "func": _migrate_v28_to_v29,
            },
            30: {
                "description": t("cli.messages.migration_v30", default="Add workspaces.active_task_id column for active task persistence"),
                "func": _migrate_v29_to_v30,
            },
            31: {
                "description": t("cli.messages.migration_v31", default="Add FTS5 full-text index on symbols(name, qualified_name) for faster search_symbols"),
                "func": _migrate_v30_to_v31,
            },
            32: {
                "description": t("cli.messages.migration_v32", default="P6: Drop idx_calls_callee (GraphStore covers get_callers in memory)"),
                "func": _migrate_v31_to_v32,
            },
            33: {
                "description": t("cli.messages.migration_v33", default="P7: Replace calls(callee_qualified) text index with resolved callee_id partial index"),
                "func": _migrate_v32_to_v33,
            },
            34: {
                "description": t("cli.messages.migration_v34", default="Static analysis gap fix: create test_case_relations + test_runs tables (CREATE IF NOT EXISTS, idempotent)"),
                "func": _migrate_v33_to_v34,
            },
            35: {
                "description": t("cli.messages.migration_v35", default="task↔commit↔symbol triangle: add source_commit_hash column to task_symbol_changes + index (idempotent)"),
                "func": _migrate_v34_to_v35,
            },
            36: {
                "description": t("cli.messages.migration_v36", default="churn_analysis real line counts: add lines_added / lines_deleted columns to git_file_changes (idempotent)"),
                "func": _migrate_v35_to_v36,
            },
            37: {
                "description": t("cli.messages.migration_v37", default="L2 destructive git operations: create destructive_operations table (idempotent)"),
                "func": _migrate_v36_to_v37,
            },
            38: {
                "description": t("cli.messages.migration_v38", default="get_stats perf indexes: idx_symbols_kind_file + idx_symbols_depth_file_fn (partial) + ANALYZE"),
                "func": _migrate_v37_to_v38,
            },
            39: {
                "description": t("cli.messages.migration_v39", default="call_chain_up/down perf index: idx_call_versions_callee_current (partial) + ANALYZE"),
                "func": _migrate_v38_to_v39,
            },
            40: {
                "description": t("cli.messages.migration_v40", default="A14 incremental scan: add scan_id column to semgrep_findings + index (idempotent)"),
                "func": _migrate_v39_to_v40,
            },
            41: {
                "description": t("cli.messages.migration_v41", default="P1-2 cross_repo_deps dedup: add UNIQUE index on (source_ws, target_ws, source_hash, target_hash, dep_type) + dedup existing rows"),
                "func": _migrate_v40_to_v41,
            },
            42: {
                "description": t("cli.messages.migration_v42", default="Migration rollback config: create rollback_config table for Rust migration self-bootstrap (idempotent)"),
                "func": _migrate_v41_to_v42,
            },
            43: {
                "description": t("cli.messages.migration_v43", default="P1 multi-llm-contract-collaboration schema: 5 immutable event tables (task_contract_revisions/task_role_view_events/task_verdict_events/task_evidence_events/task_gate_decisions) + verifier_registry + verifier_revocation_records + evidence_retention_config (idempotent)"),
                "func": _migrate_v42_to_v43,
            },
            44: {
                "description": t("cli.messages.migration_v44", default="P2 artifact/interface dependency schema: 5 tables (task_dependencies/artifact_identities/interface_identities/interface_provider_selections/dependency_edges) + indexes (idempotent)"),
                "func": _migrate_v43_to_v44,
            },
            45: {
                "description": t("cli.messages.migration_v45", default="P3 Identity/attestation schema: 3 tables (action_identities/attestation_records/attestation_revocation_records) + 12 indexes (idempotent, Revocation_Mode CHECK compromised/rotated)"),
                "func": _migrate_v44_to_v45,
            },
            46: {
                "description": t("cli.messages.migration_v46", default="P4 assignment/lease schema: 3 tables (task_assignments/task_leases/task_lease_events) + partial UNIQUE index for single active lease per task+role (idempotent)"),
                "func": _migrate_v45_to_v46,
            },
            47: {
                "description": t("cli.messages.migration_v47", default="Windows daemon TaskCollabStore authoritative tables: task_events + agent_registrations + indexes (idempotent)"),
                "func": _migrate_v46_to_v47,
            },
            48: {
                "description": t("cli.messages.migration_v48", default="W2.3 P1-1 guardrail_findings workspace ownership: add workspace_id column + indexes, orphan unowned open rows (fail-closed, idempotent)"),
                "func": _migrate_v47_to_v48,
            },
            49: {
                "description": t("cli.messages.migration_v49", default="W2.3 P1-1 audit P0-1 fix: bump to v49 so stale-v48-stamped DBs (missing workspace_id column) self-heal via v48->v49 migration (idempotent)"),
                "func": _migrate_v48_to_v49,
            },
            50: {
                "description": t("cli.messages.migration_v50", default="Agent Identity + Role Contract: agent_registrations extended identity columns + role_contracts frozen contract table (idempotent)"),
                "func": _migrate_v49_to_v50,
            },
            51: {
                "description": t("cli.messages.migration_v51", default="Workspace runtime policy: self_bootstrap/standard deployment gate (idempotent)"),
                "func": _migrate_v50_to_v51,
            },
            52: {
                "description": t("cli.messages.migration_v52", default="Task-domain operation store: canonicalization_rule_sets/revocations registry + task_operation_ledger authority ledger + operation-params-c14n/v1 seed row (idempotent)"),
                "func": _migrate_v51_to_v52,
            },
            53: {
                "description": t("cli.messages.migration_v53", default="Task workspace authority binding: workspace_authority_captures + immutable task_workspace_bindings (idempotent, canonical DDL)"),
                "func": _migrate_v52_to_v53,
            },
            54: {
                "description": t("cli.messages.migration_v54", default="task_loop capability promotion authority ledger: task_loop_capability_promotion_events + workspace/request index (idempotent)"),
                "func": _migrate_v53_to_v54,
            },
            55: {
                "description": t("cli.messages.migration_v55", default="Role Contract lineage/c14n: role_contract_lineages + role_contract_revisions (idempotent)"),
                "func": _migrate_v54_to_v55,
            },
            56: {
                "description": t("cli.messages.migration_v56", default="step→Role Contract binding: task_step_role_contract_bindings + current/revision indexes (idempotent)"),
                "func": _migrate_v55_to_v56,
            },
            57: {
                "description": t("cli.messages.migration_v57", default="Verdict/Gate schema: verdict_normalization_rules/revocations + v57 provenance/normalization columns on task_contract_revisions/task_verdict_events/task_gate_decisions (idempotent)"),
                "func": _migrate_v56_to_v57,
            },
            58: {
                "description": t("cli.messages.migration_v58", default="Repair v53-v57 table/column drift: replay v52-v57 idempotent table/index/column creation (lossless)"),
                "func": _migrate_v57_to_v58,
            },
            59: {
                "description": t("cli.messages.migration_v59", default="task.supersede governance schema: supersede relations/events canonical + workspace/provenance/request/lease/fencing/evidence columns + indexes (idempotent, lossless ALTER ADD COLUMN for existing base tables)"),
                "func": _migrate_v58_to_v59,
            },
            60: {
                "description": t("cli.messages.migration_v60", default="A′ quality-gate hardening: task_quality_findings.severity column/index + Role Worker v60 compat tables (idempotent)"),
                "func": _migrate_v59_to_v60,
            },
            61: {
                "description": t("cli.messages.migration_v61", default="P3-4 raw-edge lookup index: partial index idx_calls_callee_name_raw on calls(callee_name) WHERE callee_id = 0 (idempotent)"),
                "func": _migrate_v60_to_v61,
            },
            62: {
                "description": t("cli.messages.migration_v62", default="SOP node model extension: task_steps node_type/gate_prompt/sub_task_id/reject_to_step_id/max_reworks/max_attempts/retry_strategy/attempt/rework_count/feedback/gate_result + change_audit attempt (idempotent, lossless ALTER ADD COLUMN)"),
                "func": _migrate_v61_to_v62,
            },
        }

    def _init_workspace(self):
        """初始化工作区：确保工作区存在，设置为活动工作区

        fail-closed 优先：显式 `workspace_root` 的项目先按 root_path 精确匹配，
        不静默绑定到其他项目遗留的全局 active workspace（“工作区身份混串”根因）；
        仅当没有显式 workspace_root 时才复用全局 active workspace。
        """
        # 有显式 workspace_root 时优先按 root_path 匹配（不借用其他项目的 active）
        row = None
        if self.workspace_root and os.path.isdir(self.workspace_root):
            cur = self.conn.execute(
                "SELECT * FROM workspaces WHERE root_path = ?",
                (norm_path(self.workspace_root),),
            )
            row = cur.fetchone()

        if row is None and not (self.workspace_root and os.path.isdir(self.workspace_root)):
            # 无显式 workspace_root：保留旧语义，复用全局 active workspace
            cur = self.conn.execute(
                "SELECT * FROM workspaces WHERE is_active = 1 ORDER BY id LIMIT 1"
            )
            row = cur.fetchone()

        if row:
            # 找到匹配工作区，设为活动（幂等）；保持全局 is_active 语义与 find-or-create 一致
            self.conn.execute(
                "UPDATE workspaces SET is_active = 1 WHERE id = ?",
                (row["id"],),
            )
            self.conn.commit()
            self.workspace_root = row["root_path"]
            self._ensure_self_bootstrap_policy(row)
            refreshed = self.conn.execute(
                "SELECT * FROM workspaces WHERE id = ?", (row["id"],)
            ).fetchone()
            self.active_workspace = dict(refreshed or row)
            return

        # 没有匹配/可复用的活动工作区：按 root_path **身份键**查找，找不到才创建。
        # 旧实现用 `WHERE name = ? OR root_path = ?`（查询侧 norm_path、写入侧
        # 原始 self.workspace_root），两侧格式不一致 ⇒ 同一目录反复注册成
        # ws1/ws5/ws6 多行；且 name 不是身份，`c:\...` 这类名字会绕过路径查重。
        workspace_name = get_default_workspace_name(self.workspace_root)
        target_key = workspace_identity_key(self.workspace_root)
        row = None
        for candidate in self.conn.execute("SELECT * FROM workspaces ORDER BY id"):
            if workspace_identity_key(candidate["root_path"] or "") == target_key:
                row = candidate
                break

        if row:
            # 已存在，设为活动
            self.conn.execute(
                "UPDATE workspaces SET is_active = 1 WHERE id = ?",
                (row["id"],),
            )
        else:
            # 不存在，创建新工作区（root_path 落库即用归一化后的规范形式）
            canonical_root = norm_path(os.path.realpath(os.path.abspath(self.workspace_root)))
            cur = self.conn.execute(
                "INSERT INTO workspaces (name, root_path, created_at, is_active, description) VALUES (?, ?, ?, 1, '')",
                (workspace_name, canonical_root, time.time()),
            )
            new_id = cur.lastrowid
            cur = self.conn.execute(
                "SELECT * FROM workspaces WHERE id = ?", (new_id,)
            )
            row = cur.fetchone()

        self.conn.commit()
        self._ensure_self_bootstrap_policy(row)
        refreshed = None
        if row:
            refreshed = self.conn.execute(
                "SELECT * FROM workspaces WHERE id = ?", (row["id"],)
            ).fetchone()
        self.active_workspace = dict(refreshed or row) if (refreshed or row) else None

    def _ensure_self_bootstrap_policy(self, workspace_row: Optional[sqlite3.Row]) -> None:
        """仅将 CallWarden 自身工作区标记为 self_bootstrap。

        外部项目和普通工作区保持 ``standard``；该判断基于包根目录及自举入口
        的稳定文件组合，不读取可由 Agent 临时修改的任务字段。
        """
        if not workspace_row or "runtime_policy" not in workspace_row.keys():
            return
        root = norm_path(workspace_row["root_path"] or "")
        project_root = norm_path(PROJECT_ROOT)
        is_self_bootstrap = (
            root == project_root
            and os.path.isfile(os.path.join(root, "AGENTS.md"))
            and os.path.isfile(os.path.join(root, "cw.py"))
        )
        desired = "self_bootstrap" if is_self_bootstrap else "standard"
        if workspace_row["runtime_policy"] == desired:
            return
        self.conn.execute(
            "UPDATE workspaces SET runtime_policy = ? WHERE id = ?",
            (desired, workspace_row["id"]),
        )
        self.conn.commit()

    def close(self):
        """关闭数据库连接，释放底层资源"""
        self.conn.close()
        # CI-DEBT 深水区正式修法后，Rust 侧 DB 访问一律「每次调用独立短连接 +
        # 写后温和 drain」（见 rust_ext/src/db_conn.rs）：默认 drain 为
        # wal_checkpoint(PASSIVE)（温和回写、不强制截断）；TRUNCATE / off 仅是
        # 诊断复现臂（CW_RUST_WAL_DRAIN=truncate / =off）显式开启时才发生。
        # 进程内不再持有长活连接，句柄随短连接 drop 即释放，无需额外清理。
        #
        # 历史注解（v3 时代）：当时 Linux 上 Python 侧用系统 libsqlite3、Rust 侧
        # 用 rusqlite 的 bundled SQLite，同进程两个不同的 SQLite 实现共享同一
        # -wal/-shm；POSIX fcntl 锁按进程分配 ⇒ 两实例互不排斥 ⇒ 撕裂页 ⇒
        # database disk image is malformed。上面这套防御机制（短连接 + 哨兵连接 +
        # wal_autocheckpoint=0 + open 期 PASSIVE checkpoint + 写后温和 drain）
        # 正是为防止 WAL 回收撕裂 Python 长连接的 -shm 视图而设。
        # v4 起 Linux 上 ext 改为链接系统 libsqlite3，与 Python 的 sqlite3 模块
        # 共用同一 .so / 同一 VFS / 同一 -shm ⇒ 双实例前提消失，这些防御在
        # Linux 上不再必需；但 Windows/macOS 的 Python ext 构建仍走 bundled，
        # 且 Linux 上系统 sqlite < 3.45（ubuntu-22.04 = 3.37.2）也会安全回退
        # bundled ⇒ 非上述情形仍是双实例（Windows 按句柄加锁免疫，macOS 撕裂面已由 CI 实证坐实）⇒ 机制保留在代码里。

    # --------------------------------------------------------------------
    # 工作区管理方法
    # --------------------------------------------------------------------

    def register_workspace(self, name: str, root_path: str, description: str = "") -> int:
        """注册新工作区

        Args:
            name: 工作区名称（唯一）
            root_path: 工作区根目录绝对路径
            description: 描述

        Returns:
            新工作区 ID
        """
        canonical_root = norm_path(os.path.realpath(os.path.abspath(root_path)))
        target_key = workspace_identity_key(canonical_root)

        # 查重按 root_path 身份键（realpath + 归一化），name 不参与身份判定：
        # 历史行可能以 `c:\...` 原始路径作 name，按 name 匹配会漏掉同目录重复行。
        for candidate in self.conn.execute("SELECT id, root_path FROM workspaces ORDER BY id"):
            if workspace_identity_key(candidate["root_path"] or "") == target_key:
                return candidate["id"]

        cur = self.conn.execute(
            "INSERT INTO workspaces (name, root_path, created_at, is_active, description) VALUES (?, ?, ?, 0, ?)",
            (name, canonical_root, time.time(), description),
        )
        self.conn.commit()
        return cur.lastrowid

    def list_workspaces(self) -> List[Dict]:
        """列出所有工作区"""
        cur = self.conn.execute(
            "SELECT * FROM workspaces ORDER BY is_active DESC, id ASC"
        )
        return [dict(row) for row in cur]

    def set_active_workspace(self, workspace_id_or_name) -> bool:
        """设置活动工作区

        Args:
            workspace_id_or_name: 工作区 ID（int）或名称（str）

        Returns:
            是否成功
        """
        if isinstance(workspace_id_or_name, int):
            cur = self.conn.execute(
                "SELECT * FROM workspaces WHERE id = ?",
                (workspace_id_or_name,),
            )
        else:
            cur = self.conn.execute(
                "SELECT * FROM workspaces WHERE name = ?",
                (workspace_id_or_name,),
            )

        row = cur.fetchone()
        if not row:
            return False

        # 优化：目标 workspace 已是 active 时跳过写操作，避免在锁竞争时被阻塞
        # （只读命令如 task list 也会经过这里，跳过 UPDATE 可避免被 MCP Server 写锁卡住）
        if row["is_active"] == 1:
            self.active_workspace = dict(row)
            self.workspace_root = row["root_path"]
            self.module_resolver, self.call_resolver = self._try_init_resolvers()
            return True

        # 取消其他工作区的活动状态
        self.conn.execute("UPDATE workspaces SET is_active = 0")
        self.conn.execute(
            "UPDATE workspaces SET is_active = 1 WHERE id = ?",
            (row["id"],),
        )
        self.conn.commit()

        self.active_workspace = dict(row)
        self.workspace_root = row["root_path"]
        self.module_resolver, self.call_resolver = self._try_init_resolvers()

        return True

    def get_active_workspace(self) -> Optional[Dict]:
        """获取当前活动工作区"""
        return self.active_workspace

    def delete_workspace(self, workspace_id_or_name) -> bool:
        """删除工作区（级联删除所有实例和版本）

        Args:
            workspace_id_or_name: 工作区 ID（int）或名称（str）

        Returns:
            是否成功
        """
        if isinstance(workspace_id_or_name, int):
            cur = self.conn.execute(
                "SELECT id FROM workspaces WHERE id = ?",
                (workspace_id_or_name,),
            )
        else:
            cur = self.conn.execute(
                "SELECT id FROM workspaces WHERE name = ?",
                (workspace_id_or_name,),
            )

        row = cur.fetchone()
        if not row:
            return False

        ws_id = row["id"]

        try:
            self.conn.execute("BEGIN")

            # 删除调用关系版本（通过 file_version_id -> file_instance_id）
            self.conn.execute("""
                DELETE FROM call_versions WHERE file_version_id IN (
                    SELECT fv.id FROM file_versions fv
                    JOIN file_instances fi ON fv.file_instance_id = fi.id
                    WHERE fi.workspace_id = ?
                )
            """, (ws_id,))

            # 删除文件-符号关联版本
            self.conn.execute("""
                DELETE FROM file_symbol_versions WHERE file_version_id IN (
                    SELECT fv.id FROM file_versions fv
                    JOIN file_instances fi ON fv.file_instance_id = fi.id
                    WHERE fi.workspace_id = ?
                )
            """, (ws_id,))

            # 删除文件版本
            self.conn.execute("""
                DELETE FROM file_versions WHERE file_instance_id IN (
                    SELECT id FROM file_instances WHERE workspace_id = ?
                )
            """, (ws_id,))

            # 删除 semgrep 结果
            self.conn.execute("""
                DELETE FROM semgrep_findings WHERE file_instance_id IN (
                    SELECT id FROM file_instances WHERE workspace_id = ?
                )
            """, (ws_id,))

            # 删除 semgrep 扫描记录
            self.conn.execute(
                "DELETE FROM semgrep_scans WHERE workspace_id = ?", (ws_id,))

            # 删除调用关系（引用 symbols，必须先于 symbols 删除）
            self.conn.execute("""
                DELETE FROM calls WHERE caller_id IN (
                    SELECT id FROM symbols WHERE file_instance_id IN (
                        SELECT id FROM file_instances WHERE workspace_id = ?
                    )
                )
            """, (ws_id,))

            # 删除符号（当前快照）
            self.conn.execute("""
                DELETE FROM symbols WHERE file_instance_id IN (
                    SELECT id FROM file_instances WHERE workspace_id = ?
                )
            """, (ws_id,))

            # 删除 git 关联记录（child→parent：symbol_changes/file_changes → commits）
            self.conn.execute("""
                DELETE FROM git_symbol_changes WHERE commit_hash IN (
                    SELECT commit_hash FROM git_commits WHERE workspace_id = ?
                )
            """, (ws_id,))
            self.conn.execute("""
                DELETE FROM git_file_changes WHERE commit_hash IN (
                    SELECT commit_hash FROM git_commits WHERE workspace_id = ?
                ) OR file_instance_id IN (
                    SELECT id FROM file_instances WHERE workspace_id = ?
                )
            """, (ws_id, ws_id))
            self.conn.execute(
                "DELETE FROM git_commits WHERE workspace_id = ?", (ws_id,))

            # 删除归档元数据（引用 file_instances / workspaces）
            self.conn.execute(
                "DELETE FROM archived_files WHERE workspace_id = ?", (ws_id,))

            # GC 审计保留，只解除已删除 workspace 的归属（workspace_id 允许 NULL）
            self.conn.execute(
                "UPDATE gc_runs SET workspace_id = NULL WHERE workspace_id = ?",
                (ws_id,))

            # workspace 作用域的运行/审计表：workspace_id NOT NULL 且无级联，
            # 不删会让 DELETE FROM workspaces 触发 FK 失败（工作区删不掉、继续留孤儿）
            self.conn.execute(
                "DELETE FROM destructive_operations WHERE workspace_id = ?", (ws_id,))
            self.conn.execute(
                "DELETE FROM gc_policies WHERE workspace_id = ?", (ws_id,))
            self.conn.execute(
                "DELETE FROM workspace_scan_runs WHERE workspace_id = ?", (ws_id,))

            # 全局审计账本：只解除归属，保留记录
            self.conn.execute(
                "UPDATE token_savings_ledger SET workspace_id = NULL "
                "WHERE workspace_id = ?", (ws_id,))
            self.conn.execute(
                "UPDATE file_edit_audit SET workspace_id = NULL "
                "WHERE workspace_id = ?", (ws_id,))

            # 删除文件实例
            self.conn.execute(
                "DELETE FROM file_instances WHERE workspace_id = ?", (ws_id,))

            # 删除工作区
            self.conn.execute("DELETE FROM workspaces WHERE id = ?", (ws_id,))

            self.conn.commit()

            # 如果删除的是活动工作区，清除活动状态
            if self.active_workspace and self.active_workspace.get("id") == ws_id:
                self.active_workspace = None

            return True
        except Exception as e:
            self.conn.rollback()
            print(t("cli.messages.db_base_delete_workspace_failed", error=e))
            return False

    # --------------------------------------------------------------------
    # 完整构建流程
    # --------------------------------------------------------------------

    def _get_active_workspace_id(self) -> int:
        """获取当前活动工作区 ID（fail-closed：无 active workspace 时抛错）。

        旧实现无 active workspace 时回退到 workspace `1`，在多 workspace 单库中会把
        查询/任务归属错配到其他项目（“工作区身份混串”根因）。生产路径必须显式
        指定 workspace，不得静默回退。
        """
        if self.active_workspace and self.active_workspace.get("id"):
            return int(self.active_workspace["id"])
        raise RuntimeError(
            "没有 active workspace，拒绝推导 workspace_id（fail-closed）；"
            "必须显式指定 workspace / workspace_root，禁止回退到 workspace 1"
        )
