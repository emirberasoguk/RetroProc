#![forbid(unsafe_code)]

use std::process::ExitCode;

use emu8086_lsp::knowledge::Locale;
use emu8086_lsp::server;

fn main() -> ExitCode {
    let mut locale = Locale::from_env_or_default();
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stdio" => {}
            "-V" | "--version" => {
                println!("emu8086-lsp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-h" | "--help" => {
                println!(
                    "emu8086-lsp {} - LSP 3.17 language server for 8086/emu8086 assembly\n\
                     USAGE:\n  emu8086-lsp [--stdio] [--locale en|tr] [--version] [--help]",
                    env!("CARGO_PKG_VERSION")
                );
                return ExitCode::SUCCESS;
            }
            "--locale" => {
                if let Some(val) = args.next() {
                    locale = match val.to_ascii_lowercase().as_str() {
                        "tr" => Locale::Tr,
                        _ => Locale::En,
                    };
                }
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    // Linter messages are translated in the core crate.
    emu8086_core::i18n::set_lang(match locale {
        Locale::Tr => emu8086_core::i18n::Lang::Tr,
        Locale::En => emu8086_core::i18n::Lang::En,
    });
    if let Err(err) = server::run_stdio(locale) {
        eprintln!("emu8086-lsp error: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
