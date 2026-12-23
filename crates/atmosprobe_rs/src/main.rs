//! atmosprobe 命令行入口（对应 `app/helper/atmosprobe.c` 的 main）。

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sec = atmosprobe_rs::parse_sec(&args);
    match atmosprobe_rs::run_atmos_probe(sec) {
        Ok(r) => {
            println!("{}", atmosprobe_rs::format_output(&r));
            std::process::exit(atmosprobe_rs::exit_code(r.create, r.realize, false));
        }
        Err(_) => {
            println!("engine=fail");
            std::process::exit(atmosprobe_rs::exit_code(0, 0, true));
        }
    }
}
