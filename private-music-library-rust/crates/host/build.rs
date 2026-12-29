use std::path::PathBuf;

fn main() {
    // 把纯黑白 N 图标嵌进 exe（任务栏/资源管理器）。
    // GNU 走 windres，MSVC 走 embed-resource（llvm-rc / rc.exe）。
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" { return; }
    if target_env == "msvc" {
        let _ = embed_resource::compile("icon.rc", embed_resource::NONE);
        return;
    }
    if target_env != "gnu" { return; }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = manifest.join("../../assets/icon.ico");
    if !ico.exists() { return; }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out.join("icon.rc");
    let ico_str = ico.canonicalize().unwrap_or(ico).display().to_string().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico_str}\"\n")).unwrap();
    for windres in ["x86_64-w64-mingw32-windres", "windres"] {
        let obj = out.join("icon.o");
        let ok = std::process::Command::new(windres)
            .args(["-O", "coff", "-i"]).arg(&rc).arg("-o").arg(&obj)
            .status().map(|s| s.success()).unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg={}", obj.display());
            return;
        }
    }
    println!("cargo:warning=windres 不可用，exe 未嵌图标");
}
