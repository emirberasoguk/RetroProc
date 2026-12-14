#![forbid(unsafe_code)]

use std::io::{self, BufReader};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    if let Err(e) = emu8086_dap::server::run_dap(&mut reader, &mut writer) {
        eprintln!("emu8086-dap error: {}", e);
        std::process::exit(1);
    }
}
