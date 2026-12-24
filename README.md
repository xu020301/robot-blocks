# RobotBlocks

开源图形化机器人编程软件，全 Rust 原生实现。
放弃 Scratch 的舞台动画，专注软硬件结合：
积木编辑 → 代码预览 → 一键下载到机器人硬件 → 串口监视。

- 界面：egui（纯 Rust GUI），积木编辑器自研绘制
- 核心：Rust（代码生成 / 试运行 / 串口 / 下载 / 模块系统）
- 许可证：Apache-2.0
- 当前版本：v0.92

## 运行

```
cargo run
```

## 代码结构（src/）

- `main.rs`：入口与模块声明
- `app.rs`：界面与应用状态（App、面板/菜单、设置/项目保存）
- `blocks.rs`：积木模型、分类/扩展、吸附与绘制
- `codegen.rs`：积木生成 Python/MicroPython 代码
- `runtime.rs`：试运行求值与执行
- `parser.rs`：Python 代码反向生成积木
- `serial.rs`：串口连接/监视
- `update.rs`：自动更新
- `ai.rs`：AI 助手（默认关闭）
- `tests.rs`：回归测试

## 路线
1. 积木拼接吸附、参数编辑
2. 代码生成 + 试运行真执行
3. 文件保存/打开、串口下载、终端
4. 自动更新

## 打包（Windows exe）

### 本地打包

在仓库根目录执行：

```
cargo build --release
```

产物位置：

```
target/release/robot-blocks.exe
```

这是单个可执行文件，拷到任意 Windows 电脑双击即可运行，无需安装。
（首次构建需联网下载依赖，耗时较长；之后增量构建会快很多。）

开发调试则用 `cargo run`（debug 版，产物在 `target/debug/robot-blocks.exe`）。

### 图标与版本说明

- 图标：`build.rs` + winres 在 Windows 构建时把 `assets/icon.ico` 嵌入 exe
  并写入产品名/描述版本信息；非 Windows 构建为空操作。更换图标只需替换
  `assets/icon.ico`。
- 版本号目前有三处、尚未统一，发布前请同步：
  - 界面显示：`src/app.rs` 的 `VERSION` 常量（当前 `0.92`）；
  - `Cargo.toml` 的 `version = "0.92.0"`（决定 exe 的包版本信息）；
  - Git 标签（如 `v0.92`，决定 GitHub Release 的名称）。
  建议发版时三处改成同一个版本号再打标签。

### CI 与自动发布（GitHub Actions）

仓库里有两个 workflow，**只有提交并推送到 GitHub 后才会生效**，
本地文件本身不会自动运行：

- `.github/workflows/ci.yml`：每次 push / PR 自动在
  windows-latest + ubuntu-latest 上跑 `cargo check` + `cargo test`
  （Ubuntu 上会先装 egui 需要的 `libxkbcommon-dev`、`libwayland-dev`、
  `libx11-dev` 等系统库）。
- `.github/workflows/release.yml`：推送 `v*` 标签时在 Windows 上
  `cargo build --release`，把 `target/release/robot-blocks.exe`
  上传为构建 artifact，并发布到对应的 GitHub Release 供下载。
  也可以在 GitHub 的 Actions 页面手动触发（只出 artifact，不发 Release）。

发一个新版本的完整步骤（需手动执行，本仓库的推送由维护者确认后进行）：

```
git add -A
git commit -m "release v0.92"
git push
git tag v0.30
git push origin v0.30
```

推送标签后，到 GitHub 仓库的 Actions 页看 Release 构建进度，
完成后在 Releases 页即可下载 `robot-blocks.exe`。


## 进度总结（2026-12-24，v0.74）

已完成：
- 全 Rust egui 积木编辑器：分类/集成列表、SVG 积木形状、吸附拼接、嵌套、表达式/布尔六边形、帽子入口
- 完整基础语法：条件/循环/变量/模块/列表/文本/数学/数据，代码生成 Python/MicroPython，试运行真执行只报关键值与错误
- 文件保存/打开/自动恢复、搜索、撤销重做、右键属性、删除多方式
- 串口监视、系统终端、代码/输出独立面板、右栏收缩
- 模块面板：开发板导入（未开通占位）、功能扩展、代码反向生成
- AI 助手：用户自配置服务商/模型（QwenPaw 式导入、筛选、连通测试、闪电单测）、SOUL 人格、FAQ 本地匹配、省 token、终端输出识别
- AI 生成代码：终端区描述生成，自动写入代码反向框解析成积木

待做：
- 硬件/感知真实积木、开发板开通、下载到硬件
- CI/Release 工作流手动推送、正式 exe 发布与自动更新
- MicroPython 方言深化、模块多参数槽


## 进度更新（2026-12-25，v0.92）
- 积木栏改为悬浮式（学 zmrobo Scratch）：贴分类栏右侧覆盖画布不推挤，宽度按栏内最长积木自适应（280-540px），积木完整显示不再截断；拖回悬浮栏松手删除，点击生成落在栏右侧不被遮挡
- 模块面板顶部三点改为固定 84x20 居中常显拖动把手（药丸底+描边+放大三点，悬停提示“拖动面板”），三页签固定等分整行，不随内容/面板宽度漂移或被裁切
- 模块面板改为应用面板式图标网格（点格子导入/停用，悬停预览积木），去掉全部/收藏等筛选标签与说明注释；顶部搜索框改为 GitHub 导入框，粘贴仓库链接直接导入独立模块（仓库根目录放 robotblocks-extension.json，校验通过才注册启用，模板见 docs/robotblocks-extension.example.json）
- 吸附停留强度（dwell + 滞回）：动态框在同一目标停留越久强度越大（约 0.45 秒满格，框增亮加粗），松手容差随停留扩大（满格 1.6 倍，提示圈内松手必吸）；相邻目标须明显更近才抢走动态框，嵌套槽位不跳层；扫过不停不加成
- v0.91：硬件句式排版与引脚下拉（见下）
- 硬件积木句式排版（将引脚【D13】设为【输出】），新增引脚块，引脚/模式/电平/波特率下拉选，引脚按 ATmega328P 编号（数字 D0-D13/A0-A5、模拟 A0-A5、PWM D3/D5/D6/D9/D10/D11、中断 D2/D3），默认值填好
- 代码反向生成全面扩容：复杂算法（素数筛/冒泡/快排/二分/Dijkstra/深拷贝/class）可解析试运行
- AI 功能保留在模块面板，默认关闭
- 复位以积木几何中心居中
- 已知：PID 算法试运行闪退待修
