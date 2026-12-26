//! AI 助手（默认关闭）：服务商配置、对话、FAQ、AI 生成积木。

use crate::*;

/// 校验 AI/外部导入的扩展定义：结构、id/kind 唯一与 ext_ 前缀、
/// 积木数/标签/代码模板/模拟值。任一不合格整段拒绝并说明原因，
/// 不注册半截扩展。available 强制 true（导入即已开通）。
pub(crate) fn validate_ai_extension(mut ext: Extension,
                         existing: &[Extension])
                         -> Result<Extension, String> {
    ext.id = ext.id.trim().to_string();
    ext.name = ext.name.trim().to_string();
    let id_ok = ext.id.len() >= 3 && ext.id.len() <= 40
        && ext.id.chars().next().map(|c| c.is_ascii_lowercase())
            .unwrap_or(false)
        && ext.id.chars().all(|c| c.is_ascii_lowercase()
            || c.is_ascii_digit() || c == '_');
    if !id_ok {
        return Err(format!(
            "扩展 id「{}」不合格：须 3-40 位小写字母/数字/下划线且字母开头",
            ext.id));
    }
    if existing.iter().any(|e| e.id == ext.id) {
        return Err(format!(
            "扩展 id「{}」已存在，请在预览里改个 id 再导入", ext.id));
    }
    if ext.name.is_empty() || ext.name.chars().count() > 24 {
        return Err("扩展 name 不能为空且不超过 24 字".into());
    }
    if ext.sections.is_empty() || ext.sections.len() > 8 {
        return Err("扩展 sections 须 1-8 个分节".into());
    }
    let total = ext.block_count();
    if total == 0 || total > 60 {
        return Err(format!("扩展积木总数须 1-60 个，当前 {total} 个"));
    }
    let mut kinds: Vec<String> = existing.iter()
        .flat_map(|e| e.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.clone())))
        .collect();
    for sec in &mut ext.sections {
        sec.title = sec.title.trim().to_string();
        if sec.title.is_empty() {
            return Err("有分节 title 为空".into());
        }
        if sec.blocks.is_empty() {
            return Err(format!("分节「{}」没有积木", sec.title));
        }
        for b in &mut sec.blocks {
            b.kind = b.kind.trim().to_string();
            b.label = b.label.trim().to_string();
            b.code = b.code.trim().to_string();
            let kind_ok = b.kind.starts_with("ext_")
                && b.kind.len() > 4 && b.kind.len() <= 48
                && b.kind.chars().all(|c| c.is_ascii_lowercase()
                    || c.is_ascii_digit() || c == '_');
            if !kind_ok {
                return Err(format!(
                    "积木 kind「{}」不合格：须 ext_ 前缀小写字母/数字/下划线",
                    b.kind));
            }
            if kinds.contains(&b.kind) {
                return Err(format!(
                    "积木 kind「{}」与已有积木重复，请改名", b.kind));
            }
            kinds.push(b.kind.clone());
            if b.label.is_empty() || b.label.chars().count() > 32 {
                return Err(format!("积木 {} 的 label 为空或超过 32 字",
                                   b.kind));
            }
            if b.code.is_empty() || b.code.contains('\n') {
                return Err(format!(
                    "积木 {} 的 code 须为非空单行代码模板", b.kind));
            }
            if b.has_param && !b.code.contains("{param}") {
                return Err(format!(
                    "积木 {} 有参数槽但 code 缺 {{param}} 占位", b.kind));
            }
            if !b.has_param && b.code.contains("{param}") {
                return Err(format!(
                    "积木 {} 无参数槽但 code 含 {{param}} 占位", b.kind));
            }
            if b.bool_expr && !b.expr {
                return Err(format!(
                    "积木 {} 是布尔块时 expr 必须为 true", b.kind));
            }
            if b.expr {
                match b.sim {
                    Some(v) if v.is_finite() => {
                        if b.bool_expr {
                            b.sim = Some(if v != 0.0 { 1.0 } else { 0.0 });
                        }
                    }
                    _ => return Err(format!(
                        "表达式积木 {} 须给有限数值 sim（试运行模拟值）",
                        b.kind)),
                }
            }
            b.extension_id = ext.id.clone();
        }
    }
    ext.available = true;
    if ext.category.trim().is_empty() { ext.category = "AI生成".into(); }
    if ext.icon.trim().is_empty() { ext.icon = "智".into(); }
    if ext.tags.trim().is_empty() { ext.tags = "AI 自定义".into(); }
    Ok(ext)
}

/// 从 AI 回复里提取 Extension JSON 并校验：容忍 markdown 代码围栏
/// 与 JSON 前后说明文字，解析/校验失败把真实原因带出来。
#[allow(dead_code)] // 保留给已保存自定义扩展的校验/导入
pub(crate) fn parse_ai_extension(text: &str, existing: &[Extension])
                      -> Result<Extension, String> {
    let start = text.find('{')
        .ok_or_else(|| "AI 回复里没有 JSON 对象".to_string())?;
    let end = text.rfind('}')
        .ok_or_else(|| "AI 回复里没有完整的 JSON 对象".to_string())?;
    if end < start {
        return Err("AI 回复里的 JSON 不完整".into());
    }
    let ext: Extension = serde_json::from_str(&text[start..=end])
        .map_err(|e| format!("AI 生成的 JSON 解析失败：{e}"))?;
    validate_ai_extension(ext, existing)
}

// ----- 代码反向生成积木（基础版，真解析） -----
// 支持：print(单参数) / 赋值与 += -= / if-elif-else /
// for 变量 in range(...)·列表·变量·文本 / while / def+return /
// break / continue / pass / 注释 / time.sleep_ms / 列表.append；
// 表达式：数字/文本/真假/变量/比较/与或非/四则取模/括号/
// len·abs·round / 列表字面量 / 下标（自动换算 0 基->1 基）。
// 超出范围（import/class/try/with/lambda/字典/多参数 print/
// 等）整段拒绝并报行号，不生成半截积木链。

/// AI 生成代码提示词：只许输出反向解析器支持的受限 Python 子集，
/// 生成后走 parse_python_to_blocks 真解析，超范围整段拒绝报行号。
pub(crate) fn ai_blocks_messages(prompt: &str, context: &str)
    -> Vec<(String, String)> {
    let system = "你是 RobotBlocks 积木编程助教。根据需求只输出一段 Python 代码，它会被真解析成积木链。硬性规则：只输出代码本身，不要解释、不要 markdown 围栏；4 空格缩进；每行一条语句。可以使用：print 多参数、变量/下标/切片赋值、解包交换、复合赋值、if/elif/else、for（含 enumerate/zip/range 步长）、while、def（可带默认值）+return、break/continue/pass、# 注释、sleep_ms、列表方法、列表推导、字典、字符串方法、f-string、** 与 //、in 比较、三元表达式、try/except、len/int/str/sum/sorted 等常见内置函数。禁止：import 第三方库/class/with/async/未知硬件 API。需要传感器或电机时不要编造函数：用变量赋模拟值并加 # 注释说明，动作效果用 print 表示。变量名用英文小写加下划线。程序要能独立试运行，循环必须有退出条件。".to_string();
    let user = format!(
        "需求：{}\n\n当前程序上下文（仅供参考，默认生成新的独立积木链；只有需求明确说修改现有程序时才参考现有代码）：\n{}",
        prompt.trim(), context);
    vec![("system".into(), system), ("user".into(), user)]
}

/// AI 助手配置（参考 QwenPaw 模型导入）：服务商列表 + Base URL/API Key
/// + 拉取/手填模型列表 + 勾选启用模型 + 选默认模型。
/// AI 功能保留并显示在模块面板「AI 助手配置」页签，默认关闭不开启；
/// 不预置启用任何模型，
/// 未配置模型时不能生成代码。Key 只存本地 settings.json，
/// 界面密码框遮罩、不回显明文。
#[derive(Clone)]
pub(crate) struct AiProviderConfig {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) base_url: String,
    pub(crate) api_key: String,
    pub(crate) models: Vec<String>,
    pub(crate) enabled_models: Vec<String>,
    pub(crate) default_model: String,
}

/// AI 助教默认人格（仓库根 SOUL.md，编译时内嵌；用户可在面板改/重置）
pub(crate) const DEFAULT_SOUL: &str = include_str!("../SOUL.md");

#[derive(Clone)]
pub(crate) struct AiSettings {
    pub(crate) assistant_on: bool, // 启动开关只在「AI 助手配置」页签，默认关闭；悬浮助手与配置页共用此开关
    pub(crate) soul: String,
    pub(crate) selected_provider: String,
    pub(crate) providers: Vec<AiProviderConfig>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            assistant_on: false,
            soul: DEFAULT_SOUL.into(),
            selected_provider: "kilo".into(),
            providers: vec![
                AiProviderConfig::new("kilo", "Kilo Code",
                    "https://api.kilo.ai/api/gateway"),
                AiProviderConfig::new("deepseek", "DeepSeek",
                    "https://api.deepseek.com"),
                AiProviderConfig::new("qwen", "通义千问",
                    "https://dashscope.aliyuncs.com/compatible-mode/v1"),
                AiProviderConfig::new("openai", "OpenAI",
                    "https://api.openai.com/v1"),
                AiProviderConfig::new("ollama", "Ollama",
                    "http://localhost:11434/v1"),
                AiProviderConfig::new("custom", "自定义", ""),
            ],
        }
    }
}

/// Base URL 拼接口路径：容忍用户填完整 chat/completions 或 /models 地址
pub(crate) fn ai_endpoint(base_url: &str, path: &str) -> String {
    let mut base = base_url.trim().trim_end_matches('/').to_string();
    for suffix in ["/chat/completions", "/models"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            base = stripped.trim_end_matches('/').to_string();
            break;
        }
    }
    format!("{base}/{path}")
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars { return text.to_string(); }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("\n…（上下文过长，已截断）");
    out
}

/// SOUL 请求时压缩：去 markdown 标题/空行，超长截断。
/// 推理模型上下文更贵，上限更严；用户自定义 SOUL 同样受限。
pub(crate) fn compact_soul(soul: &str, reasoning: bool) -> String {
    let cleaned: Vec<&str> = soul.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    truncate_chars(&cleaned.join("\n"), if reasoning { 700 } else { 1400 })
}

/// 上下文分级（省 token）：简单问题不带程序代码，
/// 概念问题只带轻量信息，涉及当前程序/报错才带全量上下文。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum AiContextLevel { None, Light, Full }

pub(crate) fn classify_ai_context(prompt: &str, has_canvas: bool) -> AiContextLevel {
    let q = prompt.trim();
    // 明确指当前程序/积木/报错：全量（画布为空则降级轻量，没代码可带）
    const FULL: &[&str] = &["积木", "代码", "程序", "报错", "错误", "查错",
        "当前", "选中", "这块", "这个", "运行", "输出", "试运行",
        "为什么不动", "为什么没", "帮我看", "解释我", "练习提示"];
    if FULL.iter().any(|k| q.contains(k)) {
        return if has_canvas { AiContextLevel::Full }
            else { AiContextLevel::Light };
    }
    // 概念/学习类：轻量（变量/模块/扩展名 + 选中标签，不带代码和输出）
    const LIGHT: &[&str] = &["循环", "判断", "条件", "重复", "如果",
        "等待", "传感器", "电机", "变量", "模块", "函数", "列表",
        "怎么", "如何", "什么是", "区别", "练习", "学习"];
    if LIGHT.iter().any(|k| q.contains(k)) {
        return AiContextLevel::Light;
    }
    // 寒暄/闲聊/短问题：不带任何程序上下文
    AiContextLevel::None
}

