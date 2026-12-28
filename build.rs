use std::io::{Read, Write};
fn main() {
    println!("cargo:rerun-if-changed=livy.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("livy.ico")
        .compile()
        .unwrap();
    // Load system libraries only from System32, never from the folder Livy was downloaded to.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    let mut rules = String::new();
    for file in ["filters/easylist.gz", "filters/easyprivacy.gz"] {
        println!("cargo:rerun-if-changed={file}");
        flate2::read::GzDecoder::new(std::fs::File::open(file).unwrap())
            .read_to_string(&mut rules)
            .unwrap();
        rules.push('\n');
    }
    let stamp = rules
        .lines()
        .take(20)
        .find_map(|l| l.strip_prefix("! Version: "))
        .unwrap();
    println!(
        "cargo:rustc-env=LIVY_LISTS={}/{}/{}",
        &stamp[6..8],
        &stamp[4..6],
        &stamp[..4]
    );
    let bytes = adblock::Engine::new_with_list_text(rules).serialize();
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("rules.gz");
    let mut out = flate2::write::GzEncoder::new(
        std::fs::File::create(path).unwrap(),
        flate2::Compression::fast(),
    );
    out.write_all(&bytes).unwrap();
    out.finish().unwrap();
}
