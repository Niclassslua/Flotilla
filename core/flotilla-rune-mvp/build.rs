use serde_json::Value;
use std::{env, fs, path::PathBuf};

fn identifier(key: &str) -> String {
    let mut name = String::new();
    for (index, ch) in key.chars().enumerate() {
        if index > 0 && ch.is_ascii_uppercase() {
            name.push('_');
        }
        name.push(if ch == '.' {
            '_'
        } else {
            ch.to_ascii_lowercase()
        });
    }
    name
}

fn emit(output: &mut String, key: &str, value: &Value) {
    let name = identifier(key);
    let constant = name.to_ascii_uppercase();
    use std::fmt::Write;
    match value {
        Value::Object(fields) => {
            writeln!(output, "pub mod {name} {{").unwrap();
            for (key, value) in fields {
                emit(output, key, value);
            }
            writeln!(output, "}}").unwrap();
        }
        Value::Number(number) => {
            let number = number.as_f64().expect("numeric token");
            writeln!(output, "pub const {constant}: f32 = {number:?};").unwrap();
        }
        Value::String(value) if value.starts_with('#') => {
            let hex = value.strip_prefix('#').unwrap();
            assert_eq!(hex.len(), 6, "invalid color token {key}");
            let rgb = u32::from_str_radix(hex, 16).expect("hex color");
            writeln!(output, "pub const {constant}: u32 = {rgb:#08x};").unwrap();
        }
        Value::String(value) if key == "weight" => {
            let weight: f32 = value.parse().expect("numeric font weight");
            writeln!(output, "pub const {constant}: f32 = {weight:?};").unwrap();
        }
        Value::String(value) => {
            writeln!(output, "pub const {constant}: &str = {value:?};").unwrap();
        }
        Value::Bool(value) => {
            writeln!(output, "pub const {constant}: bool = {value};").unwrap();
        }
        _ => panic!("unsupported design token {key}"),
    }
}

fn main() {
    let source = "../../design/tokens.json";
    println!("cargo:rerun-if-changed={source}");
    let tokens: Value = serde_json::from_slice(&fs::read(source).expect("read design tokens"))
        .expect("parse design tokens");
    let mut output = String::new();
    for (key, value) in tokens.as_object().expect("token root") {
        emit(&mut output, key, value);
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    fs::write(out.join("generated.rs"), output).expect("write theme");
    let fixtures =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../fixtures/fleet");
    println!("cargo:rerun-if-changed={}", fixtures.display());
    let mut arms = String::new();
    for entry in fs::read_dir(fixtures).expect("read fleet fixtures") {
        let path = entry.expect("fixture entry").path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|value| value.to_str())
            .expect("fixture name");
        arms.push_str(&format!("{name:?} => Some(include_bytes!({path:?})),\n"));
    }
    fs::write(out.join("fixtures.rs"), format!(
        "fn fixture_bytes(name: &str) -> Option<&'static [u8]> {{ match name {{ {arms} _ => None }} }}"
    )).expect("write fixture lookup");
}
