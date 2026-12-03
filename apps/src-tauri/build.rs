fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        if std::env::var("PROFILE").as_deref() == Ok("debug") {
            // The desktop executable links the rlib. Keep GNU's debug cdylib from auto-exporting
            // dependency symbols and exceeding the Windows DLL export table limit.
            println!("cargo:rustc-link-arg-cdylib=-Wl,--exclude-all-symbols");
        }
        // Tauri links its generated Windows resource only into binary targets.
        // The lib test harness also imports the v6 Common Controls entry points.
        println!(
            "cargo:rustc-link-search=native={}",
            std::env::var("OUT_DIR").unwrap()
        );
    }
    tauri_build::build()
}
