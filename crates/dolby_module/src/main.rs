//! `dolby-module` CLI：本轮实现 `status` 只读子命令，其余子命令明确返回未实现。
//!
//! 对应 `module/*.sh` 的薄启动器职责，计划子命令：
//! - `dolby-module init`     — 开机最早阶段检查（对应 early.sh/gate.sh，本轮不迁）
//! - `dolby-module check`    — 开机后稳定检查（对应 service.sh，本轮不迁）
//! - `dolby-module start`    — 启动后台服务（对应 action.sh/audioinfo.sh 等，本轮不迁）
//! - `dolby-module status`   — 只读配置状态摘要（对应 action.sh 只读配置分支，本轮已实现）

use std::env;
use std::fs;
use std::process;

use dolby_module::{DEFAULT_CONFIG_PATH, EXIT_ERROR, EXIT_UNIMPLEMENTED, status_summary};

fn config_path(override_path: Option<String>) -> String {
    if let Some(path) = override_path {
        return path;
    }
    if let Ok(path) = env::var("DOLBY_MODULE_CONFIG") {
        return path;
    }
    if fs::metadata("module/config.conf").is_ok() {
        return "module/config.conf".to_string();
    }
    DEFAULT_CONFIG_PATH.to_string()
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut iter = args.iter();
    let mut sub: Option<&str> = None;
    let mut override_path: Option<String> = None;
    while let Some(arg) = iter.next() {
        if arg == "--config" {
            override_path = iter.next().cloned();
        } else if sub.is_none() {
            sub = Some(arg);
        }
    }
    let Some(sub) = sub else {
        eprintln!("用法: dolby-module [--config PATH] status");
        eprintln!("本轮已实现: status（只读）；其余子命令尚未实现");
        process::exit(EXIT_UNIMPLEMENTED);
    };
    match sub {
        "status" => {
            let path = config_path(override_path);
            match fs::read_to_string(&path) {
                Ok(text) => print!("{}", status_summary(&text)),
                Err(err) => {
                    eprintln!("dolby-module status: 读取配置 {path} 失败: {err}");
                    process::exit(EXIT_ERROR);
                }
            }
        }
        other => {
            eprintln!(
                "dolby-module: 子命令 `{other}` 尚未实现（本轮不迁 mount/NoMount/resetprop）"
            );
            process::exit(EXIT_UNIMPLEMENTED);
        }
    }
}
