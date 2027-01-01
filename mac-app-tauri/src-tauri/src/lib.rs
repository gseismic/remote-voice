mod audio;
mod config;
mod controller;
mod history;
mod identity;
mod keyinject;
mod pairing;
mod power;
mod protocol;
mod relay;
mod secrets;
mod storage;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod tray;

pub fn run() {
    controller::run_tauri();
}
