use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=MORPHITE_LICENSES");

    // `scripts/package.ps1` collects the licenses of the libraries before it builds a release.
    let text = match std::env::var("MORPHITE_LICENSES") {
        Ok(file) => {
            println!("cargo:rerun-if-changed={file}");
            std::fs::read_to_string(file).expect("cannot read the file in MORPHITE_LICENSES")
        }
        Err(_) => "Morphite contains these Rust libraries. Run `cargo tree` in its source code for the list.\n".into(),
    };
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(Path::new(&out).join("licenses.txt"), text).unwrap();
}
