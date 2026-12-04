//! S3（ADR-S3）：graph.db 独立图谱库存储层。
//!
//! graph.db 与治理库（callwarden.db）物理分离：K 层（repo/snapshot/blob 图谱，
//! design §5.6 的 12 张表）与 H 层（历史数据迁移目标，11 张表，旧 FK 全部降级为
//! 值引用）。全库零外键是唯一不变量（Req 4.6），以 content_hash/symbol_hash 为
//! 连接键（design B2 规则）。

pub mod batch_writer;
pub mod blob_store;
pub mod data_class_guard;
pub mod gc;
pub mod overlay;
pub mod schema;
pub mod scope_resolver;
pub mod snapshot_git;
pub mod snapshot_plain;
pub mod view_api;
pub mod view_paths;
pub mod workspace_view;

pub use batch_writer::{BatchReport, BatchWriter, BatchWriterError, DEFAULT_MAX_BATCH_MS};
pub use blob_store::{BlobStore, BlobStoreError, BlobSymbol, ParseOutcome};
pub use data_class_guard::{
    classify_repo_data_class, ensure_indexable, ensure_indexable_for_daemon, DataClassGuardError,
    RepoDataClass, E_REPO_NOT_PRODUCTION, TESTCODE_DIR,
};
pub use gc::{gc_unreferenced_blobs, BlobGcError, GcReport};
pub use overlay::{refresh_overlay, OverlayError, OverlayRefresh};
pub use schema::{
    ensure_graph_schema, existing_tables, GraphSchemaError, GRAPH_K_TABLES, H_LAYER_TABLES,
};
pub use scope_resolver::{
    compute_scope_key, mark_scope_stale, open_scope, resolve_scope, resolve_scope_members,
    scope_members, ResolveReport, ScopeHandle, ScopeResolverError, CONFIDENCE_EXACT,
    CONFIDENCE_IMPORT_RESOLVED, CONFIDENCE_NAME_ONLY, E_SCOPE_INVALID, E_SCOPE_NOT_FOUND,
    E_SCOPE_RESOLVE_FAILED, SCOPE_KIND_PROJECT, SCOPE_KIND_SNAPSHOT, SCOPE_KIND_WORKSPACE_LIVE,
    TOP_LEVEL_CALLER_LOCAL_ID,
};
pub use snapshot_git::{build_snapshot, SnapshotBuild, SnapshotGitError, CANON_RULES_VERSION};
pub use snapshot_plain::{build_plain_snapshot, SnapshotPlainError};
pub use view_api::{view_files, ParsedBlob, ViewApiError, ViewFileEntry};
pub use view_paths::{derive_module_path, derive_symbol_view_name, qualify_symbol};
pub use workspace_view::{files_of, WorkspaceFile, WorkspaceViewError};
