// Windows exe 图标与版本信息；非 Windows 平台为空操作
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");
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
