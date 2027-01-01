fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/orvyn.ico");
    println!("cargo:rerun-if-changed=assets/orvyn.manifest");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/orvyn.ico")
        .set_manifest_file("assets/orvyn.manifest")
        .set("ProductName", "Orvyn Bar")
        .set("FileDescription", "Orvyn Bar")
        .set("LegalCopyright", "Copyright (c) 2026 Orvyn Contributors. MIT licence.");
    if let Err(e) = resource.compile() {
        // The program works without its icon, so a missing resource compiler is not a reason to fail.
        println!("cargo:warning=no icon or version details: {e}");
    }
}
