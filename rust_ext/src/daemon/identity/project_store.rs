//! governance.db 的 project 定义存储（design §5.1，Req 5.7；任务 14.2）。
//!
//! # 职责
//!
//! - `projects`：用户命名的 Repo 集合，定义跨仓库调用解析范围（design L45）；
//! - `project_members`：成员 repo 与 `ref_selector`（解析时选哪个 snapshot）；
//! - [`RefSelector`]：`workspace:<id>` | `ref:<name>` | `commit:<sha>` 三种引用
//!   形态的严格解析与规范化序列化（design L617）。
//!
//! # 语义边界
//!
//! - **project 重名**：幂等返回已有行（`created=false`），不产生第二行
//!   （`projects.name` UNIQUE；与 [`register_workspace`] 的幂等刷新语义一致）；
//! - **成员重复**：同 `(project_id, repo_id)` 再次添加更新 `ref_selector`
//!   （upsert），保持 PRIMARY KEY 恰一行；
//! - **引用存在性**：本模块只校验 `project_id` / `repo_id` 行存在（SQLite 默认
//!   不启用外键，写入前显式 fail-closed）；`ref_selector` 指向的 workspace /
//!   ref / commit 是否可达属解析期语义，由 ScopeResolver（任务 15.1）负责，
//!   这里只做形态校验；
//! - **ref_selector 严格契约**（design L617 三形态，其余输入一律
//!   `E_PROJECT_REF_SELECTOR_INVALID` fail-closed）：
//!   - `workspace:<id>`：十进制正整数 workspace id（无前导零/加号）；
//!   - `ref:<name>`：非空、不含空白与控制字符的 git ref 名（短名或
//!     `refs/...` 全名均可）；
//!   - `commit:<sha>`：40（sha1）或 64（sha256）位十六进制全 hash，
//!     解析时统一小写规范化。
//!
//! [`register_workspace`]: super::register_workspace

use std::fmt;

use rusqlite::{params, Connection, OptionalExtension};

/// governance.db project 存储读写失败（建表缺失、约束冲突等数据库错误）。
pub const E_PROJECT_STORE_FAILED: &str = "E_PROJECT_STORE_FAILED";
/// project 名称为空或全空白。
pub const E_PROJECT_NAME_REQUIRED: &str = "E_PROJECT_NAME_REQUIRED";
/// 指定的 project_id 不存在。
pub const E_PROJECT_NOT_FOUND: &str = "E_PROJECT_NOT_FOUND";
/// 指定的 repo_id 在 repos 表不存在。
pub const E_PROJECT_REPO_NOT_FOUND: &str = "E_PROJECT_REPO_NOT_FOUND";
/// ref_selector 不符合三种合法形态之一。
pub const E_PROJECT_REF_SELECTOR_INVALID: &str = "E_PROJECT_REF_SELECTOR_INVALID";

/// project 存储错误：稳定错误码 + 人类可读消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectStoreError {
    code: &'static str,
    message: String,
}

impl ProjectStoreError {
    /// 稳定错误码（`E_PROJECT_*`）。
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// 人类可读消息。
    pub fn message(&self) -> &str {
        &self.message
    }

    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn db(err: rusqlite::Error) -> Self {
        Self::new(
            E_PROJECT_STORE_FAILED,
            format!("governance.db project store failed: {err}"),
        )
    }
}

impl fmt::Display for ProjectStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProjectStoreError {}

/// 成员引用形态（design L617）：解析时选哪个 snapshot。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefSelector {
    /// `workspace:<id>`：取该 workspace 视图的 live overlay
    Workspace(i64),
    /// `ref:<name>`：解析 ref 指向的 commit
    Ref(String),
    /// `commit:<sha>`：直接指定 commit（小写规范化）
    Commit(String),
}

