use std::path::PathBuf;

fn main() {
    tauri_build::build();

    // On Windows, copy pdfium.dll next to the built executable / test binaries
    // (target/<profile>/pdfium.dll) so `cargo test`, `cargo run` and E2E runs find it
    // without extra environment setup. Installed NSIS builds get it via bundle.resources.
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=resources/pdfium.dll");
        println!("cargo:rerun-if-changed=build.rs");
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
        let src = manifest_dir.join("resources").join("pdfium.dll");
        if src.is_file() {
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                let prof_name = std::env::var("PROFILE").unwrap_or_else(|_| "release".to_string());
                let p = PathBuf::from(out_dir);
                // Works for both classic OUT_DIR (.../release/build/<pkg>-<hash>/out)
                // and Cargo's build-dir layout (.../release/build/<pkg>/<hash>/out).
                let profile_dir = p.ancestors().find(|anc| {
                    anc.file_name()
                        .map(|n| n.to_string_lossy() == prof_name)
                        .unwrap_or(false)
                }).map(|x| x.to_path_buf());
                if let Some(dir) = profile_dir {
                    let dst = dir.join("pdfium.dll");
                    let should_copy = match (std::fs::metadata(&src), std::fs::metadata(&dst)) {
                        (Ok(sm), Ok(dm)) => sm.len() != dm.len(),
                        _ => true,
                    };
                    if should_copy {
                        let _ = std::fs::copy(&src, &dst);
                    }
                }
            }
        }
    }
}
