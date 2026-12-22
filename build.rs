use std::error::Error;
use std::path::PathBuf;
use std::{env, fs};

#[path = "src/compile.rs"]
mod compile;

fn main() -> Result<(), Box<dyn Error>> {
    for path in ["blocks", "sdk", "src/compile.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let mut sources = fs::read_dir("blocks")?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    sources.sort();
    let mut list = String::new();
    for source in sources {
        let name = source.file_stem().ok_or("a block without a name")?.to_string_lossy();
        let wasm = out.join(format!("{name}.wasm"));
        compile::compile(&source, &out, &wasm)?;
        list += &format!("({name:?}, include_bytes!({wasm:?}) as &[u8]),\n");
    }
    fs::write(out.join("builtin.rs"), format!("&[\n{list}]"))?;
    Ok(())
}