impl RefSelector {
    /// 严格解析 `ref_selector` 字符串；不符合三形态时 fail-closed。
    pub fn parse(raw: &str) -> Result<Self, ProjectStoreError> {
        let invalid = |detail: String| {
            ProjectStoreError::new(
                E_PROJECT_REF_SELECTOR_INVALID,
                format!("ref_selector {raw:?} 非法: {detail}"),
            )
        };
        let (kind, value) = raw
            .split_once(':')
            .ok_or_else(|| invalid("缺少 ':' 前缀分隔".to_string()))?;
        match kind {
            "workspace" => {
                let id: i64 = value
                    .parse()
                    .map_err(|_| invalid("workspace id 必须是十进制整数".to_string()))?;
                if id <= 0 {
                    return Err(invalid("workspace id 必须为正整数".to_string()));
                }
                if value != id.to_string() {
                    return Err(invalid("workspace id 不允许前导零或加号".to_string()));
                }
                Ok(RefSelector::Workspace(id))
            }
            "ref" => {
                if value.is_empty() {
                    return Err(invalid("ref 名不能为空".to_string()));
                }
                if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
                    return Err(invalid("ref 名不能含空白或控制字符".to_string()));
                }
                Ok(RefSelector::Ref(value.to_string()))
            }
            "commit" => {
                let len = value.len();
                if len != 40 && len != 64 {
                    return Err(invalid(
                        "commit sha 必须是 40（sha1）或 64（sha256）位十六进制全 hash".to_string(),
                    ));
                }
                if !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid("commit sha 只能含十六进制字符".to_string()));
                }
                Ok(RefSelector::Commit(value.to_ascii_lowercase()))
            }
            _ => Err(invalid(format!(
                "前缀必须是 workspace/ref/commit，收到 {kind:?}"
            ))),
        }
    }

    /// 规范化字符串形态（与 [`RefSelector::parse`] 互为往返）。
    pub fn as_str(&self) -> String {
        match self {
            RefSelector::Workspace(id) => format!("workspace:{id}"),
            RefSelector::Ref(name) => format!("ref:{name}"),
            RefSelector::Commit(sha) => format!("commit:{sha}"),
        }
    }
}

impl fmt::Display for RefSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.as_str())
    }
}

/// 一行 project 定义。
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectRecord {
    /// `projects.project_id`
    pub project_id: i64,
    /// 用户命名（UNIQUE）
    pub name: String,
    /// 创建时刻（unix 秒，浮点）
    pub created_at: f64,
}

/// [`create_project`] 的结果：记录 + 本次是否新插入。
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectUpsert {
    /// project 行（重名时为已有行）
    pub project: ProjectRecord,
    /// 本次是否新插入（false = 幂等命中已有行）
    pub created: bool,
}

/// 一行成员定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMemberRecord {
    /// `project_members.project_id`
    pub project_id: i64,
    /// `project_members.repo_id`
    pub repo_id: i64,
    /// 规范化 ref_selector 字符串
    pub ref_selector: String,
}

/// unix 时间戳（秒，浮点）。与 [`register_workspace`] 同款本地实现，
/// 不跨模块暴露。
fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or_default()
}

/// 创建 project（按 name 幂等：重名返回已有行，不产生第二行）。
///
/// 名称先 trim 再入库（`" foo "` 存为 `"foo"`）；空白名 fail-closed。
pub fn create_project(conn: &Connection, name: &str) -> Result<ProjectUpsert, ProjectStoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ProjectStoreError::new(
            E_PROJECT_NAME_REQUIRED,
            "project 名称不能为空或全空白",
        ));
    }
    let existing = conn
        .query_row(
            "SELECT project_id, name, created_at FROM projects WHERE name = ?1",
            params![trimmed],
            |row| {
                Ok(ProjectRecord {
                    project_id: row.get(0)?,
                    name: row.get(1)?,
                    created_at: row.get(2)?,
                })
            },
        )
        .optional()
        .map_err(ProjectStoreError::db)?;
    if let Some(project) = existing {
        return Ok(ProjectUpsert {
            project,
            created: false,
        });
    }
    let now = unix_now();
    conn.execute(
        "INSERT INTO projects (name, created_at) VALUES (?1, ?2)",
        params![trimmed, now],
    )
    .map_err(ProjectStoreError::db)?;
    let project = ProjectRecord {
        project_id: conn.last_insert_rowid(),
        name: trimmed.to_string(),
        created_at: now,
    };
    Ok(ProjectUpsert {
        project,
        created: true,
    })
}

