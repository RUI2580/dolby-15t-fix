//! atmosprobe_rs stub helper.
//!
//! 占位 stub：仅用于验证 workspace 能交叉编译产出可执行 helper。
//! 未迁移任何业务逻辑，不可替代 build_app.py 产出的 C helper（atmosprobe.c）。

fn main() {
    println!("atmosprobe_rs stub helper");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "--help") {
        // stub 标识已打印，成功退出，便于 CI 日志确认。
        return;
    }
    println!("argv_count={}", args.len());
}
