fn main() {
    slint_build::compile_with_config("ui/flyout.slint", slint_build::CompilerConfiguration::new().with_style("fluent".into()))
        .expect("flyout.slint failed to compile");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../assets/VI_logo.ico", "1")  // exe icon, also the tray icon
        .set_icon_with_id("../assets/vi_logo_outline.ico", "2")  // the header logo, given to VODKA's launcher window
        .set_icon_with_id("../assets/dbk_logo_outline.ico", "3")  // the same, when the DBK logo is picked
        .set("FileDescription", "Grand Theft Auto VI")
        .set("ProductName", "FaithfulVI")
        .set("CompanyName", "Rockstar Games")
        .set("LegalCopyright", "© 2026 Rockstar Games");
    res.compile().expect("resource compiler (rc.exe from the Windows SDK) failed");
    println!("cargo:rerun-if-changed=../assets/VI_logo.ico");
    println!("cargo:rerun-if-changed=../assets/vi_logo_outline.ico");
    println!("cargo:rerun-if-changed=../assets/dbk_logo_outline.ico");
}
