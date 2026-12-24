//! Compiles one source file to a block. Shared with `build.rs`, so the built-in blocks and those
//! of a user are made the same way.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const TARGET: &str = "wasm32-unknown-unknown";
pub const SDK_RUST: &str = include_str!("../sdk/block.rs");
const SDK_C: &str = include_str!("../sdk/block.h");

/// `work` is a folder for what is made on the way.
pub fn compile(source: &Path, work: &Path, out: &Path) -> Result<(), String> {
    match source.extension().and_then(|extension| extension.to_str()) {
        Some("rs") => rust(source, work, out),
        Some("c") => c(source, work, out),
        _ => Err(format!(
            "{}: only .rs and .c build here. Any other language works too: compile it to one .wasm with the exports of the contract",
            source.display()
        )),
    }
}

fn rust(source: &Path, work: &Path, out: &Path) -> Result<(), String> {
    let sdk = work.join("block.rs");
    let library = work.join("libblock.rlib");
    fs::write(&sdk, SDK_RUST).map_err(|error| error.to_string())?;
    rustc(&["--crate-type=rlib", "--crate-name=block"], &sdk, &library)?;
    let library = format!("--extern=block={}", library.display());
    rustc(
        &["--crate-type=cdylib", "--crate-name=user_block", "-Cstrip=symbols", &library],
        source,
        out,
    )
}

fn rustc(arguments: &[&str], source: &Path, out: &Path) -> Result<(), String> {
    run(Command::new(rustc_program())
        .args(["--edition=2024", "--target", TARGET, "-Copt-level=3", "-Cpanic=abort"])
        .args(["-Ctarget-feature=+simd128", "-Adead_code"])
        .args(arguments)
        .arg(source)
        .arg("-o")
        .arg(out))
    .map_err(|error| {
        if error.contains("can't find crate for") {
            format!("{error}\nRust cannot make WebAssembly yet. Run: rustup target add {TARGET}")
        } else {
            error
        }
    })
}

fn c(source: &Path, work: &Path, out: &Path) -> Result<(), String> {
    fs::write(work.join("block.h"), SDK_C).map_err(|error| error.to_string())?;
    let mut clang = Command::new("clang");
    clang
        .args(["--target=wasm32", "-O3", "-ffast-math", "-msimd128", "-mbulk-memory", "-nostdlib"])
        .args(["-Wall", "-Wl,--no-entry", "-I"])
        .arg(work)
        .arg(source)
        .arg("-o")
        .arg(out);
    if let Some(linker) = rust_linker() {
        clang.arg(format!("-fuse-ld={}", linker.display()));
    }
    run(&mut clang)
}

/// Clang often comes without `wasm-ld`, and Rust always with one.
fn rust_linker() -> Option<PathBuf> {
    let output = Command::new(rustc_program()).args(["--print", "target-libdir"]).output().ok()?;
    let libraries = PathBuf::from(String::from_utf8(output.stdout).ok()?.trim());
    Some(libraries.parent()?.join("bin/gcc-ld/wasm-ld")).filter(|linker| linker.exists())
}

fn rustc_program() -> String {
    std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())
}

fn run(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}
