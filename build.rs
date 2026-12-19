fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("assets/icon.ico", "1");
    resource.set("ProductName", "Local Convert");
    resource.set("FileDescription", "Local Convert");
    resource.compile().expect("the resource compiler (windres or rc.exe) must be on PATH");
}
