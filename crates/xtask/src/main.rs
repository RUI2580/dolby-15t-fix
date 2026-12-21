//! 构建编排入口（阶段 1 骨架）。
//!
//! 对应原 `build.py` / `build_plz110.py` / `build_app.py` / `patch/build_hook.sh`
//! 的编排职责。阶段 1 仅建立入口与子命令骨架，不迁移业务逻辑。
//!
//! 计划子命令：
//! - `xtask build-module`   — 生成模块 zip（PJZ110 / PLZ110）
//! - `xtask build-app`      — 杜比 App 补丁打包
//! - `xtask build-hook`     — 调用 NDK 编译补丁机码（校验零重定位/尺寸）
//! - `xtask verify`         — 补丁前后对比验证

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("用法: xtask <build-module|build-app|build-hook|verify> [args]");
        return ExitCode::from(2);
    }
    eprintln!("xtask: 阶段 1 骨架，子命令 `{}` 尚未实现", args[0]);
    ExitCode::SUCCESS
}
