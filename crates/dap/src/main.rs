#![forbid(unsafe_code)]

use retroproc_dap::server::{run_dap, serve, Session};
use std::io::{self, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

const USAGE: &str = "Usage:
  retroproc-dap                            Debug adapter on stdin/stdout
  retroproc-dap --port <n> [file.asm]      Debug adapter on 127.0.0.1:<n> (0 picks a free port).
                                         With a file, clients can use \"request\": \"attach\".
  retroproc-dap --version | --help";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] => run_dap(BufReader::new(io::stdin()), io::stdout()).map_err(|e| e.to_string()),
        ["--version" | "-V"] => {
            println!("retroproc-dap {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["--port", port] => listen(port, None),
        ["--port", port, file] => listen(port, Some(file)),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("retroproc-dap: {e}");
        std::process::exit(1);
    }
}

fn listen(port: &str, file: Option<&str>) -> Result<(), String> {
    let port: u16 = port.parse().map_err(|_| format!("Invalid port '{port}'"))?;
    let session = match file {
        Some(f) => Session::with_program(Path::new(f))?,
        None => Session::default(),
    };
    // Only this computer: a client can read files through the server.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("port {port}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    println!("DAP server listening at: {addr}");
    let _ = io::stdout().flush();
    serve(&listener, session).map_err(|e| e.to_string())
}