/// 内置常见问题库（打包在程序里）：学生高频问题先本地匹配，
/// 命中直接答、0 token 不发请求；未命中再走 AI。
/// 具体条目排在通用条目前面，评分相同时先到先得。
pub(crate) struct Faq {
    pub(crate) title: &'static str,
    pub(crate) core: &'static [&'static str], // 核心词：至少命中一个才算
    pub(crate) keys: &'static [&'static str], // 辅助词：加分排优先
    pub(crate) answer: &'static str,
}

pub(crate) const FAQ: &[Faq] = &[
    Faq { title: "删除变量", core: &["删除变量", "删掉变量"],
        keys: &["变量", "不要了"],
        answer: "在左侧「变量」分类的变量列表里删。注意：画布上还在用这个变量的积木，试运行会报空值，先把那些积木改掉或删掉。" },
    Faq { title: "变量命名", core: &["命名", "变量名", "名字怎么取"],
        keys: &["变量", "取名"],
        answer: "变量名要短、能看懂意思，如 速度、计数、score。不要用空格，也不要和积木名字重样；一个程序里同一个变量只用一个名字。" },
    Faq { title: "赋值与比较", core: &["赋值", "等号"],
        keys: &["比较", "区别", "=="],
        answer: "「设 A 为 5」是赋值，把 5 放进变量 A；「比较」积木里的 = 是判断两边是否相等，结果是真或假。判断相等要用比较积木，不要用设变量。" },
    Faq { title: "输入框填值", core: &["输入框", "填值", "嵌入"],
        keys: &["填", "数字", "变量放", "槽"],
        answer: "点一下输入框就能直接打字填数字；也可以把变量、数字、运算等表达式积木拖进框里嵌入。框里已有积木时，属性框会显示「已嵌入」，点分离可以拿出来。空框试运行会报空值。" },
    Faq { title: "积木吸附", core: &["吸附", "拼不上", "接不上", "拖不动", "吸不上"],
        keys: &["积木", "拼接", "连接"],
        answer: "把积木前端中间对准目标：语句积木对准上一块的底部、表达式积木对准输入框、条件积木（六边形）只能进条件框、数值积木（胶囊形）只能进数值框，形状对了才会吸。靠近时会出现金色动态框，框停得越久越实、吸附越稳，停稳再松手更容易吸上；嵌套时框在外层就吸外层、移到内层才吸内层。" },
    Faq { title: "嵌套积木", core: &["嵌套", "放进", "塞进", "腔"],
        keys: &["循环里", "如果里", "里面"],
        answer: "「如果」「重复执行」这类 C 形积木中间是空腔，把要执行的积木拖进空腔里松手，就会嵌套进去。嵌套的积木属于外层，条件成立/循环时才会执行。" },
    Faq { title: "删除积木", core: &["删除积木", "删积木", "怎么删"],
        keys: &["删除", "去掉"],
        answer: "三种删法：把积木拖回左侧功能区、把鼠标指针拖进右下角垃圾桶松手（只看指针，长积木扫过不删）、或右键积木选删除（选中后按 Delete 键也可以）。删错了按 Ctrl+Z 撤销。" },
    Faq { title: "复制积木", core: &["复制", "拷贝"],
        keys: &["积木", "一份"],
        answer: "右键（或双击）积木，在属性框里选复制，就会得到一份一样的积木链，拖到需要的位置再改参数。" },
    Faq { title: "撤销重做", core: &["撤销", "撤回", "重做", "恢复"],
        keys: &["删错", "后悔"],
        answer: "Ctrl+Z 撤销，Ctrl+Shift+Z 或 Ctrl+Y 重做，右侧终端区也有按钮。最多能撤 100 步。" },
    Faq { title: "保存打开", core: &["保存", "打开文件", "存档", "rblocks"],
        keys: &["文件", "丢了", "恢复程序"],
        answer: "顶栏「文件」里保存/打开，文件是 .rblocks 格式。软件还会自动保存，意外关闭后重新打开会恢复上次的积木；重要作品记得另存一份文件。" },
    Faq { title: "死循环", core: &["死循环", "停不下来", "一直运行", "一直重复"],
        keys: &["循环", "卡住"],
        answer: "多半是循环条件永远不变：检查循环里有没有让变量变化（如 A 增加 1），「重复执行直到」的条件能不能变真。试运行有保护，超过上限会自动停并报错，不会真卡死。" },
    Faq { title: "空值报错", core: &["空值", "空框", "没填"],
        keys: &["报错", "错误"],
        answer: "有输入框是空的。逐个检查积木上的框：填数字、拖入变量，或嵌入表达式积木。变量也要先「设 A 为」给个值再使用，不然也是空值。" },
    Faq { title: "程序没反应", core: &["没反应", "不动", "不执行", "没效果"],
        keys: &["为什么", "怎么办"],
        answer: "按顺序查：①积木是不是拼成一条链（散着的链有「程序开始」帽子时不会跑）；②输入框有没有空值；③「如果」的条件是不是真；④循环次数是不是 0。改完再试运行看输出。" },
    Faq { title: "试运行没输出", core: &["试运行", "没输出", "没有输出"],
        keys: &["运行", "结果", "输出"],
        answer: "试运行是真执行，但只显示「输出」积木的值和报错，不显示动作过程。没输出先看：有没有输出积木、输出积木在不在被执行的链上、条件/循环有没有真的走到它。" },
    Faq { title: "传感器模拟值", core: &["传感器", "模拟值", "摇杆"],
        keys: &["固定", "试运行", "真机"],
        answer: "试运行时摇杆 X/Y 轴、WiFi 已连接/信号强度返回的是模拟值，不是真机数据，所以每次一样；引脚和参数范围会真校验报错。下载到真硬件后才会读真实数值；现在可以先把逻辑搭对。" },
    Faq { title: "功能模块清单", core: &["功能模块", "通用模块", "模块有哪些", "智能小车", "传感器模块"],
        keys: &["模块", "舵机", "蜂鸣器", "显示屏", "摇杆", "wifi"],
        answer: "内置通用模块七个：舵机、LED 灯、蜂鸣器、电机、显示屏（SSD1306，I2C/SPI、分辨率宽高可自填、地址/引脚可设）、摇杆、WiFi。积木自带引脚参数、不指向具体开发板，MicroPython 与 Arduino 下载都注入/生成真机驱动（WiFi 仅 ESP32 板，选其它板下载会报错点名）。智能小车与传感器模块已删除，旧程序里残留的这类积木试运行/下载会报未知积木，请删除后改用通用模块或硬件引脚积木。" },
    Faq { title: "串口连接", core: &["串口", "com口", "波特率"],
        keys: &["连接", "没找到", "监视"],
        answer: "顶栏「串口」里选端口和波特率再连接，监视窗口能看收发数据；右侧终端快捷里也有「串口监视」按钮，可直接开关监视窗口。下载程序也用这里选的端口和波特率，不另开烧录面板。列表里没有端口：检查 USB 线、驱动，以及端口有没有被别的软件占用。" },
    Faq { title: "开发板导入", core: &["开发板", "openmv", "k230", "esp32", "arduino", "下载到"],
        keys: &["导入", "硬件", "板子", "模块"],
        answer: "开发板在顶栏「串口」菜单里点板子名选择（55 块常用板分类+搜索）；模块面板在分类栏底部，应用面板式图标网格，点格子启用/停用功能模块。独立模块把 GitHub 链接粘到面板顶部导入框即可导入（仓库根目录放 robotblocks-extension.json），也可以点应用面板末尾加号格选择本地 .json 模块文件导入，导入后功能列表新增分类，试运行是模拟值。" },
    Faq { title: "下载到开发板", core: &["下载程序", "下载到开发板", "main.py", "怎么下载"],
        keys: &["下载", "开发板", "串口", "烧录"],
        answer: "先在顶栏「串口」里选好开发板的端口、波特率和开发板，再点右侧「试运行」旁的「下载」。选 MicroPython 时，积木生成 MicroPython 经串口写成板端 main.py、校验后重启运行，板子需已运行 MicroPython；点板子名打开选择器，按 Arduino/ESP32/ESP8266/STM32/Raspberry Pi/其他分类或搜索选精选常用板（56 块）时：ESP32/STM32 板走内核后端，积木编译成字节码发给板端 Rust 内核，板子没烧内核会自动用软件内置固件烧录再下程序，不用装烧录软件（STM32 首次需 BOOT0 接高电平按 RST）；其他板积木生成 Arduino 程序由 PlatformIO 编译上传（没装 PlatformIO 会自动安装，需要 Python 3.9+ 或 VS Code PlatformIO 插件）。进度和结果显示在输出区。下载是软件配套功能，只有一个按键。若 MicroPython 目标报检测到 ESP-IDF 日志，说明串口通信正常、只是板子运行的不是 MicroPython，需先给板子装 MicroPython 固件一次，或改选对应的开发板。没检测到串口先检查 USB 线和驱动。" },
    Faq { title: "模块面板", core: &["模块面板", "扩展面板"],
        keys: &["打开", "在哪", "芯片"],
        answer: "点分类栏最底部的芯片图标打开模块面板，里面有模块、AI 助手配置、代码反向生成三个页签，面板可以拖动和缩放。AI 助手默认关闭，启动开关只在「AI 助手配置」页签里；开启后右下角显示悬浮助手，悬浮与配置页共用模型和功能，可对话、查错和生成代码；悬浮面板标题行可新建对话、打开对话列表切换或删除对话，各对话历史和草稿互不串，重启后仍保留。" },
    Faq { title: "AI 模型配置", core: &["模型配置", "配置ai", "配置模型", "连通测试", "闪电", "api key", "apikey"],
        keys: &["ai", "模型", "连接", "测试"],
        answer: "模块面板「AI 助手配置」页签：选服务商→拉取模型列表（或手填）→勾选启用→选默认模型。模型行尾的小闪电可以单独测这个模型通不通，显示延迟或失败原因。助教推荐非推理的免费模型。" },
    Faq { title: "AI 耗 token", core: &["token", "推理模型", "太慢", "耗额度"],
        keys: &["ai", "慢", "贵"],
        answer: "带「推理」标记的模型思考很耗 token 还容易空回复，助教换非推理模型（如 kilo-auto/free）更快。常见问题会先本地匹配直接答、0 token；相同问题也会走缓存。" },
    Faq { title: "SOUL 人格", core: &["soul", "人格"],
        keys: &["ai", "助教", "语气"],
        answer: "SOUL 是 AI 助教的人格说明，默认收起，在模块面板「AI 助手配置」里点「查看 SOUL」展开后可以改、单独保存，也能打开/导出 SOUL.md 文件，改乱了可以重置为默认。" },
    Faq { title: "AI 生成代码", core: &["生成代码模式", "ai生成代码", "生成积木模式", "描述生成"],
        keys: &["ai", "生成", "程序"],
        answer: "悬浮助手和模块面板「AI 助手配置」都能生成代码：直接描述想要的程序，生成后会弹出代码反向生成窗口，检查后点「解析并生成积木」。" },
    Faq { title: "代码反向生成", core: &["反向生成", "代码变积木", "粘贴代码"],
        keys: &["python", "解析"],
        answer: "右侧「查看代码」旁点「反向生成」（或模块面板「代码反向生成」页签）粘贴 Python 代码，点解析就生成积木链。代码框不固定，填满面板，滚动条吸附右侧边栏，长代码双向滚动、超长行不换行。支持基础语法（print/赋值/if/for/while/def 等）、三引号文档字符串、常见库 import（无操作/模拟），超出范围会报行号、整段不生成，改掉那行再试。" },
    Faq { title: "目标语言", core: &["micropython", "python区别", "目标语言"],
        keys: &["代码", "区别"],
        answer: "设置里可以切换生成 Python 还是 MicroPython，点右侧「查看代码」打开独立面板会跟着变。积木逻辑一样，区别主要在导入库的写法，MicroPython 是给开发板用的精简版。" },
    Faq { title: "硬件通用积木", core: &["硬件分类", "引脚", "高电平", "低电平", "pwm", "i2c", "spi", "中断", "定时器"],
        keys: &["硬件", "开发板", "串口", "延时"],
        answer: "「硬件」分类是不同开发板通用的基础积木：引脚模式/数字读写/模拟读/PWM、串口、I2C、SPI、延时、中断、定时器。参数各占一槽一句话读顺，如将引脚【D13】设为【输出】；引脚槽点开下拉按 ATmega328P 编号选（数字 D0-D13/A0-A5、模拟 A0-A5、PWM D3/D5/D6/D9/D10/D11、中断 D2/D3），下拉下方还有自定义引脚输入框，适配其它主板可填 GPIO21/PA5/P1_13/38 等（回车或点确定，自动大写归一）；模式/电平/波特率/触发方式/总线号/定时器编号是锁定下拉槽，只能在写死的几样里选、不能嵌入变量等表达式顶替；引脚槽和占空比/延时等数值槽可嵌入表达式。有固定范围的值（PWM占空比/SPI字节0-255、舵机角度0-180、舵机速度-100到100、电机速度0-100、蜂鸣频率31-8000、亮度0-255）点槽或右键属性框里有横滑块，滑块出不了界，手打超范围确认时自动钳到边界；嵌入变量算出超范围值试运行会报错。默认值已填好。点试运行旁「下载」会注入通用 MicroPython hw 驱动经串口写到开发板运行；板级专属功能靠外部导入开发板模块添加。" },
    Faq { title: "跳出与继续", core: &["跳出循环", "跳出", "break", "continue"],
        keys: &["继续", "循环"],
        answer: "「跳出循环」立刻结束当前循环；「继续」跳过这一轮剩下的积木，直接进入下一轮。两个都只能放在循环里面。" },
    Faq { title: "遍历", core: &["遍历", "for循环", "for each"],
        keys: &["列表", "逐个", "每个"],
        answer: "「遍历」把列表（或范围）里的东西一个一个拿出来，腔里的积木对每个元素执行一次。适合逐个处理一串数据，如输出列表每一项。" },
    Faq { title: "重复执行直到", core: &["重复执行直到", "直到", "until", "while"],
        keys: &["循环", "条件", "区别"],
        answer: "「重复执行直到」：条件为假就一直执行腔里积木，条件变真就停。和「重复执行 N 次」的区别：一个看条件、一个数次数。记得在腔里让条件能变化，不然死循环。" },
    Faq { title: "重复执行", core: &["重复执行", "循环", "loop"],
        keys: &["次数", "几遍", "一直"],
        answer: "「重复执行 N 次」把腔里的积木做 N 遍，次数不设上限。先想清楚要重复的是哪几块，把它们嵌进腔里，次数填在框里；想中途停用「跳出循环」。" },
    Faq { title: "否则如果", core: &["否则如果", "elif"],
        keys: &["如果", "条件"],
        answer: "多个条件依次判断用「否则如果」：把它嵌进「如果否则」的否则腔里，上一个条件不成立才看下一个，顺序从上到下。" },
    Faq { title: "如果否则", core: &["如果否则", "否则", "else"],
        keys: &["如果", "条件"],
        answer: "「如果否则」：条件为真执行上腔，为假执行否则腔，二选一。条件框里放比较/与或非这类六边形积木。" },
    Faq { title: "条件判断", core: &["如果", "条件判断", "判断", "if"],
        keys: &["条件", "成立"],
        answer: "「如果那么」：条件为真才执行腔里的积木。条件框放比较（如 A < 10）或与/或/非；只填一个数字不是条件，会报错。" },
    Faq { title: "比较大小", core: &["比较", "大于", "小于", "等于"],
        keys: &[">", "<", "大小", "运算符"],
        answer: "「比较」积木左右两个框填数值或变量，中间是运算符，双击积木在属性框里改 >、<、=、>=、<=、!=。比较结果是真/假，拖进「如果」的条件框用。" },
    Faq { title: "与或非", core: &["与或", "逻辑运算", "并且", "或者", "取反"],
        keys: &["与", "或", "非", "and", "or", "not"],
        answer: "「与」：两边都真才真；「或」：一边真就真；「非」：真变假、假变真。把多个比较积木组合起来放进条件框。" },
    Faq { title: "真与假", core: &["真假", "布尔", "true", "false"],
        keys: &["真", "假", "条件"],
        answer: "真/假是条件的结果：比较成立是真，不成立是假。「真假」积木可以直接给出真或假，常用来测试条件分支。" },
    Faq { title: "变量增加", core: &["变量增加", "增加", "计数器"],
        keys: &["变量", "+=", "加一"],
        answer: "「A 增加 1」等于 A = A + 1，计数常用。先「设 A 为 0」，循环里每次「A 增加 1」，就能数次数。增加的数也可以是负数，那就是减少。" },
    Faq { title: "设变量", core: &["设变量", "给变量赋值", "变量赋值"],
        keys: &["设", "为", "变量"],
        answer: "「设 A 为 5」把 5 存进变量 A，之后用「变量 A」积木就能取出这个值。变量用之前要先设值，不然试运行报空值。" },
    Faq { title: "变量", core: &["变量", "variable"],
        keys: &["是什么", "怎么用", "新建", "创建"],
        answer: "变量像一个带名字的盒子，能存一个会变的值。在「变量」分类新建后，有三块：设 A 为（存）、A 增加（改）、变量 A（取）。计数、速度、分数都适合用变量。" },
    Faq { title: "输出", core: &["输出", "print", "打印"],
        keys: &["显示", "结果"],
        answer: "「输出」积木把框里的值显示到右侧输出区，试运行只显示输出值和报错。调试时在关键位置加输出，就能看到变量变成了多少。" },
    Faq { title: "等待", core: &["等待", "延时", "sleep"],
        keys: &["毫秒", "停一下", "秒"],
        answer: "「等待」默认 1000 毫秒，右键属性框可切换毫秒/秒，1000 毫秒 = 1 秒。动作之间加等待，效果才看得清。" },
    Faq { title: "程序开始", core: &["程序开始", "帽子", "入口"],
        keys: &["开始", "第一块"],
        answer: "「程序开始」是帽子块，放在链最上面。有帽子时试运行只跑帽子下面这条链，散着的其他链不跑；没有帽子则所有链都跑。" },
    Faq { title: "执行顺序", core: &["顺序", "先执行", "从上到下"],
        keys: &["执行", "流程"],
        answer: "积木从上到下依次执行；嵌在「如果/循环」腔里的，在条件成立/每轮循环时执行。想改变顺序就调整拼接位置。" },
    Faq { title: "列表", core: &["列表", "list", "数组"],
        keys: &["添加", "取项", "长度", "第几"],
        answer: "列表能存一串数据：「列表」创建、「向列表添加」加元素、「取项」按序号取（从 1 开始数）、「长度」数个数。配合遍历可以逐个处理。" },
    Faq { title: "文本运算", core: &["文本", "连接文本", "字符串"],
        keys: &["连接", "长度", "字符", "包含"],
        answer: "文本积木在数学/数据分类：连接把两段拼起来，文本长度数字符个数，文本字符取第几个字，包含判断有没有某段文字。" },
    Faq { title: "输入积木", core: &["输入积木", "input"],
        keys: &["输入", "键盘"],
        answer: "「输入」积木运行时让用户打字输入。试运行时会弹出输入框，填好点确定（或回车）就继续执行，取消则停止试运行；循环里多次输入会逐个弹窗。" },
    Faq { title: "模块与返回", core: &["模块", "函数", "自定义积木", "返回", "调用"],
        keys: &["定义", "打包", "参数"],
        answer: "把一组积木打包成模块：先在「模块」分类建模块，用「定义」腔装积木，之后「调用」就能重复用。定义和「程序开始」同属帽子类型、独立放画布，不用接进主链；调用接在程序开始下方。定义里放「返回」积木，调用表达式就能拿到结果值。" },
    Faq { title: "类与对象", core: &["class", "类与对象", "对象", "self"],
        keys: &["__init__", "方法", "实例", "属性", "继承"],
        answer: "代码反向生成支持 class：类里写 __init__ 初始化、self.属性 保存数据、方法定义行为，类名() 创建对象，对象.属性 读、对象.方法() 调用，支持继承和 super()。append 支持 self.列表.append(元素)、元组参数和嵌套列表。" },
    Faq { title: "随机数", core: &["随机", "random"],
        keys: &["抽奖", "任意"],
        answer: "「随机」积木在最小到最大之间随机取一个数（含两端），每次运行可能不同。做抽奖、随机方向都用它。" },
    Faq { title: "取余与运算", core: &["取余", "余数", "四则", "运算积木"],
        keys: &["加减乘除", "%", "模"],
        answer: "「运算」积木选 +、-、*、/ 或取余 %：取余是除法的余数，如 7 % 3 = 1，常用来判断奇偶。左右框可以嵌入变量或别的运算。" },
    Faq { title: "数学函数", core: &["数学函数", "绝对值", "平方根", "四舍五入"],
        keys: &["开方", "取整"],
        answer: "「数学函数」积木双击可选绝对值、向下/向上取整、平方根、三角函数等；「四舍五入」单独一块。框里填数值或变量。" },
    Faq { title: "范围", core: &["范围积木", "range"],
        keys: &["范围", "从几到几"],
        answer: "「范围」生成从起始到结束的一串数，常配「遍历」逐个取，如遍历范围 1 到 5 就是依次处理 1、2、3、4、5。" },
    Faq { title: "记事本", core: &["注释", "记事本"],
        keys: &["说明", "备注"],
        answer: "注释不在积木栏里：右键任意积木，点「记事本」打开记事本写说明，内容随积木保存，生成代码时写成该积木上方的 # 注释。有内容的积木，右键菜单「记事本」后带圆点。" },
    Faq { title: "搜索积木", core: &["搜索", "找不到积木", "找积木"],
        keys: &["积木", "在哪"],
        answer: "右侧面板上方有搜索框，输入名字或意思（如「延时」「大于」）就能找到积木，点一下创建、拖出来放画布，也可以定位到左侧列表。" },
    Faq { title: "画布缩放整理", core: &["缩放", "画布", "整理积木", "积木不见了"],
        keys: &["放大", "缩小", "平移", "找不到"],
        answer: "画布右下角 +、- 调缩放，复位把缩放回 1 并以全部积木的几何中心对齐画布中心，拖空白处平移。积木太乱时右键空白选「整理积木」自动排齐。" },
    Faq { title: "扩展导入", core: &["扩展", "导入功能"],
        keys: &["启用", "停用", "github", "链接"],
        answer: "模块面板是应用面板式图标网格，点格子导入/停用已开通模块；独立模块粘贴 GitHub 链接到顶部导入框导入，或点末尾加号格选择本地 .json 模块文件导入。导入后功能列表新增对应分类；停用后分类消失，画布上残留的该模块积木试运行会报错说明。" },
    Faq { title: "练习建议", core: &["练习", "练什么", "题目"],
        keys: &["学习", "下一步"],
        answer: "可以按顺序练：①输出计数 1 到 10（变量+循环）；②判断分数及格（如果否则）；③猜数字（随机+重复执行直到）；④列表求和（遍历）。做完把程序发给我，我帮你看思路。" },
    Faq { title: "解释积木", core: &["积木什么意思", "积木作用", "解释积木"],
        keys: &["解释", "什么意思"],
        answer: "选中一块积木再问我，我能结合你的程序解释。通用规律：语句积木上下拼、表达式积木（胶囊）进数值框、条件积木（六边形）进条件框、C 形积木腔里装要执行的积木。" },
];

