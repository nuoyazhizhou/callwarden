//! 阶段 5 前置检查（tasks.md 23.1 / Requirements 14.7）
//!
//! Requirement 14.7：`WHEN the evaluation starts, THE project SHALL have completed
//! stage 3 and the diagnostics of Requirement 13.` 本模块把这条约束做成可执行检查，
//! 在跑任何基准之前 fail-closed：
//!
//! 1. **阶段 3 已完成**：检查点证据
//!    `.design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md`
//!    存在，且包含「阶段 3 检查点关闭」结论行与 `PASS` 判定（任务 18 已于 2026-12-06
//!    closed，5/6 PASS + #6 移交 CG-D3）；
//! 2. **需求 13 的诊断结论已记录**：`docs/design/perf-diagnosis-baseline.md` 存在，
//!    且包含诊断方法章节（`TimingReport`、定性判据）与待测项分类。
//!
//! 两项任一缺失都返回 [`STAGE5_PREREQ_ERROR`]（`E_STAGE5_PREREQ_MISSING`），并逐项
//! 列出缺失原因——**不允许**「没找到就当通过」。
//!
//! 本模块只读文件，不写数据库、不访问 daemon。

use std::fmt;
use std::path::{Path, PathBuf};

/// 前置条件不满足时的错误码（与 design §8.1 的 fail-closed 命名一致）
pub const STAGE5_PREREQ_ERROR: &str = "E_STAGE5_PREREQ_MISSING";

/// 阶段 3 检查点证据（相对仓库根）
pub const STAGE3_EVIDENCE_REL: &str =
    ".design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md";

/// 需求 13 诊断结论文档（相对仓库根）
pub const DIAGNOSTICS_DOC_REL: &str = "docs/design/perf-diagnosis-baseline.md";

/// 阶段 3 证据里代表「检查点已关闭」的结论行
const STAGE3_CLOSED_MARKERS: [&str; 2] = ["阶段 3 检查点关闭", "任务 18 已 closed"];

/// 阶段 3 证据里至少出现一次的验收判定
const STAGE3_VERDICT_MARKER: &str = "PASS";

/// 诊断文档必须出现的章节标记（能力清单 + 判据）
const DIAGNOSTICS_MARKERS: [&str; 3] = [
    "性能诊断基线与待测项分类",
    "TimingReport",
    "定性判据",
];

/// 前置检查报告（成功时返回，供证据文档引用）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreconditionReport {
    /// 仓库根
    pub workspace_root: PathBuf,
    /// 阶段 3 检查点证据的绝对路径
    pub stage3_evidence: PathBuf,
    /// 需求 13 诊断文档的绝对路径
    pub diagnostics_doc: PathBuf,
    /// 已通过的检查项（人类可读）
    pub satisfied: Vec<String>,
}

/// 前置条件不满足
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreconditionError {
    /// 固定错误码 [`STAGE5_PREREQ_ERROR`]
    pub code: &'static str,
    /// 逐项缺失原因
    pub missing: Vec<String>,
}

impl PreconditionError {
    fn new(missing: Vec<String>) -> Self {
        Self {
            code: STAGE5_PREREQ_ERROR,
            missing,
        }
    }
}

impl fmt::Display for PreconditionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.missing.join("；"))
    }
}

impl std::error::Error for PreconditionError {}

/// 从仓库自身推导工作区根（`rust_ext/` 的父目录）
pub fn default_workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// 默认工作区根上的前置检查
pub fn verify_default() -> Result<PreconditionReport, PreconditionError> {
    verify(&default_workspace_root())
}

