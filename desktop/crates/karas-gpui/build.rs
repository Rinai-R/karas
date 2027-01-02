//! Turns the grammars in `assets/syntaxes` into data that loads fast: reading them as they are
//! would keep the first code on screen waiting.

use std::path::Path;

use syntect::dumps::dump_to_uncompressed_file;
use syntect::parsing::SyntaxSetBuilder;

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        describe_program();
    }
    let grammars = "../../assets/syntaxes";
    println!("cargo::rerun-if-changed={grammars}");
    println!("cargo::rerun-if-changed=build.rs");
    let mut set = SyntaxSetBuilder::new();
    set.add_from_folder(grammars, true).expect("the grammars can't be read");
    let out = std::env::var_os("OUT_DIR").expect("cargo sets it");
    dump_to_uncompressed_file(&set.build(), Path::new(&out).join("syntaxes.packdump"))
        .expect("the grammars can't be written");
}

/// Gives the program its icon, and the name Windows shows for it among those that run.
fn describe_program() {
    let var = |name: &str| std::env::var(name).expect("cargo sets it");
    let icon = Path::new(&var("CARGO_MANIFEST_DIR")).join("../../assets/app-icon/Karas.ico");
    println!("cargo::rerun-if-changed={}", icon.display());
    let version = var("CARGO_PKG_VERSION");
    let text = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Karas"
      VALUE "ProductName", "Karas"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "/"),
        numbers = version.replace('.', ","),
    );
    let file = Path::new(&var("OUT_DIR")).join("karas.rc");
    std::fs::write(&file, text).expect("the description can't be written");
    embed_resource::compile(&file, embed_resource::NONE).manifest_required().expect("the icon can't be built in");
}