/// 本地 FAQ 匹配：核心词命中才算，辅助词加分；涉及当前程序/
/// 选中积木/查错/生成程序的提问不拦截，交给终端输出识别/AI。
pub(crate) fn faq_score_match(q: &str) -> Option<&'static Faq> {
    let mut best: Option<(&Faq, usize)> = None;
    for faq in FAQ {
        let core_hits = faq.core.iter().filter(|k| q.contains(*k)).count();
        if core_hits == 0 { continue; }
        let score = core_hits * 4
            + faq.keys.iter().filter(|k| q.contains(*k)).count();
        if best.map_or(true, |(_, s)| score > s) {
            best = Some((faq, score));
        }
    }
    best.map(|(faq, _)| faq)
}

pub(crate) fn normalize_faq_text(text: &str) -> String {
    text.trim().to_lowercase().chars()
        .filter(|c| !c.is_whitespace()
            && !"，。？！、；：,.?!;:\"'「」《》".contains(*c))
        .collect()
}

pub(crate) fn match_faq(prompt: &str) -> Option<&'static Faq> {
    let q = normalize_faq_text(prompt);
    if q.is_empty() { return None; }
    const CONTEXT_ONLY: &[&str] = &["当前", "选中", "这块", "这个积木",
        "我的程序", "我的积木", "帮我查错", "帮我看", "解释我",
        "帮我做", "帮我写", "做一个程序", "写一个程序", "生成一个"];
    if CONTEXT_ONLY.iter().any(|k| q.contains(k)) { return None; }
    faq_score_match(&q)
}

