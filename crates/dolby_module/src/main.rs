//! 模块运行时入口（阶段 1 骨架）。
//!
//! 对应 `module/*.sh` 的薄启动器职责，计划子命令：
//! - `dolby-module init`     — 开机最早阶段检查（对应 early.sh/gate.sh）
//! - `dolby-module check`    — 开机后稳定检查（对应 service.sh）
//! - `dolby-module start`    — 启动后台服务（对应 action.sh/audioinfo.sh 等）
//!
//! 阶段 1 仅建立入口骨架，不迁移防变砖逻辑（须先分析再替换）。

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("用法: dolby-module <init|check|start> [args]");
        return ExitCode::from(2);
    }
    eprintln!("dolby-module: 阶段 1 骨架，子命令 `{}` 尚未实现", args[0]);
    ExitCode::SUCCESS
}
