//! Checks over a folder of real student programs. The programs are not part of this repository;
//! run with `RETROPROC_CORPUS=<folder> cargo test -p retroproc --test corpus -- --ignored --nocapture`.

use retroproc_core::{assembler::assemble, format::{format, join, tidy}, lint::lint};
use std::path::{Path, PathBuf};

fn asm_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            asm_files(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("asm")) {
            out.push(p);
        }
    }
}

fn corpus() -> Vec<(PathBuf, String)> {
    let Some(dir) = std::env::var_os("RETROPROC_CORPUS") else {
        return Vec::new();
    };
    let mut files = Vec::new();
    asm_files(Path::new(&dir), &mut files);
    files.sort();
    files.into_iter().map(|p| (p.clone(), String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned())).collect()
}

#[test]
#[ignore = "needs RETROPROC_CORPUS"]
fn lint_corpus() {
    let files = corpus();
    let (mut ok, mut warned) = (0, 0);
    for (path, src) in &files {
        let asm = assemble(src);
        ok += asm.ok as usize;
        let found = lint(src, &asm);
        warned += !found.is_empty() as usize;
        for l in found {
            println!("{}|{}:{}|{}", l.code, path.display(), l.line, l.message());
        }
    }
    println!("{} files, {ok} assemble, {warned} with warnings", files.len());
}

#[test]
#[ignore = "needs RETROPROC_CORPUS"]
fn format_corpus() {
    let files = corpus();
    for (path, src) in &files {
        let done = format(src, 4);
        assert_eq!(format(&done, 4), done, "not stable: {}", path.display());
        assert_eq!(done.split('\n').count(), src.split('\n').count());
        let full = join(&tidy(src, 4));
        assert_eq!(join(&tidy(&full, 4)), full, "not stable: {}", path.display());
        if let Some(dir) = std::env::var_os("EMU8086_FORMATTED") {
            std::fs::write(Path::new(&dir).join(path.file_name().unwrap()), &full).unwrap();
        }
        assert_eq!(assemble(src).binary, assemble(&full).binary, "{}", path.display());
        let (a, b) = (assemble(src), assemble(&done));
        assert!(a.ok == b.ok && a.binary == b.binary && a.symbol_text == b.symbol_text, "{}", path.display());
    }
    println!("{} files keep their bytes", files.len());
}
