// Builds the VI logo (icon resource 1) and version details into the DLL
fn main() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../assets/VI_logo.ico", "1")
        .set("FileDescription", "Grand Theft Auto VI window title (FaithfulVI)")
        .set("ProductName", "FaithfulVI")
        .set("CompanyName", "Liovera")
        .set("LegalCopyright", "© 2026 Liovera");
    res.compile().expect("resource compiler (rc.exe from the Windows SDK) failed");
    println!("cargo:rerun-if-changed=../assets/VI_logo.ico");
}
