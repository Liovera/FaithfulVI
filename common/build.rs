// Embeds every lang\<code>.lang, so adding a language is just adding its file
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../lang");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut out = String::from("pub(crate) const LANGS: &[(&str, &str)] = &[\n");
    for e in std::fs::read_dir(&dir).expect("lang folder") {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "lang") {
            let code = p.file_stem().unwrap().to_string_lossy().to_lowercase();
            out += &format!("    ({code:?}, include_str!({:?})),\n", p.canonicalize().unwrap());
        }
    }
    out += "];\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("langs.rs"), out).unwrap();
}
