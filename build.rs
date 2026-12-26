// Windows exe 图标与版本信息；非 Windows 平台为空操作。
// 另外探测内核固件 assets/kernel-*.bin：存在就置 cfg，
// src/kernel.rs 用 include_bytes! 把固件嵌进 exe（一体化
// 烧录）；不存在不置 cfg，运行时改找 exe 旁文件。
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");
    for (file, cfg) in [
        ("assets/kernel-esp32s3.bin", "rb_kernel_esp32s3"),
        ("assets/kernel-stm32.bin", "rb_kernel_stm32"),
    ] {
        println!("cargo:rerun-if-changed={file}");
        println!("cargo:rustc-check-cfg=cfg({cfg})");
        let present = std::fs::metadata(file)
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        if present {
            println!("cargo:rustc-cfg={cfg}");
        }
    }
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "RobotBlocks");
        res.set("FileDescription", "RobotBlocks - 图形化机器人编程");
        res.set("CompanyName", "RobotBlocks");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winres 编译失败（不影响构建）: {e}");
        }
    }
}