/// 是否把悬浮输入路由到与模块面板相同的代码生成流程。
/// 明确要求产出代码/程序/积木时直接生成并弹出反向窗口；
/// 问功能在哪、为什么失败、概念怎么理解仍走普通对话。
pub(crate) fn ai_prompt_wants_code_generation(prompt: &str) -> bool {
    let q = normalize_faq_text(prompt);
    if q.is_empty() { return false; }
    // 问功能本身/故障/位置：走普通对话，不触发生成
    const ABOUT_FEATURE: &[&str] = &["生成代码在哪", "生成代码怎么用",
        "生成代码入口", "生成失败", "解析失败", "为什么不能生成",
        "生成不了", "生成不出来", "在哪生成", "哪里生成",
        "生成代码功能", "代码生成在哪", "代码生成怎么用"];
    if ABOUT_FEATURE.iter().any(|k| q.contains(k)) { return false; }
    // 直接点名产出
    const DIRECT: &[&str] = &["生成代码", "生成积木", "生成程序",
        "写代码", "写程序", "编程序", "代写", "完整代码",
        "代码给我", "把代码发", "直接给代码", "输出代码",
        "贴出代码", "来段代码", "写段代码", "generatecode",
        "generateaprogram", "writecode", "writeaprogram",
        "codefor"];
    if DIRECT.iter().any(|k| q.contains(k)) { return true; }
    // 产出动词 + 产出对象（中间可隔需求描述）
    const VERBS: &[&str] = &["帮我写", "帮我做", "帮我生成", "帮我编",
        "帮我实现", "给我写", "给我做", "给我生成", "写一个", "写个",
        "做一个", "做个", "生成一个", "生成个", "编一个", "编个",
        "实现一个", "来一个", "来个", "给我一个", "给我个"];
    const OBJECTS: &[&str] = &["代码", "程序", "积木", "算法",
        "python", "micropython", "脚本", "函数", "pid", "循迹",
        "避障", "小车", "机器人", "排序", "游戏"];
    VERBS.iter().any(|v| q.contains(v))
        && OBJECTS.iter().any(|o| q.contains(o))
}

/// 按终端输出匹配 FAQ：用户问输出/报错/结果时，
/// 先拿最近终端输出去 FAQ 库里匹配对应条目（如空值/死循环），
/// 命中本地直答；未命中才把终端输出（不带积木代码）发给 AI 得出结果。
pub(crate) fn match_faq_terminal(prompt: &str, output: &[OutputLine])
    -> Option<&'static Faq> {
    const ASK_TERMINAL: &[&str] = &["终端", "输出", "报错", "错误",
        "结果", "看看", "分析", "什么意思", "为什么", "怎么回事",
        "没反应", "不动", "试运行", "运行"];
    if !ASK_TERMINAL.iter().any(|k| prompt.contains(k)) {
        return None;
    }
    let recent = output.iter().rev().take(12)
        .collect::<Vec<_>>().into_iter().rev()
        .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    let q = normalize_faq_text(&recent);
    if q.is_empty() { return None; }
    faq_score_match(&q)
}

/// token 粗估：中文约 1 字 1 token，ASCII 约 4 字 1 token。
/// 只作用量估算展示，服务商返回 usage 时以真实值为准。
pub(crate) fn estimate_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut wide = 0usize;
    for c in text.chars() {
        if c.is_ascii() { ascii += 1; } else { wide += 1; }
    }
    wide + ascii.div_ceil(4)
}

pub(crate) fn estimate_messages_tokens(messages: &[(String, String)]) -> usize {
    // 每条消息另加角色/分隔开销约 4 token
    messages.iter().map(|(_, c)| estimate_tokens(c) + 4).sum()
}

/// 历史摘要压缩：最近几轮原文保留，更早的在本地抽取式压成一段，
/// 不额外发请求做摘要（那反而耗 token）。只留问题要点和回答首句。
pub(crate) fn summarize_ai_history(older: &[(bool, String)]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (is_user, text) in older {
        let t = text.trim();
        if t.is_empty() { continue; }
        if *is_user {
            parts.push(format!("问：{}",
                truncate_chars(t, 40).replace('\n', " ")));
        } else {
            let first = t.split(['。', '\n']).next().unwrap_or(t);
            parts.push(format!("答：{}",
                truncate_chars(first, 60).replace('\n', " ")));
        }
    }
    truncate_chars(&parts.join("；"), 400)
}

/// 回答缓存键：模型 + 问题 + 上下文指纹。程序改了上下文变，
/// 键随之变，不会拿旧程序的答案糊弄；相同问题同上下文直接复用。
pub(crate) fn ai_cache_key(model: &str, prompt: &str, context: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    model.hash(&mut h);
    prompt.trim().hash(&mut h);
    context.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// max_tokens 自适应：简单问题小额度、查错解释大额度；
/// 推理模型另加思考余量防空正文，但不再一律拉满。
pub(crate) fn ai_adaptive_max_tokens(model: &str, level: AiContextLevel) -> u32 {
    let base = match level {
        AiContextLevel::None => 400,
        AiContextLevel::Light => 700,
        AiContextLevel::Full => 1000,
    };
    if model_is_reasoning(model) { base + 1800 } else { base }
}

/// 生成类（积木/扩展 JSON）额度：按描述长度估，封顶防失控。
pub(crate) fn ai_generation_max_tokens(model: &str, prompt: &str,
                            base: u32, cap: u32) -> u32 {
    let est = base + (prompt.chars().count() as u32) * 2;
    let est = est.min(cap);
    if model_is_reasoning(model) { (est + 1400).min(3200) } else { est }
}

/// AI 回复：正文 + 服务商真实 usage（有才有，没有用本地估算）
pub(crate) struct AiReply {
    pub(crate) text: String,
    pub(crate) usage: Option<(u64, u64, u64)>, // 输入/输出/总 token
}

pub(crate) fn parse_ai_usage(text: &str) -> Option<(u64, u64, u64)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let u = value.get("usage")?;
    let get = |keys: &[&str]| keys.iter()
        .find_map(|k| u.get(k).and_then(|v| v.as_u64()));
    let input = get(&["prompt_tokens", "input_tokens"])?;
    let output = get(&["completion_tokens", "output_tokens"])
        .unwrap_or(0);
    let total = get(&["total_tokens"]).unwrap_or(input + output);
    Some((input, output, total))
}

pub(crate) fn ai_payload(model: &str, messages: &[(String, String)],
              max_tokens: u32) -> serde_json::Value {
    serde_json::json!({
        "model": model,
        "messages": messages.iter().map(|(role, content)| {
            serde_json::json!({"role": role, "content": content})
        }).collect::<Vec<_>>(),
        "temperature": 0.4,
        "max_tokens": max_tokens,
        "stream": false,
    })
}

/// 从字符串/分段数组/嵌套对象里提取文本，兼容各家 OpenAI 兼容格式：
/// content 字符串、[{type:"text",text}]、[{type:"output_text",text}]、
/// [{content:"..."}]、纯字符串数组。
pub(crate) fn ai_text_of(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(t)) => t.trim().to_string(),
        Some(serde_json::Value::Array(parts)) => parts.iter()
            .map(|part| match part {
                serde_json::Value::String(t) => t.clone(),
                _ => ["text", "content", "output_text", "value"].iter()
                    .find_map(|k| {
                        let v = part.get(k)?;
                        let t = ai_text_of(Some(v));
                        (!t.is_empty()).then_some(t)
                    }).unwrap_or_default(),
            }).collect::<Vec<_>>().join("").trim().to_string(),
        Some(obj @ serde_json::Value::Object(_)) =>
            ["text", "content", "output_text", "value"].iter()
                .find_map(|k| {
                    let t = ai_text_of(obj.get(k));
                    (!t.is_empty()).then_some(t)
                }).unwrap_or_default(),
        _ => String::new(),
    }
}

