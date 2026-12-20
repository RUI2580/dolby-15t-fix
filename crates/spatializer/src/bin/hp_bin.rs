//! hp-bin：`hp_bin.py` 的 Rust CLI 入口。
//!
//!   hp-bin show <HP_*.bin>
//!   hp-bin make <HP_*.bin> <输出目录>

use spatializer::hp_bin::{self, Error};

const USAGE: &str = "用法：\n  hp-bin show <HP_*.bin>\n  hp-bin make <HP_*.bin> <输出目录>";

fn run() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        return Err(Error::BadArgs(USAGE.to_string()));
    }
    let cmd = args[1].as_str();
    let path = &args[2];
    let data = std::fs::read(path)?;
    hp_bin::check_size(&data)?;
    match cmd {
        "show" => {
            let text = hp_bin::show(&data)?;
            print!("{}", text);
        }
        "make" => {
            if args.len() < 4 {
                return Err(Error::BadArgs(USAGE.to_string()));
            }
            let out = std::path::Path::new(&args[3]);
            let printed = hp_bin::make(&data, out)?;
            for (name, display) in printed {
                println!("{} {}", name, display);
            }
        }
        _ => return Err(Error::BadArgs(USAGE.to_string())),
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{}", e);
        std::process::exit(1);
    }
}
