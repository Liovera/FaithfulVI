fn main() {
    slint_build::compile_with_config("ui/setup.slint", slint_build::CompilerConfiguration::new().with_style("fluent".into()))
        .expect("setup.slint failed to compile");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../assets/VI_logo.ico", "1")
        .set("FileDescription", "FaithfulVI Setup")
        .set("ProductName", "FaithfulVI")
        .set("CompanyName", "Liovera")
        .set("LegalCopyright", "© 2026 Liovera");
    res.compile().expect("resource compiler (rc.exe from the Windows SDK) failed");
    // The setup embeds these: build them first (build.ps1 does)
    for f in ["../assets/VI_logo.ico", "../target/release/PlayGTAVI.exe", "../target/release/faithfulvi_title.dll"] {
        println!("cargo:rerun-if-changed={f}");
    }
}