/// 解析 OpenAI 兼容响应。兼容：
/// - choices[0].message.content 字符串/分段数组
/// - 推理模型 content 为空、只有 reasoning_content/reasoning
/// - choices[0].text（旧 completions）、delta.content（流式残片）
/// - 顶层 output_text / response
/// 空内容时报错带 finish_reason 与响应摘要，方便排查，不装作答上了。
pub(crate) fn parse_ai_response(text: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("AI 响应不是有效 JSON：{e}；响应摘要：{}",
            truncate_chars(text.trim(), 300)))?;
    if let Some(err) = value.get("error") {
        if !err.is_null() {
            let msg = err.get("message").and_then(|m| m.as_str())
                .map(|m| m.to_string())
                .or_else(|| err.as_str().map(|m| m.to_string()))
                .unwrap_or_else(|| err.to_string());
            if !msg.trim().is_empty() {
                return Err(format!("AI 接口报错：{msg}"));
            }
        }
    }
    let choice = value.get("choices").and_then(|c| c.get(0));
    let message = choice.and_then(|c| c.get("message"))
        .or_else(|| choice.and_then(|c| c.get("delta")));
    let finish = choice.and_then(|c| c.get("finish_reason"))
        .and_then(|f| f.as_str()).unwrap_or("");
    // 正文优先：message.content → choice.text → 顶层 output_text/response
    let mut answer = ai_text_of(message.and_then(|m| m.get("content")));
    if answer.is_empty() {
        answer = ai_text_of(choice.and_then(|c| c.get("text")));
    }
    if answer.is_empty() {
        answer = ai_text_of(value.get("output_text"));
    }
    if answer.is_empty() {
        answer = ai_text_of(value.get("response"));
    }
    answer = strip_think_tags(&answer);
    if !answer.is_empty() {
        return Ok(answer);
    }
    // 正文为空：看推理字段。finish=length 说明思考耗尽输出额度，
    // 正文根本没生成，如实报错让用户换模型/重试，不拿思考过程冒充答案；
    // 正常结束却只有 reasoning 的服务商，把它当答案返回。
    let reasoning = ["reasoning_content", "reasoning", "reasoning_text"]
        .iter().find_map(|k| {
            let t = ai_text_of(message.and_then(|m| m.get(k)));
            (!t.is_empty()).then_some(t)
        }).unwrap_or_default();
    let summary = truncate_chars(text.trim(), 500);
    if !reasoning.is_empty() && finish != "length" {
        return Ok(strip_think_tags(&reasoning));
    }
    let hint = match finish {
        "length" => "模型输出被截断（finish_reason=length），                     多为推理模型思考耗尽额度，请重试或换非推理/免费模型",
        "content_filter" => "内容被服务商过滤（finish_reason=content_filter），请换个问法",
        "tool_calls" | "function_call" =>
            "模型只返回了工具调用、没有文字内容，请换模型重试",
        _ if !reasoning.is_empty() =>
            "模型只返回了推理过程、没有正文，请重试或换模型",
        _ => "响应里没有可用的文字内容，请检查模型名是否支持对话",
    };
    Err(format!("AI 没有返回内容：{hint}；响应摘要：{summary}"))
}

/// 阻塞调用，须在后台线程里跑，避免卡 UI。Key 非空才带 Authorization。
pub(crate) fn ai_chat(provider: AiProviderConfig, model: String,
           messages: Vec<(String, String)>, max_tokens: u32)
    -> Result<AiReply, String> {
    provider.validate_base()?;
    let body = ai_payload(model.trim(), &messages, max_tokens).to_string();
    let mut request = ureq::post(&provider.chat_endpoint())
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(60));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.send_string(&body) {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取 AI 响应失败：{e}"))?;
            let usage = parse_ai_usage(&text);
            parse_ai_response(&text)
                .map(|answer| AiReply { text: answer, usage })
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = resp.into_string().unwrap_or_default();
            let detail = truncate_chars(detail.trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，请检查 Base URL 和模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("AI 请求失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("AI 请求失败（网络）：{e}")),
    }
}

/// 解析 /models 响应：OpenAI 兼容 data[].id，也兼容 models[] 字符串/对象。
/// 免费模型判定：Kilo/OpenRouter 命名惯例 xxx:free、kilo-auto/free、
/// beam-free、free-xxx 段；普通含 free 子串的名字（如 freedom）不算
pub(crate) fn model_is_free(model: &str) -> bool {
    let m = model.to_lowercase();
    m.contains(":free") || m.ends_with("/free")
        || m.contains("-free") || m.contains("/free-")
        || m.starts_with("free-") || m == "free"
}

/// 推理模型判定：按模型名标记 reasoning/thinking/reasoner/
/// deepseek-r1/o1/o3/o4/qwq 等段；普通含 r1/o1 子串的段
/// （如 turbo1、pro1）不误判。推理模型思考耗额度、
/// 正文易为空，助教推荐非推理。
pub(crate) fn model_is_reasoning(model: &str) -> bool {
    let m = model.to_lowercase();
    if m.contains("reasoning") || m.contains("thinking")
        || m.contains("reasoner") {
        return true;
    }
    m.split(|c: char| matches!(c, '/' | '-' | '_' | ':' | '.'))
        .any(|seg| matches!(seg,
            "r1" | "o1" | "o3" | "o4" | "qwq" | "think"))
}

/// 模型列表筛选（学 QwenPaw）：搜索子串（多关键词全命中）+
/// 只看免费 + 只看已启用 + 只看非推理，四者叠加
pub(crate) fn model_matches_filter(model: &str, query: &str,
                        free_only: bool, enabled_only: bool,
                        non_reasoning_only: bool,
                        enabled: &[String]) -> bool {
    if free_only && !model_is_free(model) { return false; }
    if non_reasoning_only && model_is_reasoning(model) {
        return false;
    }
    if enabled_only && !enabled.iter().any(|m| m == model) {
        return false;
    }
    let lower = model.to_lowercase();
    query.to_lowercase().split_whitespace()
        .all(|kw| lower.contains(kw))
}

pub(crate) fn parse_ai_models(text: &str) -> Result<Vec<String>, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("模型列表不是有效 JSON：{e}"))?;
    if let Some(err) = value.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str())
            .map(|m| m.to_string()).unwrap_or_else(|| err.to_string());
        return Err(format!("拉取模型失败：{msg}"));
    }
    let items = value.get("data").and_then(|v| v.as_array())
        .or_else(|| value.get("models").and_then(|v| v.as_array()))
        .cloned().unwrap_or_default();
    let mut models: Vec<String> = items.iter().filter_map(|item| {
        item.as_str().map(|t| t.to_string())
            .or_else(|| item.get("id").and_then(|t| t.as_str())
                .map(|t| t.to_string()))
            .or_else(|| item.get("name").and_then(|t| t.as_str())
                .map(|t| t.to_string()))
    }).filter(|m| !m.trim().is_empty()).collect();
    models.sort();
    models.dedup();
    if models.is_empty() {
        Err("接口返回了空模型列表，可手填模型名添加".into())
    } else {
        Ok(models)
    }
}

/// 真拉取服务商 /models（阻塞，须后台线程）；失败真报错，可改手填。
pub(crate) fn fetch_ai_models(provider: AiProviderConfig)
    -> Result<(String, Vec<String>), String> {
    provider.validate_base()?;
    let mut request = ureq::get(&provider.models_endpoint())
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(30));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.call() {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取模型列表失败：{e}"))?;
            parse_ai_models(&text).map(|models| (provider.id, models))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = resp.into_string().unwrap_or_default();
            let detail = truncate_chars(detail.trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，该服务商可能不支持 /models，可手填模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("拉取模型失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("拉取模型失败（网络）：{e}，可手填模型名")),
    }
}

/// 连通测试（学 QwenPaw，阻塞须后台线程）：真请求 /models，
/// 成功报延迟+模型数；/models 不支持(404)且已选默认模型时
/// 退回最小 chat 请求验证；失败报真实 HTTP/网络错误。
pub(crate) fn test_ai_connection(provider: AiProviderConfig) -> Result<String, String> {
    provider.validate_base()?;
    let start = std::time::Instant::now();
    let mut request = ureq::get(&provider.models_endpoint())
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(20));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.call() {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("连通测试失败：读取响应失败：{e}"))?;
            let models = parse_ai_models(&text)
                .map_err(|e| format!("连通测试失败：{e}"))?;
            Ok(format!("连通成功：{} 延迟 {} ms，{} 个模型可用。",
                provider.name, start.elapsed().as_millis(), models.len()))
        }
        Err(ureq::Error::Status(404, _))
            if !provider.default_model.trim().is_empty() => {
            // /models 不支持：最小 chat 验证默认模型
            let body = serde_json::json!({
                "model": provider.default_model,
                "messages": [{"role": "user", "content": "ping"}],
                "max_tokens": 1,
            });
            let mut req = ureq::post(&provider.chat_endpoint())
                .set("Content-Type", "application/json")
                .set("User-Agent", "RobotBlocks")
                .timeout(std::time::Duration::from_secs(30));
            if !provider.api_key.trim().is_empty() {
                req = req.set("Authorization",
                    &format!("Bearer {}", provider.api_key.trim()));
            }
            match req.send_string(&body.to_string()) {
                Ok(_) => Ok(format!(
                    "连通成功：{} 不支持 /models，最小对话验证通过，延迟 {} ms，默认模型 {}。",
                    provider.name, start.elapsed().as_millis(),
                    provider.default_model)),
                Err(ureq::Error::Status(code, resp)) => {
                    let detail = truncate_chars(
                        resp.into_string().unwrap_or_default().trim(), 300);
                    Err(format!("连通测试失败（HTTP {code}）：{detail}"))
                }
                Err(e) => Err(format!("连通测试失败（网络）：{e}")),
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = truncate_chars(
                resp.into_string().unwrap_or_default().trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，该服务商可能不支持 /models，先选默认模型再测",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("连通测试失败（HTTP {code}）{hint}：{detail}"))
        }
        Err(e) => Err(format!("连通测试失败（网络）：{e}")),
    }
}

