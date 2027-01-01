//! Puts together what goes into the program besides its code: the motions and the
//! dances, by name, and what Windows reads off the file (its icon, its version).

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // What may not be passed on with the code, and has to be put there by hand.
    let own = ["app/src-tauri/models/mona.vrm", "assets/imported/falling-idle.vrma"];
    let missing: Vec<&str> = own.into_iter().filter(|file| !here.join("..").join(file).exists()).collect();
    if !missing.is_empty() {
        println!("cargo::error=not there, and needed to build (see README.md): {}", missing.join(", "));
        return;
    }
    println!("cargo::rerun-if-changed={}", here.join("../app/src-tauri/models/mona.vrm").display());
    let assets = here.join("../assets");
    let mut table = String::from("pub static MOTIONS: &[(&str, &[u8])] = &[\n");
    let add = |table: &mut String, name: &str, file: &Path| {
        println!("cargo::rerun-if-changed={}", file.display());
        writeln!(table, "    ({name:?}, include_bytes!({:?})),", file.canonicalize().unwrap().display().to_string()).unwrap();
    };
    for folder in ["motions", "dances"] {
        println!("cargo::rerun-if-changed={}", assets.join(folder).display());
        let mut files: Vec<PathBuf> = std::fs::read_dir(assets.join(folder)).unwrap().map(|entry| entry.unwrap().path()).collect();
        files.sort();
        for file in files.iter().filter(|file| file.extension().is_some_and(|e| e == "vrma")) {
            add(&mut table, &format!("{folder}/{}", file.file_name().unwrap().display()), file);
        }
    }
    add(&mut table, "imported/falling-idle.vrma", &assets.join("imported/falling-idle.vrma"));
    table.push_str("];\n");
    std::fs::write(out.join("motions.rs"), table).unwrap();

    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        println!("cargo::rerun-if-changed=windows");
        embed_resource::compile("windows/app.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
