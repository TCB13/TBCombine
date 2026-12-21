fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/icon.ico")
        .set("ProductName", "TBCombine")
        .set("FileDescription", "TBCombine")
        .set("LegalCopyright", "Copyright \u{a9} 2026 TCB13");
    resource
        .compile()
        .expect("failed to compile the Windows resource");
}
