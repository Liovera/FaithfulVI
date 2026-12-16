fn main() {
    slint_build::compile_with_config("ui/flyout.slint", slint_build::CompilerConfiguration::new().with_style("fluent".into()))
        .expect("flyout.slint failed to compile");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../assets/VI_logo.ico", "1")  // exe icon, also the tray icon
        .set("FileDescription", "Grand Theft Auto VI")
        .set("ProductName", "FaithfulVI")
        .set("CompanyName", "Rockstar Games")
        .set("LegalCopyright", "© 2026 Rockstar Games");
    res.compile().expect("resource compiler (rc.exe from the Windows SDK) failed");
    println!("cargo:rerun-if-changed=../assets/VI_logo.ico");
}
