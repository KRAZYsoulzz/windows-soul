//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/windows-soul.ico")
        .set_manifest_file("res/windows-soul.manifest")
        .set("ProductName", "Windows Soul")
        .set("FileDescription", "Windows Soul")
        .set("LegalCopyright", "Windows Soul contributors (GPL-3.0)");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
