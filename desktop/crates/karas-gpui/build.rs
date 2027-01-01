//! Turns the grammars in `assets/syntaxes` into data that loads fast: reading them as they are
//! would keep the first code on screen waiting.

use std::path::Path;

use syntect::dumps::dump_to_uncompressed_file;
use syntect::parsing::SyntaxSetBuilder;

fn main() {
    let grammars = "../../assets/syntaxes";
    println!("cargo::rerun-if-changed={grammars}");
    println!("cargo::rerun-if-changed=build.rs");
    let mut set = SyntaxSetBuilder::new();
    set.add_from_folder(grammars, true).expect("the grammars can't be read");
    let out = std::env::var_os("OUT_DIR").expect("cargo sets it");
    dump_to_uncompressed_file(&set.build(), Path::new(&out).join("syntaxes.packdump"))
        .expect("the grammars can't be written");
}
