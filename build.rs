use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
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

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("assets/icon.ico", "1");
    resource.set("ProductName", "Morphite");
    resource.set("FileDescription", "Morphite file converter");
    resource.set("CompanyName", "Morphite contributors");
    resource.set("LegalCopyright", "MIT License, Morphite contributors");
    resource.set("InternalName", "morphite");
    resource.set("OriginalFilename", "morphite.exe");
    resource.set("Comments", "https://github.com/ferdidisanti/morphite");
    resource.set_manifest(MANIFEST);
    resource.compile().expect("the resource compiler (windres or rc.exe) must be on PATH");
}

/// Tells Windows that the program needs no administrator and knows Windows 10 and 11.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#;
