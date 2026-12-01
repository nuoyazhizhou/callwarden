//! 旧数据根迁移清单（tasks.md 3.3 / Requirements 11.5、design §8.1 阶段 1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 1 与
//! Requirements 11.5：
//!
//! - WHEN stage 1 starts, THE Migration_Tool SHALL read the legacy
//!   `C:\var\lib\callwarden` directory and produce a migration inventory of its
//!   contents.
//!
//! 语义边界：
//! - 清单是**只读事实**：只做 `symlink_metadata` / 读取文件字节，绝不写旧数据根；
//! - 旧根不存在不是错误，返回 `exists = false` 的空清单（Windows 默认数据根改到
//!   `%USERPROFILE%\.callwarden\daemon` 后，旧根可能本就不存在）；
//! - 不跟随符号链接（避免环与越界），符号链接按 `kind = symlink` 记录；
//! - `entries` 按 `rel_path` 升序，保证同内容清单可逐字节复现。

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 旧数据根（Windows 历史默认值，design §5.5 / F-04）。
pub const LEGACY_DATA_ROOT: &str = r"C:\var\lib\callwarden";

/// 清单条目类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LegacyEntryKind {
    /// 普通文件
    File,
    /// 目录
    Dir,
    /// 符号链接（不跟随）
    Symlink,
    /// 其他（设备、管道等）
    Other,
}

/// 单个条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyEntry {
    /// 相对旧根的路径，分隔符统一为 `/`
    pub rel_path: String,
    /// 条目类别
    pub kind: LegacyEntryKind,
    /// 字节数（目录为 0）
    pub size: u64,
    /// 修改时间（Unix 秒；不可用时为 0）
    pub modified_unix: i64,
    /// 文件内容 SHA-256（小写 hex；非普通文件为 `None`）
    pub sha256: Option<String>,
}

/// 旧数据根内容清单。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyRootInventory {
    /// 旧根绝对路径（字符串形式，便于证据落档）
    pub root: String,
    /// 旧根是否存在
    pub exists: bool,
    /// 清单生成时间（Unix 秒）
    pub generated_at: i64,
    /// 文件总数
    pub total_files: u64,
    /// 文件总字节数
    pub total_bytes: u64,
    /// 条目（按 `rel_path` 升序）
    pub entries: Vec<LegacyEntry>,
}

/// 清单错误。
#[derive(Debug, thiserror::Error)]
pub enum LegacyInventoryError {
    /// 读取目录条目失败
    #[error("读取旧数据根失败: {path}: {source}")]
    ReadDir {
        /// 出错路径
        path: PathBuf,
        /// 底层 IO 错误
        #[source]
        source: std::io::Error,
    },
    /// 读取文件内容失败
    #[error("读取旧数据根文件失败: {path}: {source}")]
    ReadFile {
        /// 出错文件
        path: PathBuf,
        /// 底层 IO 错误
        #[source]
        source: std::io::Error,
    },
    /// 清单写入失败
    #[error("清单写入失败: {path}: {source}")]
    Write {
        /// 输出路径
        path: PathBuf,
        /// 底层 IO 错误
        #[source]
        source: std::io::Error,
    },
}

/// 生成旧数据根内容清单。
///
/// 根不存在时返回 `exists = false` 的空清单；根存在但不是目录时报 `ReadDir`。
pub fn inventory(root: &Path) -> Result<LegacyRootInventory, LegacyInventoryError> {
    let mut snapshot = LegacyRootInventory {
        root: root.to_string_lossy().to_string(),
        exists: root.is_dir(),
        generated_at: super::super::data_root::now_unix_secs(),
        total_files: 0,
        total_bytes: 0,
        entries: Vec::new(),
    };
    if !snapshot.exists {
        return Ok(snapshot);
    }

    let mut pending: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let read = std::fs::read_dir(&dir).map_err(|source| LegacyInventoryError::ReadDir {
            path: dir.clone(),
            source,
        })?;
        for item in read {
            let item = item.map_err(|source| LegacyInventoryError::ReadDir {
                path: dir.clone(),
                source,
            })?;
            let path = item.path();
            let meta = std::fs::symlink_metadata(&path).map_err(|source| {
                LegacyInventoryError::ReadDir {
                    path: path.clone(),
                    source,
                }
            })?;
            let file_type = meta.file_type();
            let kind = if file_type.is_symlink() {
                LegacyEntryKind::Symlink
            } else if file_type.is_dir() {
                LegacyEntryKind::Dir
            } else if file_type.is_file() {
                LegacyEntryKind::File
            } else {
                LegacyEntryKind::Other
            };

            let size = if kind == LegacyEntryKind::File {
                meta.len()
            } else {
                0
            };
            let sha256 = if kind == LegacyEntryKind::File {
                Some(sha256_file(&path)?)
            } else {
                None
            };

            if kind == LegacyEntryKind::Dir {
                pending.push(path.clone());
            } else if kind == LegacyEntryKind::File {
                snapshot.total_files += 1;
                snapshot.total_bytes = snapshot.total_bytes.saturating_add(size);
            }

            snapshot.entries.push(LegacyEntry {
                rel_path: relative_slash(root, &path),
                kind,
                size,
                modified_unix: modified_unix(&meta),
                sha256,
            });
        }
    }

    snapshot.entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(snapshot)
}

