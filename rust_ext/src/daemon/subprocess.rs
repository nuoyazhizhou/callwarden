//! daemon 侧子进程统一构造器：Windows 下不弹控制台窗口。
//!
//! ## 背景
//!
//! cw-daemon 自身**没有附着控制台**（由 python 启动器以隐藏/分离方式拉起）。
//! Windows 下 `std::process::Command` 默认 `creation_flags = 0`，没有控制台的
//! 父进程创建子进程时，系统会为子进程**新分配**一个控制台 ⇒ 派生
//! `conhost.exe` / `OpenConsole.exe` 短命窗口。daemon 在快照/身份/导出等路径上
//! 会密集调用 git（单分钟曾达 12 次），于是表现为"弹一堆终端窗口"。
//!
//! 因此 daemon 侧所有子进程必须经本模块构造：Windows 下统一加
//! [`CREATE_NO_WINDOW`]（`0x0800_0000`），子进程继承不到控制台就不会新建窗口。
//!
//! ## 边界
//!
//! - 只改**进程创建方式**：参数、工作目录、`stdin/stdout/stderr` 捕获方式一律不变；
//! - 只服务 daemon（`cli/*` 由用户终端启动，本身有控制台，不需要也不应改动）；
//! - 非 Windows 平台 [`apply_no_window`] 是空操作，行为与直接 `Command::new` 一致。

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW`（Win32 `process creation flags`）。
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 构造子进程命令（daemon 专用）：Windows 下带 `CREATE_NO_WINDOW`。
pub fn command<S: AsRef<OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    apply_no_window(&mut cmd);
    cmd
}

/// 构造 `git` 子进程命令（daemon 专用）。
pub fn git() -> Command {
    command("git")
}

/// 给已构造的 `Command` 追加"不新建控制台窗口"标志。
///
/// 需要继续用 builder 链时（例如先 `.current_dir()` 再决定参数）可单独调用。
#[cfg(windows)]
pub fn apply_no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

/// 非 Windows：无控制台窗口概念，空操作。
#[cfg(not(windows))]
pub fn apply_no_window(_cmd: &mut Command) {}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn create_no_window_constant_matches_win32() {
        // Win32 `CREATE_NO_WINDOW` 官方值；标准库未提供 getter，故以常量 + 代码
        // 审查 + 运行时窗口观测共同保证（见任务证据）。
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
    }

    #[test]
    fn git_command_runs_and_reports_version() {
        let out = git()
            .arg("--version")
            .output()
            .expect("git 可执行（本仓测试依赖 git）");
        assert!(out.status.success(), "git --version 失败: {:?}", out.status);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.starts_with("git version"),
            "意外输出: {stdout:?}"
        );
    }

    #[test]
    fn git_command_keeps_arguments_and_output_capture() {
        // 参数与输出捕获方式不变：-C <dir> 语义仍由调用方追加
        let out = git()
            .arg("rev-parse")
            .arg("--is-inside-work-tree")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("git 可执行");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "true");
    }
}
