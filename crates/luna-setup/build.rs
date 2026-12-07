#[path = "../../assets/winres.rs"]
mod winres;

use std::path::PathBuf;

fn main() {
    winres::embed("Luna Explorer Setup", "LunaSetup.exe", true);
    println!("cargo:rerun-if-env-changed=LUNA_SETUP_PAYLOAD");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let payload_rs = out_dir.join("payload.rs");
    let code = match std::env::var_os("LUNA_SETUP_PAYLOAD")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        Some(zip_path) => {
            let abs = std::fs::canonicalize(&zip_path).unwrap_or(zip_path);
            println!("cargo:rerun-if-changed={}", abs.display());
            format!(
                "pub static EMBEDDED_ZIP: &[u8] = include_bytes!(r\"{}\");\n",
                abs.display()
            )
        }
        None => "pub static EMBEDDED_ZIP: &[u8] = &[];\n".to_owned(),
    };
    std::fs::write(payload_rs, code).expect("write payload.rs");
}