/// 单个模型连通测试（模型列表行尾小闪电，阻塞须后台线程）：
/// 对该模型发最小 chat 请求（只回复 OK，max_tokens=32），
/// 成功返回延迟 ms；HTTP/网络/空正文都如实报错，
/// 推理模型思考耗尽额度也会在这里暴露，方便选模型时避开。
pub(crate) fn test_ai_model(provider: AiProviderConfig, model: &str)
    -> Result<u128, String> {
    provider.validate_base()?;
    let start = std::time::Instant::now();
    let body = serde_json::json!({
        "model": model,
        "messages": [{"role": "user", "content": "只回复 OK"}],
        "temperature": 0.0,
        "max_tokens": 32,
        "stream": false,
    });
    let mut request = ureq::post(&provider.chat_endpoint())
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("User-Agent", "RobotBlocks")
        .timeout(std::time::Duration::from_secs(30));
    if !provider.api_key.trim().is_empty() {
        request = request.set("Authorization",
            &format!("Bearer {}", provider.api_key.trim()));
    }
    match request.send_string(&body.to_string()) {
        Ok(resp) => {
            let text = resp.into_string()
                .map_err(|e| format!("读取响应失败：{e}"))?;
            parse_ai_response(&text)?;
            Ok(start.elapsed().as_millis())
        }
        Err(ureq::Error::Status(code, resp)) => {
            let detail = truncate_chars(
                resp.into_string().unwrap_or_default().trim(), 300);
            let hint = match code {
                401 | 403 => "，请检查 API Key 是否正确",
                404 => "，请检查 Base URL 和模型名",
                429 => "，已限流，请稍后再试",
                _ => "",
            };
            Err(format!("HTTP {code}{hint}：{detail}"))
        }
        Err(e) => Err(format!("网络错误：{e}")),
    }
}

/// 单测结果缓存键：服务商 + Base URL + 模型名。
/// 改了 Base URL 旧结果自动失效，不拿旧成功误导。
pub(crate) fn ai_model_test_key(provider: &AiProviderConfig, model: &str) -> String {
    format!("{}\n{}\n{}", provider.id, provider.base_url.trim(), model)
}

/// 小闪电按钮（绘制图标，不用 emoji 防豆腐块）：
/// 简约细线条小闪电（约 6×11px），悬停淡底，测试中呼吸闪烁。
pub(crate) fn lightning_button(ui: &mut egui::Ui, enabled: bool, testing: bool,
                    tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(16.0, 16.0),
        if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.hovered() && enabled {
            painter.rect_filled(rect, 4.0,
                ui.visuals().widgets.hovered.bg_fill);
        }
        // 测试中呼吸：alpha 随时间起伏，并持续重绘
        let alpha: u8 = if testing {
            let t = ui.input(|i| i.time);
            ui.ctx().request_repaint();
            (150.0 + 105.0 * (t * 6.0).sin().abs()) as u8
        } else if enabled { 230 } else { 80 };
        let color = egui::Color32::from_rgba_unmultiplied(
            245, 166, 35, alpha);
        let c = rect.center();
        // 细线条描边闪电轮廓，不填充，简约不抢眼
        let pt = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
        let pts = vec![
            pt(1.2, -5.5), pt(-2.8, 0.8), pt(-0.3, 0.8),
            pt(-1.2, 5.5), pt(2.8, -0.8), pt(0.3, -0.8),
            pt(1.2, -5.5),
        ];
        painter.add(egui::Shape::line(
            pts, egui::Stroke::new(1.2_f32, color)));
    }
    resp.on_hover_text(tooltip)
}

impl AiProviderConfig {
    pub(crate) fn new(id: &str, name: &str, base_url: &str) -> Self {
        Self { id: id.into(), name: name.into(), base_url: base_url.into(),
               api_key: String::new(), models: vec![],
               enabled_models: vec![], default_model: String::new() }
    }
    pub(crate) fn validate_base(&self) -> Result<(), String> {
        let base = self.base_url.trim();
        if !(base.starts_with("https://") || base.starts_with("http://")) {
            return Err(format!("{} 的 Base URL 需以 http:// 或 https:// 开头",
                               self.name));
        }
        Ok(())
    }
    pub(crate) fn chat_endpoint(&self) -> String {
        ai_endpoint(&self.base_url, "chat/completions")
    }
    pub(crate) fn models_endpoint(&self) -> String {
        ai_endpoint(&self.base_url, "models")
    }
}

impl AiSettings {
    pub(crate) fn provider(&self) -> Option<&AiProviderConfig> {
        self.providers.iter().find(|p| p.id == self.selected_provider)
            .or_else(|| self.providers.first())
    }
    pub(crate) fn provider_mut(&mut self) -> Option<&mut AiProviderConfig> {
        let id = self.selected_provider.clone();
        if self.providers.iter().any(|p| p.id == id) {
            self.providers.iter_mut().find(|p| p.id == id)
        } else {
            self.providers.first_mut()
        }
    }
    /// 当前真正用于对话的服务商 + 默认模型（必须已勾选启用）
    pub(crate) fn active(&self) -> Result<(AiProviderConfig, String), String> {
        let provider = self.provider()
            .ok_or_else(|| "没有可用服务商".to_string())?.clone();
        provider.validate_base()?;
        if provider.default_model.trim().is_empty() {
            return Err(format!("请先为 {} 拉取或手填模型，并选默认模型",
                               provider.name));
        }
        if !provider.enabled_models.contains(&provider.default_model) {
            return Err(format!("默认模型 {} 尚未勾选启用",
                               provider.default_model));
        }
        Ok((provider.clone(), provider.default_model.clone()))
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        self.active().map(|_| ())
    }
}

