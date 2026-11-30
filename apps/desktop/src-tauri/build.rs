fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && std::env::var("PROFILE").as_deref() == Ok("debug")
    {
        // The desktop executable links the rlib. Keep GNU's debug cdylib from auto-exporting
        // dependency symbols and exceeding the Windows DLL export table limit.
        println!("cargo:rustc-link-arg-cdylib=-Wl,--exclude-all-symbols");
    }
    tauri_build::build()
}
