use camino::Utf8PathBuf;

fn main() {
    let crate_dir = Utf8PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let udl_path = crate_dir.join("src/lib.udl");

    // Generate Rust scaffolding from UDL
    // This creates lib.uniffi.rs in OUT_DIR
    uniffi_build::generate_scaffolding(&udl_path)
        .expect("Failed to generate UniFFI scaffolding");
}