/// 为 project 添加成员 repo（同 `(project_id, repo_id)` 幂等 upsert）。
///
/// 写入前显式校验 project 与 repo 行存在（SQLite 默认不启用外键）；
/// `ref_selector` 先经 [`RefSelector::parse`] 形态校验后以规范化形式入库。
pub fn add_project_member(
    conn: &Connection,
    project_id: i64,
    repo_id: i64,
    selector: &RefSelector,
) -> Result<ProjectMemberRecord, ProjectStoreError> {
    let selector_str = selector.as_str();
    let project_exists = conn
        .query_row(
            "SELECT 1 FROM projects WHERE project_id = ?1",
            params![project_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(ProjectStoreError::db)?;
    if project_exists.is_none() {
        return Err(ProjectStoreError::new(
            E_PROJECT_NOT_FOUND,
            format!("project_id {project_id} 不存在"),
        ));
    }
    let repo_exists = conn
        .query_row(
            "SELECT 1 FROM repos WHERE repo_id = ?1",
            params![repo_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(ProjectStoreError::db)?;
    if repo_exists.is_none() {
        return Err(ProjectStoreError::new(
            E_PROJECT_REPO_NOT_FOUND,
            format!("repo_id {repo_id} 不存在于 repos"),
        ));
    }
    let updated = conn
        .execute(
            "UPDATE project_members SET ref_selector = ?3
             WHERE project_id = ?1 AND repo_id = ?2",
            params![project_id, repo_id, selector_str],
        )
        .map_err(ProjectStoreError::db)?;
    if updated == 0 {
        conn.execute(
            "INSERT INTO project_members (project_id, repo_id, ref_selector) VALUES (?1, ?2, ?3)",
            params![project_id, repo_id, selector_str],
        )
        .map_err(ProjectStoreError::db)?;
    }
    Ok(ProjectMemberRecord {
        project_id,
        repo_id,
        ref_selector: selector_str,
    })
}

/// 列出全部 project（按 project_id 升序）。
pub fn list_projects(conn: &Connection) -> Result<Vec<ProjectRecord>, ProjectStoreError> {
    let mut stmt = conn
        .prepare("SELECT project_id, name, created_at FROM projects ORDER BY project_id")
        .map_err(ProjectStoreError::db)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ProjectRecord {
                project_id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })
        .map_err(ProjectStoreError::db)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(ProjectStoreError::db)
}

/// 列出某 project 的全部成员（按 repo_id 升序）；project 不存在时为空集。
pub fn list_project_members(
    conn: &Connection,
    project_id: i64,
) -> Result<Vec<ProjectMemberRecord>, ProjectStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT project_id, repo_id, ref_selector FROM project_members
             WHERE project_id = ?1 ORDER BY repo_id",
        )
        .map_err(ProjectStoreError::db)?;
    let rows = stmt
        .query_map(params![project_id], |row| {
            Ok(ProjectMemberRecord {
                project_id: row.get(0)?,
                repo_id: row.get(1)?,
                ref_selector: row.get(2)?,
            })
        })
        .map_err(ProjectStoreError::db)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(ProjectStoreError::db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        create_governance_schema(&conn).expect("governance schema");
        conn
    }

    /// 插入一行最小 git repo（owner 固定测试值），返回 repo_id。
    fn insert_repo(conn: &Connection, identity_key: &str) -> i64 {
        conn.execute(
            "INSERT INTO repos (kind, identity_key, owner_key, created_at)
             VALUES ('git', ?1, 'test-owner', 1.0)",
            params![identity_key],
        )
        .expect("insert repo");
        conn.last_insert_rowid()
    }

    const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";
    const SHA1_B: &str = "fedcba9876543210fedcba9876543210fedcba98";
    const SHA256_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn ref_selector_roundtrip_all_three_forms() {
        for raw in [
            format!("workspace:42"),
            format!("ref:refs/heads/main"),
            format!("ref:feature/x"),
            format!("commit:{SHA1_A}"),
            format!("commit:{SHA256_A}"),
        ] {
            let parsed = RefSelector::parse(&raw).expect("合法形态应解析成功");
            assert_eq!(parsed.as_str(), raw, "parse→as_str 应往返一致: {raw}");
        }
        assert_eq!(
            RefSelector::parse("workspace:42").unwrap(),
            RefSelector::Workspace(42)
        );
        assert_eq!(
            RefSelector::parse("ref:refs/heads/main").unwrap(),
            RefSelector::Ref("refs/heads/main".to_string())
        );
        assert_eq!(
            RefSelector::parse(&format!("commit:{SHA1_A}")).unwrap(),
            RefSelector::Commit(SHA1_A.to_string())
        );
    }

    #[test]
    fn ref_selector_rejects_malformed_inputs() {
        let bad = [
            "",
            "workspace",
            "workspace:",
            "workspace:0",
            "workspace:-3",
            "workspace:abc",
            "workspace:+5",
            "workspace:042",
            "ref:",
            "ref:has space",
            "ref:has\ttab",
            "commit",
            "commit:",
            "commit:0123456789abcdef",  // 16 位，长度错
            "commit:0123456789abcdefg", // 非 hex
            "snapshot:1",               // 未知前缀
        ];
        for raw in bad {
            let err = RefSelector::parse(raw).expect_err("非法输入应被拒绝");
            assert_eq!(err.code(), E_PROJECT_REF_SELECTOR_INVALID, "raw={raw:?}");
        }
    }

    #[test]
    fn commit_sha_is_normalized_to_lowercase() {
        let upper = format!("commit:{}", SHA1_A.to_ascii_uppercase());
        let parsed = RefSelector::parse(&upper).expect("大写 hex 应解析成功");
        assert_eq!(
            parsed,
            RefSelector::Commit(SHA1_A.to_string()),
            "sha 小写规范化"
        );
        assert_eq!(parsed.as_str(), format!("commit:{SHA1_A}"));
    }

    #[test]
    fn create_project_inserts_and_is_idempotent_by_name() {
        let conn = setup_conn();
        let first = create_project(&conn, "monorepo-suite").expect("首次创建");
        assert!(first.created);
        assert_eq!(first.project.name, "monorepo-suite");

        let again = create_project(&conn, "monorepo-suite").expect("重名幂等");
        assert!(!again.created);
        assert_eq!(again.project.project_id, first.project.project_id);
        assert_eq!(again.project.created_at, first.project.created_at);

        // trim 语义：空白包裹的名与裸名命中同一行
        let padded = create_project(&conn, "  monorepo-suite  ").expect("trim 幂等");
        assert!(!padded.created);
        assert_eq!(padded.project.project_id, first.project.project_id);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 1, "重名不产生第二行");
    }

    #[test]
    fn create_project_rejects_blank_name() {
        let conn = setup_conn();
        for name in ["", "   ", "\t\n"] {
            let err = create_project(&conn, name).expect_err("空白名应被拒绝");
            assert_eq!(err.code(), E_PROJECT_NAME_REQUIRED, "name={name:?}");
        }
    }

    #[test]
    fn add_member_requires_existing_project_and_repo() {
        let conn = setup_conn();
        let selector = RefSelector::Ref("main".to_string());

        let err = add_project_member(&conn, 999, 1, &selector).expect_err("project 缺失");
        assert_eq!(err.code(), E_PROJECT_NOT_FOUND);

        let upsert = create_project(&conn, "p").expect("创建 project");
        let err = add_project_member(&conn, upsert.project.project_id, 999, &selector)
            .expect_err("repo 缺失");
        assert_eq!(err.code(), E_PROJECT_REPO_NOT_FOUND);
    }

    #[test]
    fn add_member_upserts_ref_selector_on_same_repo() {
        let conn = setup_conn();
        let repo_id = insert_repo(&conn, "repo-a");
        let upsert = create_project(&conn, "p").expect("创建 project");
        let pid = upsert.project.project_id;

        add_project_member(&conn, pid, repo_id, &RefSelector::Ref("main".to_string()))
            .expect("首次添加");
        add_project_member(&conn, pid, repo_id, &RefSelector::Workspace(7))
            .expect("重复添加应 upsert");

        let members = list_project_members(&conn, pid).expect("读取成员");
        assert_eq!(members.len(), 1, "PRIMARY KEY 保证恰一行");
        assert_eq!(members[0].ref_selector, "workspace:7", "后者覆盖前者");

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM project_members", [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 1);
    }

    #[test]
    fn list_projects_and_members_roundtrip() {
        let conn = setup_conn();
        let repo_a = insert_repo(&conn, "repo-a");
        let repo_b = insert_repo(&conn, "repo-b");
        let repo_c = insert_repo(&conn, "repo-c");

        let p1 = create_project(&conn, "suite-one")
            .expect("p1")
            .project
            .project_id;
        let p2 = create_project(&conn, "suite-two")
            .expect("p2")
            .project
            .project_id;

        add_project_member(&conn, p1, repo_b, &RefSelector::Workspace(11)).expect("成员 b");
        add_project_member(
            &conn,
            p1,
            repo_a,
            &RefSelector::Ref("refs/heads/main".to_string()),
        )
        .expect("成员 a");
        add_project_member(&conn, p1, repo_c, &RefSelector::Commit(SHA1_B.to_string()))
            .expect("成员 c");

        let members = list_project_members(&conn, p1).expect("读取 p1 成员");
        assert_eq!(members.len(), 3);
        assert_eq!(members[0].repo_id, repo_a, "按 repo_id 升序");
        assert_eq!(members[0].ref_selector, "ref:refs/heads/main");
        assert_eq!(members[1].ref_selector, "workspace:11");
        assert_eq!(members[2].ref_selector, format!("commit:{SHA1_B}"));

        assert!(
            list_project_members(&conn, p2)
                .expect("p2 无成员")
                .is_empty(),
            "无成员 project 应返回空集"
        );
        assert!(
            list_project_members(&conn, 999)
                .expect("不存在 project 返回空集")
                .is_empty(),
            "不存在的 project 语义上是空集，不报错"
        );

        let projects = list_projects(&conn).expect("读取 projects");
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0].name, "suite-one");
        assert_eq!(projects[1].name, "suite-two");
    }
}
