//! 独立运行入口（无 Tauri 时双击开浏览器）；Tauri 版直接调用 pml_host::serve。
#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() { pml_host::serve(None); }
