fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let pulse = pkg_config::Config::new()
            .atleast_version("13")
            .probe("libpulse")
            .expect("需要安装 libpulse-dev");
        println!("cargo:rerun-if-changed=src/audio/pulse.c");
        cc::Build::new()
            .includes(pulse.include_paths)
            .file("src/audio/pulse.c")
            .compile("rv_pulse");
    }
    tauri_build::build()
}