/// 生成清单并写入 JSON 文件（父目录自动创建）。
pub fn write_inventory(
    snapshot: &LegacyRootInventory,
    out_path: &Path,
) -> Result<PathBuf, LegacyInventoryError> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| LegacyInventoryError::Write {
                path: out_path.to_path_buf(),
                source,
            })?;
        }
    }
    let body = serde_json::to_string_pretty(snapshot).expect("LegacyRootInventory 可序列化");
    std::fs::write(out_path, body + "\n").map_err(|source| LegacyInventoryError::Write {
        path: out_path.to_path_buf(),
        source,
    })?;
    Ok(out_path.to_path_buf())
}

/// 相对路径转 `/` 分隔（Windows 下统一分隔符，便于证据跨平台比对）。
fn relative_slash(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 修改时间转 Unix 秒；早于 epoch 或不可用时返回 0。
fn modified_unix(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 流式计算文件 SHA-256（常量内存，不整文件读入）。
fn sha256_file(path: &Path) -> Result<String, LegacyInventoryError> {
    let mut file = std::fs::File::open(path).map_err(|source| LegacyInventoryError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|source| LegacyInventoryError::ReadFile {
                path: path.to_path_buf(),
                source,
            })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_root_is_not_an_error() {
        let dir = tempfile::tempdir().expect("临时目录");
        let missing = dir.path().join("legacy-root-does-not-exist");
        let snapshot = inventory(&missing).expect("缺失根不应报错");
        assert!(!snapshot.exists);
        assert!(snapshot.entries.is_empty());
        assert_eq!(snapshot.total_files, 0);
    }

    #[test]
    fn inventories_files_dirs_and_symlinks_sorted() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("legacy");
        std::fs::create_dir_all(root.join("nested")).expect("建目录");
        std::fs::write(root.join("registry.db"), b"abc").expect("写文件");
        std::fs::write(root.join("nested/cas.db"), b"hello").expect("写文件");

        let snapshot = inventory(&root).expect("生成清单");
        assert!(snapshot.exists);
        assert_eq!(snapshot.total_files, 2);
        assert_eq!(snapshot.total_bytes, 8);

        let paths: Vec<&str> = snapshot
            .entries
            .iter()
            .map(|e| e.rel_path.as_str())
            .collect();
        let mut sorted = paths.clone();
        sorted.sort_unstable();
        assert_eq!(paths, sorted, "entries 必须按 rel_path 升序");

        assert!(snapshot
            .entries
            .iter()
            .any(|e| e.rel_path == "nested" && e.kind == LegacyEntryKind::Dir));
        let registry = snapshot
            .entries
            .iter()
            .find(|e| e.rel_path == "registry.db")
            .expect("registry.db 条目");
        assert_eq!(registry.size, 3);
        // sha256("abc")
        assert_eq!(
            registry.sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

    #[test]
    fn write_inventory_creates_parent_and_roundtrips() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("legacy");
        std::fs::create_dir_all(&root).expect("建目录");
        std::fs::write(root.join("cas.db"), b"x").expect("写文件");
        let snapshot = inventory(&root).expect("生成清单");
        let out = dir.path().join("evidence/legacy-inventory.json");
        write_inventory(&snapshot, &out).expect("写清单");
        let raw = std::fs::read_to_string(&out).expect("读清单");
        let parsed: LegacyRootInventory = serde_json::from_str(&raw).expect("解析清单");
        assert_eq!(parsed, snapshot);
    }
}