impl App {
    /// AI 上下文：当前生成代码 + 选中积木 + 最近输出（含报错），
    /// 只带学习相关内容，截断防超长。
    /// 程序上下文（压缩版）：推理模型自动减量——代码/输出截断更严、
    /// 输出行数更少。普通模型也比旧版收紧，省 token 更快。
    pub(crate) fn ai_context(&self, reasoning: bool) -> String {
        let (code_max, out_max, out_lines) =
            if reasoning { (1200, 400, 8) } else { (3000, 1000, 12) };
        let selected = self.selected
            .and_then(|i| self.canvas.get(i))
            .map(|b| format!("选中积木链：{}\n选中链代码：\n{}",
                             b.prefix_label(),
                             truncate_chars(&b.code(0), code_max / 2)))
            .unwrap_or_else(|| "当前没有选中积木。".into());
        let recent_output = self.output.iter().rev().take(out_lines)
            .collect::<Vec<_>>().into_iter().rev()
            .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        let enabled: Vec<String> = self.extensions.iter()
            .filter(|e| self.enabled_extensions.contains(&e.id))
            .map(|e| e.name.clone()).collect();
        format!(
            "目标语言：{}\n变量：{}\n模块：{}\n已启用扩展：{}\n{}\n\
             当前积木生成的代码：\n{}\n最近输出/报错：\n{}",
            self.target_lang.name(),
            if self.variables.is_empty() { "无".into() }
                else { self.variables.join("、") },
            if self.modules.is_empty() { "无".into() }
                else { self.modules.join("、") },
            if enabled.is_empty() { "无".into() }
                else { enabled.join("、") },
            selected,
            truncate_chars(&self.generated_code(), code_max),
            if recent_output.is_empty() { "（暂无输出）".into() }
                else { truncate_chars(&recent_output, out_max) },
        )
    }
    /// 轻量上下文（概念问题用）：只报名称不带代码/输出，省 token。
    pub(crate) fn ai_context_light(&self) -> String {
        let enabled: Vec<String> = self.extensions.iter()
            .filter(|e| self.enabled_extensions.contains(&e.id))
            .map(|e| e.name.clone()).collect();
        let selected = self.selected
            .and_then(|i| self.canvas.get(i))
            .map(|b| b.prefix_label())
            .unwrap_or_else(|| "无".into());
        format!("目标语言：{}；变量：{}；模块：{}；已启用扩展：{}；选中积木：{}",
            self.target_lang.name(),
            if self.variables.is_empty() { "无".into() }
                else { self.variables.join("、") },
            if self.modules.is_empty() { "无".into() }
                else { self.modules.join("、") },
            if enabled.is_empty() { "无".into() }
                else { enabled.join("、") },
            selected)
    }
    /// AI 助手整体配置（模块面板「AI 助手配置」页签）：
    /// 服务商 / Base URL / API Key / 模型拉取与筛选 / 默认模型 /
    /// 连通测试 / SOUL。悬浮助手与配置页共用同一模型和功能。
    pub(crate) fn ai_config_ui(&mut self, ui: &mut egui::Ui, width: f32) {
                                    ui.add_space(6.0);
                                    egui::Frame::none()
                                        .fill(ui.visuals().faint_bg_color)
                                        .rounding(10.0)
                                        .inner_margin(egui::Margin::same(10.0))
                                        .show(ui, |ui| {
                                        // Frame 内边距 10x2 已占宽，
                                        // 内容宽须扣掉：旧版 set_width(width)
                                        // 使整框宽 width+20，AI 页比其它页签
                                        // 多撑 20px，切换时外框忽宽忽窄。
                                        ui.set_width((width - 20.0).max(40.0));
                                        ui.strong("模型导入");
                                        if let Err(e) =
                                                self.ai_settings.validate() {
                                            ui.label(egui::RichText::new(
                                                format!("模型未就绪：{e}"))
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    255, 149, 0)));
                                        } else {
                                            ui.label(egui::RichText::new(
                                                "模型已就绪。")
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    52, 199, 89)));
                                        }
                                        ui.add_space(4.0);
                                        ui.label("服务商");
                                        let providers: Vec<(String, String,
                                            bool)> = self.ai_settings.providers
                                            .iter().map(|p| (p.id.clone(),
                                                p.name.clone(),
                                                !p.default_model.is_empty()
                                                && p.enabled_models
                                                    .contains(&p.default_model)))
                                            .collect();
                                        ui.horizontal_wrapped(|ui| {
                                            for (id, name, ready) in providers {
                                                let selected = self.ai_settings
                                                    .selected_provider == id;
                                                let label = if ready {
                                                    format!("{name} ✓")
                                                } else { name };
                                                if ui.selectable_label(
                                                        selected, label)
                                                    .clicked() {
                                                    self.ai_settings
                                                        .selected_provider = id;
                                                    self.ai_config_msg.clear();
                                                }
                                            }
                                        });
                                        ui.separator();
                                        let fetching =
                                            self.ai_models_rx.is_some();
                                        if let Some(provider) =
                                            self.ai_settings.provider_mut() {
                                            ui.label(format!("{} · Base URL",
                                                provider.name));
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut provider.base_url)
                                                .hint_text("https://api.example.com/v1")
                                                .clip_text(true)
                                                .desired_width(fixed_input_length(
                                                    ui.available_width(),
                                                    AI_FIXED_INPUT_WIDTH)));
                                            ui.label("API Key（可空）");
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut provider.api_key)
                                                .password(true)
                                                .clip_text(true)
                                                .desired_width(fixed_input_length(
                                                    ui.available_width(),
                                                    AI_FIXED_INPUT_WIDTH)));
                                        }
                                        ui.horizontal(|ui| {
                                            if ui.add_enabled(!fetching,
                                                    egui::Button::new(
                                                        if fetching {
                                                            "拉取中..."
                                                        } else {
                                                            "拉取模型列表"
                                                        })).clicked() {
                                                if let Some(provider) =
                                                    self.ai_settings.provider()
                                                        .cloned() {
                                                    match provider
                                                        .validate_base() {
                                                        Ok(()) => {
                                                            let (tx, rx) =
                                                                std::sync::mpsc
                                                                    ::channel();
                                                            self.ai_models_rx =
                                                                Some(rx);
                                                            self.ai_config_msg =
                                                                format!("正在从 {} 拉取 /models...",
                                                                    provider.name);
                                                            std::thread::spawn(
                                                                move || {
                                                                let _ = tx.send(
                                                                    fetch_ai_models(
                                                                        provider));
                                                            });
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = e;
                                                        }
                                                    }
                                                }
                                            }
                                            let testing =
                                                self.ai_test_rx.is_some();
                                            if ui.add_enabled(!testing,
                                                    egui::Button::new(
                                                        if testing {
                                                            "测试中..."
                                                        } else {
                                                            "测试连接"
                                                        })).clicked() {
                                                if let Some(provider) =
                                                    self.ai_settings.provider()
                                                        .cloned() {
                                                    match provider
                                                        .validate_base() {
                                                        Ok(()) => {
                                                            let (tx, rx) =
                                                                std::sync::mpsc
                                                                    ::channel();
                                                            self.ai_test_rx =
                                                                Some(rx);
                                                            self.ai_test_msg =
                                                                format!("正在测试 {} 连接...",
                                                                    provider.name);
                                                            std::thread::spawn(
                                                                move || {
                                                                let _ = tx.send(
                                                                    test_ai_connection(
                                                                        provider));
                                                            });
                                                        }
                                                        Err(e) => {
                                                            self.ai_test_msg = e;
                                                        }
                                                    }
                                                }
                                            }
                                            if ui.button("保存配置").clicked() {
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    match self.ai_settings
                                                        .validate() {
                                                        Ok(()) =>
                                                            "配置已保存到本地。".into(),
                                                        Err(e) => format!(
                                                            "配置已保存到本地（模型未就绪：{e}）"),
                                                    };
                                            }
                                        });
                                        if !self.ai_test_msg.is_empty() {
                                            let ok = self.ai_test_msg
                                                .starts_with("连通成功");
                                            ui.label(egui::RichText::new(
                                                &self.ai_test_msg).size(11.0)
                                                .color(if ok {
                                                    egui::Color32::from_rgb(
                                                        52, 199, 123)
                                                } else {
                                                    egui::Color32::from_rgb(
                                                        255, 99, 99)
                                                }));
                                        }
                                        ui.horizontal(|ui| {
                                            ui.add(egui::TextEdit::singleline(
                                                    &mut self.ai_model_input)
                                                .hint_text("手填模型名")
                                                .clip_text(true)
                                                .desired_width(fixed_input_length(
                                                    (ui.available_width()
                                                        - 88.0).max(0.0),
                                                    AI_FIXED_SHORT_INPUT_WIDTH)));
                                            if ui.button("添加模型").clicked() {
                                                let model = self.ai_model_input
                                                    .trim().to_string();
                                                if model.is_empty() {
                                                    self.ai_config_msg =
                                                        "先填模型名再添加。".into();
                                                } else if let Some(provider) =
                                                    self.ai_settings
                                                        .provider_mut() {
                                                    if !provider.models
                                                        .contains(&model) {
                                                        provider.models
                                                            .push(model.clone());
                                                        provider.models.sort();
                                                    }
                                                    if !provider.enabled_models
                                                        .contains(&model) {
                                                        provider.enabled_models
                                                            .push(model.clone());
                                                    }
                                                    if provider.default_model
                                                        .is_empty() {
                                                        provider.default_model =
                                                            model;
                                                    }
                                                    self.ai_model_input.clear();
                                                    self.ai_config_msg =
                                                        "已添加并启用该模型，记得保存配置。".into();
                                                }
                                            }
                                        });
                                        // 模型列表：勾选启用 + 单选默认
                                        let models = self.ai_settings
                                            .provider().map(|p| p.models.clone())
                                            .unwrap_or_default();
                                        if models.is_empty() {
                                            ui.label(egui::RichText::new(
                                                "暂无模型：点「拉取模型列表」，或手填添加。")
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                        } else {
                                            ui.label("启用模型 / 默认模型");
                                            // 学 QwenPaw 筛选：搜索 + 只看免费/已启用，
                                            // 列表再长也只占限高滚动区
                                            ui.horizontal(|ui| {
                                                ui.add(egui::TextEdit::singleline(
                                                        &mut self.ai_model_search)
                                                    .hint_text("搜索模型，如 free、nemotron")
                                                    .clip_text(true)
                                                    .desired_width(fixed_input_length(
                                                        (ui.available_width()
                                                            - 88.0).max(0.0),
                                                        AI_FIXED_SHORT_INPUT_WIDTH)));
                                                if !self.ai_model_search.is_empty()
                                                    && ui.button("清空").clicked() {
                                                    self.ai_model_search.clear();
                                                }
                                            });
                                            ui.horizontal(|ui| {
                                                ui.checkbox(
                                                    &mut self.ai_model_free_only,
                                                    "只看免费");
                                                ui.checkbox(
                                                    &mut self.ai_model_enabled_only,
                                                    "只看已启用");
                                                ui.checkbox(
                                                    &mut self.ai_model_non_reasoning_only,
                                                    "只看非推理");
                                            });
                                            let provider_snapshot =
                                                self.ai_settings.provider()
                                                .cloned();
                                            let enabled_now = self.ai_settings
                                                .provider()
                                                .map(|p| p.enabled_models.clone())
                                                .unwrap_or_default();
                                            let shown_models: Vec<String> =
                                                models.iter()
                                                .filter(|m| model_matches_filter(
                                                    m, &self.ai_model_search,
                                                    self.ai_model_free_only,
                                                    self.ai_model_enabled_only,
                                                    self.ai_model_non_reasoning_only,
                                                    &enabled_now))
                                                .cloned().collect();
                                            ui.label(egui::RichText::new(format!(
                                                "显示 {} / {} 个模型（已启用 {}）",
                                                shown_models.len(), models.len(),
                                                enabled_now.len()))
                                                .size(11.0)
                                                .color(ui.visuals()
                                                    .weak_text_color()));
                                            if shown_models.is_empty() {
                                                ui.label(egui::RichText::new(
                                                    "没有符合筛选的模型，换个关键词或取消筛选。")
                                                    .size(11.0)
                                                    .color(ui.visuals()
                                                        .weak_text_color()));
                                            }
                                            egui::ScrollArea::vertical()
                                                .id_salt("ai_models")
                                                .max_height(168.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                for model in shown_models {
                                                    ui.horizontal(|ui| {
                                                        let (mut on,
                                                             is_default) =
                                                            self.ai_settings
                                                            .provider()
                                                            .map(|p| (
                                                                p.enabled_models
                                                                    .contains(&model),
                                                                p.default_model
                                                                    == model))
                                                            .unwrap_or((false,
                                                                        false));
                                                        if ui.checkbox(&mut on, "")
                                                            .changed() {
                                                            if let Some(provider)
                                                                = self.ai_settings
                                                                    .provider_mut() {
                                                                if on {
                                                                    if !provider
                                                                        .enabled_models
                                                                        .contains(&model) {
                                                                        provider
                                                                            .enabled_models
                                                                            .push(model.clone());
                                                                    }
                                                                } else {
                                                                    provider
                                                                        .enabled_models
                                                                        .retain(|m| m != &model);
                                                                    if provider
                                                                        .default_model
                                                                        == model {
                                                                        provider
                                                                            .default_model
                                                                            .clear();
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        if ui.radio(is_default,
                                                                &model)
                                                            .clicked() {
                                                            if let Some(provider)
                                                                = self.ai_settings
                                                                    .provider_mut() {
                                                                if !provider
                                                                    .enabled_models
                                                                    .contains(&model) {
                                                                    provider
                                                                        .enabled_models
                                                                        .push(model.clone());
                                                                }
                                                                provider
                                                                    .default_model =
                                                                    model.clone();
                                                            }
                                                        }
                                                        if model_is_free(&model) {
                                                            ui.label(
                                                                egui::RichText::new("免费")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(10, 132, 255)));
                                                        }
                                                        if model_is_reasoning(&model) {
                                                            ui.label(
                                                                egui::RichText::new("推理")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(255, 149, 0)));
                                                        }
                                                        if is_default {
                                                            ui.label(
                                                                egui::RichText::new("默认")
                                                                .size(11.0)
                                                                .color(egui::Color32::from_rgb(52, 199, 89)));
                                                        }
                                                        // 行尾小闪电：单独测这个模型连通
                                                        if let Some(provider) =
                                                            &provider_snapshot {
                                                            let key =
                                                                ai_model_test_key(
                                                                    provider, &model);
                                                            let testing_this =
                                                                self.ai_model_testing
                                                                    .as_deref()
                                                                    == Some(&key);
                                                            let busy =
                                                                self.ai_model_testing
                                                                    .is_some();
                                                            let tip = if testing_this {
                                                                "正在测试这个模型..."
                                                            } else if busy {
                                                                "等当前模型测完再测"
                                                            } else {
                                                                "单独测试这个模型连通"
                                                            };
                                                            if lightning_button(
                                                                    ui, !busy,
                                                                    testing_this, tip)
                                                                .clicked() && !busy {
                                                                match provider
                                                                    .validate_base() {
                                                                    Ok(()) => {
                                                                        let (tx, rx) =
                                                                            std::sync::mpsc
                                                                                ::channel();
                                                                        self.ai_model_test_rx =
                                                                            Some(rx);
                                                                        self.ai_model_testing =
                                                                            Some(key.clone());
                                                                        self.ai_model_test_results
                                                                            .remove(&key);
                                                                        let provider =
                                                                            provider.clone();
                                                                        let model =
                                                                            model.clone();
                                                                        let key =
                                                                            key.clone();
                                                                        std::thread::spawn(
                                                                            move || {
                                                                            let result =
                                                                                test_ai_model(
                                                                                    provider,
                                                                                    &model);
                                                                            let _ = tx.send(
                                                                                (key, result));
                                                                        });
                                                                    }
                                                                    Err(e) => {
                                                                        self.ai_model_test_results
                                                                            .insert(key.clone(), Err(e));
                                                                    }
                                                                }
                                                            }
                                                            if testing_this {
                                                                ui.label(
                                                                    egui::RichText::new("测试中...")
                                                                    .size(11.0)
                                                                    .color(egui::Color32::from_rgb(255, 170, 0)));
                                                            } else if let Some(result) =
                                                                self.ai_model_test_results
                                                                    .get(&key).cloned() {
                                                                match result {
                                                                    Ok(ms) => {
                                                                        ui.label(
                                                                            egui::RichText::new(
                                                                                format_latency(ms))
                                                                            .size(11.0)
                                                                            .color(egui::Color32::from_rgb(52, 199, 89)))
                                                                            .on_hover_text(
                                                                                "连通成功，点击闪电可重测");
                                                                    }
                                                                    Err(err) => {
                                                                        ui.label(
                                                                            egui::RichText::new("失败")
                                                                            .size(11.0)
                                                                            .color(egui::Color32::from_rgb(255, 99, 99)))
                                                                            .on_hover_text(err);
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                        ui.separator();
                                        // SOUL 默认收起，同代码预览：
                                        // 不常驻编辑框，点「查看 SOUL」展开、
                                        // 「收起 SOUL」/Esc 收起，内容不丢失。
                                        ui.horizontal(|ui| {
                                            ui.strong("助教人格（SOUL）");
                                            if ui.button(if self.show_soul_panel {
                                                "收起 SOUL"
                                            } else { "查看 SOUL" }).clicked() {
                                                self.show_soul_panel =
                                                    !self.show_soul_panel;
                                            }
                                        });
                                        if self.show_soul_panel {
                                        fixed_multiline_input(ui,
                                            "ai_soul_input",
                                            &mut self.ai_settings.soul, "",
                                            egui::vec2(AI_FIXED_INPUT_WIDTH,
                                                       AI_SOUL_INPUT_HEIGHT),
                                            8, false, true);
                                        ui.horizontal_wrapped(|ui| {
                                            // 单独保存键：单击即持久化，不依赖上方保存配置
                                            if ui.button("保存 SOUL").clicked() {
                                                if self.ai_settings.soul
                                                    .trim().is_empty() {
                                                    self.ai_settings.soul =
                                                        DEFAULT_SOUL.into();
                                                }
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    "SOUL 已保存到本地。".into();
                                            }
                                            // 打开文件：单击弹出选择框导入 SOUL.md
                                            if ui.button("打开 SOUL 文件...").clicked() {
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .add_filter("SOUL 人格文件", &["md", "txt"])
                                                    .set_file_name("SOUL.md")
                                                    .pick_file() {
                                                    match std::fs::read_to_string(&path) {
                                                        Ok(text) if !text.trim().is_empty() => {
                                                            self.ai_settings.soul = text;
                                                            self.save_all_settings();
                                                            self.ai_config_msg = format!(
                                                                "已打开并保存 SOUL 文件：{}",
                                                                path.display());
                                                        }
                                                        Ok(_) => {
                                                            self.ai_config_msg =
                                                                "打开失败：SOUL 文件是空的，未修改当前人格。".into();
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = format!(
                                                                "打开 SOUL 文件失败：{e}");
                                                        }
                                                    }
                                                }
                                            }
                                            // 导出文件：单击弹出保存框写出 SOUL.md
                                            if ui.button("导出 SOUL 文件...").clicked() {
                                                if self.ai_settings.soul
                                                    .trim().is_empty() {
                                                    self.ai_settings.soul =
                                                        DEFAULT_SOUL.into();
                                                }
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .add_filter("SOUL 人格文件", &["md", "txt"])
                                                    .set_file_name("SOUL.md")
                                                    .save_file() {
                                                    match std::fs::write(
                                                        &path, &self.ai_settings.soul) {
                                                        Ok(()) => {
                                                            self.save_all_settings();
                                                            self.ai_config_msg = format!(
                                                                "SOUL 已导出到文件：{}",
                                                                path.display());
                                                        }
                                                        Err(e) => {
                                                            self.ai_config_msg = format!(
                                                                "导出 SOUL 文件失败：{e}");
                                                        }
                                                    }
                                                }
                                            }
                                            if ui.button("重置为默认 SOUL")
                                                .clicked() {
                                                self.ai_settings.soul =
                                                    DEFAULT_SOUL.into();
                                                self.save_all_settings();
                                                self.ai_config_msg =
                                                    "已重置为默认 SOUL 并保存。".into();
                                            }
                                        });
                                        }
                                        if !self.ai_config_msg.is_empty() {
                                            ui.label(egui::RichText::new(
                                                &self.ai_config_msg)
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(
                                                    255, 149, 0)));
                                        }
                                    });
    }
    /// 发送一轮 AI 对话：后台线程请求用户配置的接口，结果经 channel 回 UI。
    pub(crate) fn send_ai_message(&mut self, prompt: String) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() { return; }
        if !ai_floating_assistant_visible(self.ai_settings.assistant_on) {
            return;
        }
        if self.ai_rx.is_some() || self.ai_blocks_rx.is_some() { return; }
        let conversation_id = self.ai_active_conversation;
        // 与模块面板功能一致：生成类需求直接走同一代码生成流程，
        // 生成后弹出代码反向生成窗口，不再拦截或引导去别处
        if ai_prompt_wants_code_generation(&prompt) {
            self.ai_push_message(conversation_id, true, prompt.clone());
            if self.start_ai_blocks_generation(prompt, true) {
                if self.ai_blocks_rx.is_some() {
                    self.ai_push_message(conversation_id, false,
                        "正在生成代码…".into());
                }
            } else {
                self.ai_blocks_conversation = None;
                if !self.ai_blocks_msg.is_empty() {
                    self.ai_push_message(conversation_id, false,
                        self.ai_blocks_msg.clone());
                }
            }
            self.save_all_settings();
            return;
        }
        // 常见问题先本地匹配：先按提问、再按终端输出匹配 FAQ 库，
        // 命中直接答、0 token，未配置模型也能答；未命中再走 AI
        if let Some(faq) = match_faq(&prompt)
            .or_else(|| match_faq_terminal(&prompt, &self.output)) {
            self.ai_push_message(conversation_id, true, prompt);
            self.ai_push_message(conversation_id, false,
                format!("【常见问题 · {}】\n{}", faq.title, faq.answer));
            self.ai_set_conversation_usage(conversation_id, format!(
                "本次用量：常见问题本地匹配「{}」，0 token（未发请求）",
                faq.title));
            self.save_all_settings();
            return;
        }
        if let Err(e) = self.ai_settings.validate() {
            // 配置未就绪不吞输入：草稿还回当前对话，配好可直接再发
            self.ai_current_conversation_mut().input = prompt;
            self.ai_config_msg = format!("AI 配置不完整：{e}");
            self.show_extension_manager = true;
            self.ext_panel_minimized = false;
            self.ext_panel_just_opened = true;
            self.ext_tab = "ai_config".into();
            self.save_all_settings();
            return;
        }
        let (provider, model) = match self.ai_settings.active() {
            Ok(active) => active,
            Err(e) => {
                self.ai_current_conversation_mut().input = prompt;
                self.show_extension_manager = true;
                self.ext_panel_minimized = false;
                self.ext_panel_just_opened = true;
                self.ext_tab = "ai_config".into();
                self.ai_config_msg = format!("AI 配置不完整：{e}");
                self.save_all_settings();
                return;
            }
        };
        // 与配置页一致的完整上下文分级：涉及当前程序/报错带代码、
        // 选中积木与最近输出，概念问题带轻量信息，寒暄不带
        let reasoning = model_is_reasoning(&model);
        let level = classify_ai_context(&prompt, !self.canvas.is_empty());
        let context = match level {
            AiContextLevel::Full => self.ai_context(reasoning),
            AiContextLevel::Light => self.ai_context_light(),
            AiContextLevel::None => "（无程序上下文）".into(),
        };
        // 缓存：相同问题 + 同模型 + 同上下文直接复用，0 token 不发请求
        let cache_key = ai_cache_key(&model, &prompt, &context);
        if let Some(cached) = self.ai_answer_cache.get(&cache_key).cloned() {
            self.ai_push_message(conversation_id, true, prompt);
            self.ai_push_message(conversation_id, false, cached);
            self.ai_set_conversation_usage(conversation_id,
                "本次用量：缓存命中，0 token（未发请求）".into());
            self.save_all_settings();
            return;
        }
        self.ai_push_message(conversation_id, true, prompt);
        // 历史只取当前对话：最近几轮原文，更早的本地摘要压缩
        let conversation_messages =
            self.ai_current_conversation().messages.clone();
        let (hist_n, hist_max) = if reasoning { (4, 400) } else { (6, 800) };
        let total = conversation_messages.len();
        let split = total.saturating_sub(hist_n);
        let summary = if split > 1 {
            summarize_ai_history(&conversation_messages[1..split])
        } else { String::new() };
        let history: Vec<(String, String)> = conversation_messages[split..]
            .iter()
            .map(|(is_user, text)| (
                if *is_user { "user".into() } else { "assistant".into() },
                truncate_chars(text, hist_max)))
            .collect();
        let soul_raw = if self.ai_settings.soul.trim().is_empty() {
            DEFAULT_SOUL.to_string()
        } else { self.ai_settings.soul.clone() };
        // 简单问题 SOUL 也压严：人格够用即可，不必整段陪跑
        let soul = compact_soul(&soul_raw,
            reasoning || level == AiContextLevel::None);
        let mut system = soul;
        system.push_str(&format!(
            "\n\n你与模块面板「AI 助手配置」共用同一模型和功能：可以正常对话、解释、查错、生成或修改代码与积木。明确的生成需求由软件走代码生成流程并弹出代码反向生成窗口。\n{context}"));
        if !summary.is_empty() {
            system.push_str(&format!("\n\n更早对话摘要：{summary}"));
        }
        let mut messages = vec![("system".into(), system)];
        messages.extend(history);
        self.ai_pending_input_tokens = estimate_messages_tokens(&messages);
        self.ai_pending_cache_key = Some(cache_key);
        self.ai_pending_conversation = Some(conversation_id);
        self.save_all_settings();
        let max_tokens = ai_adaptive_max_tokens(&model, level);
        let (tx, rx) = std::sync::mpsc::channel();
        self.ai_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(ai_chat(provider, model, messages, max_tokens));
        });
    }
    /// AI 生成代码结果落地：提取代码写入反向输入框并真解析校验；
    /// 解析失败报行号，代码框里可手改。缓存命中与真请求共用。
    pub(crate) fn apply_ai_blocks_answer(&mut self, answer: &str, usage_note: &str) {
        // 生成的代码自动写入可粘贴的代码反向输入框，可直接改再解析
        self.code_reverse_input = extract_python_code(answer);
        self.code_reverse_msg.clear();
        match parse_python_to_blocks(&self.code_reverse_input) {
            Ok((chain, vars, modules)) => {
                self.ai_blocks_msg = format!(
                    "AI 已生成代码，解析通过：{} 块积木（新变量 {} 个、新模块 {} 个）。检查或修改代码后点「解析并生成积木」。{usage_note}",
                    count_blocks_recursive(&chain),
                    vars.len(), modules.len());
            }
            Err(e) => {
                self.ai_blocks_msg = format!(
                    "错误：AI 生成代码解析失败，{e}。{usage_note}");
            }
        }
        // 全文进输出栏；配置页与反向窗口只显示短预览，
        // 长报错/长用量信息不再横向拉长窗口
        self.output.push(self.ai_blocks_msg.clone().into());
        // 生成完直接弹出代码反向生成快捷窗口（与右侧「反向生成」
        // 入口同一窗口），状态同步到窗口里；关掉模块面板，
        // 不再切到模块面板里的代码反向页签绕一圈。
        self.code_reverse_msg = self.ai_blocks_msg.clone();
        if let Some(id) = self.ai_blocks_conversation.take() {
            self.ai_set_conversation_usage(
                id, self.ai_blocks_last_usage.clone());
            self.ai_push_message(
                id, false, self.ai_blocks_msg.clone());
        }
        self.save_all_settings();
        self.show_ai_assistant = false;
        self.show_ai_conversation_list = false;
        self.show_extension_manager = false;
        self.ext_panel_just_opened = false;
        self.show_reverse_panel = true;
        self.reverse_panel_just_opened = true;
    }
}
