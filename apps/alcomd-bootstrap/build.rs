use std::{env, fs, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
        && env::var_os("CARGO_FEATURE_PRODUCT_BRIDGE").is_some()
    {
        println!("cargo:rustc-link-arg-bin=alcomd-product-bridge=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=alcomd-product-bridge=/MANIFESTUAC:level='asInvoker' uiAccess='false'"
        );
    }
    println!("cargo:rerun-if-env-changed=ALCOMD_PRODUCT_BRIDGE_INPUT");
    let contents = match env::var("ALCOMD_PRODUCT_BRIDGE_INPUT") {
        Ok(path) => {
            println!("cargo:rerun-if-changed={path}");
            format!("Some(include!({path:?}))")
        }
        Err(_) => "None".to_owned(),
    };
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(output.join("product_bridge_input.rs"), contents).expect("write bridge build input");
}