/// 在 `workspace_root` 上执行两项前置检查。
///
/// 返回 [`PreconditionReport`] 表示**两项都满足**；否则把每项缺失原因全部收集后
/// 一次性返回，便于证据文档记录完整缺口。
pub fn verify(workspace_root: &Path) -> Result<PreconditionReport, PreconditionError> {
    let mut missing: Vec<String> = Vec::new();
    let mut satisfied: Vec<String> = Vec::new();

    // ---- 检查 1：阶段 3 已完成 ----
    let stage3_evidence = workspace_root.join(STAGE3_EVIDENCE_REL);
    match std::fs::read_to_string(&stage3_evidence) {
        Err(err) => missing.push(format!(
            "阶段 3 检查点证据不可读（{}）: {}",
            STAGE3_EVIDENCE_REL, err
        )),
        Ok(text) => {
            let closed = STAGE3_CLOSED_MARKERS
                .iter()
                .find(|marker| text.contains(**marker));
            match closed {
                None => missing.push(format!(
                    "阶段 3 检查点证据缺少关闭结论（期望其一：{}）",
                    STAGE3_CLOSED_MARKERS.join(" / ")
                )),
                Some(marker) if !text.contains(STAGE3_VERDICT_MARKER) => missing.push(format!(
                    "阶段 3 检查点证据有关闭结论「{marker}」但无任何 PASS 判定"
                )),
                Some(marker) => satisfied.push(format!(
                    "阶段 3 已完成：{} 含「{}」且存在 PASS 判定",
                    STAGE3_EVIDENCE_REL, marker
                )),
            }
        }
    }

    // ---- 检查 2：需求 13 的诊断结论已记录 ----
    let diagnostics_doc = workspace_root.join(DIAGNOSTICS_DOC_REL);
    match std::fs::read_to_string(&diagnostics_doc) {
        Err(err) => missing.push(format!(
            "需求 13 诊断文档不可读（{}）: {}",
            DIAGNOSTICS_DOC_REL, err
        )),
        Ok(text) => {
            let absent: Vec<&str> = DIAGNOSTICS_MARKERS
                .iter()
                .copied()
                .filter(|marker| !text.contains(*marker))
                .collect();
            if absent.is_empty() {
                satisfied.push(format!(
                    "需求 13 诊断结论已记录：{} 含 {} 章节标记",
                    DIAGNOSTICS_DOC_REL,
                    DIAGNOSTICS_MARKERS.join(" / ")
                ));
            } else {
                missing.push(format!(
                    "需求 13 诊断文档缺少章节标记：{}",
                    absent.join(" / ")
                ));
            }
        }
    }

    if !missing.is_empty() {
        return Err(PreconditionError::new(missing));
    }
    Ok(PreconditionReport {
        workspace_root: workspace_root.to_path_buf(),
        stage3_evidence,
        diagnostics_doc,
        satisfied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实仓库根上两项前置条件都满足（阶段 3 已关闭 + 诊断文档已归档）
    #[test]
    fn real_workspace_passes_preconditions() {
        let report = verify_default().expect("真实仓库必须通过阶段 5 前置检查");
        assert_eq!(
            report.stage3_evidence.file_name().and_then(|name| name.to_str()),
            Some("stage3-checkpoint-task18.md")
        );
        assert!(report.diagnostics_doc.ends_with("perf-diagnosis-baseline.md"));
        assert_eq!(report.satisfied.len(), 2, "两项检查都必须有结论");
    }

    /// 空工作区：两项都缺失，错误码固定为 E_STAGE5_PREREQ_MISSING，且逐项列原因
    #[test]
    fn empty_workspace_fails_closed_with_both_items() {
        let dir = tempfile::tempdir().expect("临时目录");
        let err = verify(dir.path()).expect_err("空工作区必须失败");
        assert_eq!(err.code, STAGE5_PREREQ_ERROR);
        assert_eq!(err.missing.len(), 2, "两项缺失都要报告: {err}");
        assert!(err.to_string().contains(STAGE5_PREREQ_ERROR));
        assert!(err.missing.iter().any(|item| item.contains("阶段 3")));
        assert!(err.missing.iter().any(|item| item.contains("需求 13")));
    }

    /// 阶段 3 证据存在但只写了「未通过」：不得当作已完成
    #[test]
    fn stage3_evidence_without_closed_marker_is_rejected() {
        let dir = tempfile::tempdir().expect("临时目录");
        let evidence = dir.path().join(STAGE3_EVIDENCE_REL);
        std::fs::create_dir_all(evidence.parent().expect("父目录")).expect("建目录");
        std::fs::write(&evidence, "# 阶段 3\n\n结论：检查点 NOT PASSED\n").expect("写证据");
        let diagnostics = dir.path().join(DIAGNOSTICS_DOC_REL);
        std::fs::create_dir_all(diagnostics.parent().expect("父目录")).expect("建目录");
        std::fs::write(
            &diagnostics,
            "# 性能诊断基线与待测项分类\n\nTimingReport\n\n定性判据\n",
        )
        .expect("写诊断");

        let err = verify(dir.path()).expect_err("缺少关闭结论必须失败");
        assert_eq!(err.code, STAGE5_PREREQ_ERROR);
        assert_eq!(err.missing.len(), 1, "只缺阶段 3 关闭结论: {err}");
        assert!(err.missing[0].contains("关闭结论"));
    }

    /// 诊断文档缺少章节标记（例如只有空壳）：必须失败
    #[test]
    fn diagnostics_doc_without_markers_is_rejected() {
        let dir = tempfile::tempdir().expect("临时目录");
        let evidence = dir.path().join(STAGE3_EVIDENCE_REL);
        std::fs::create_dir_all(evidence.parent().expect("父目录")).expect("建目录");
        std::fs::write(&evidence, "任务 18 已 closed，阶段 3 检查点关闭；5/6 PASS\n")
            .expect("写证据");
        let diagnostics = dir.path().join(DIAGNOSTICS_DOC_REL);
        std::fs::create_dir_all(diagnostics.parent().expect("父目录")).expect("建目录");
        std::fs::write(&diagnostics, "# 空壳文档\n").expect("写诊断");

        let err = verify(dir.path()).expect_err("缺少章节标记必须失败");
        assert_eq!(err.code, STAGE5_PREREQ_ERROR);
        assert_eq!(err.missing.len(), 1, "只缺诊断章节标记: {err}");
        assert!(err.missing[0].contains("TimingReport"));
        assert!(err.missing[0].contains("定性判据"));
    }
}
