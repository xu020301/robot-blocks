//! 代码生成：积木 -> Python/MicroPython 代码文本。

use crate::*;

/// 拆比较表达式为 (左, 运算符, 右)，无运算符时默认 <
/// 数学函数代码生成（三角函数角度制，与 Scratch 一致）
pub(crate) fn math_func_code(name: &str, inner: &str) -> String {
    match name {
        "向下取整" | "取整" => format!("math.floor({inner})"),
        "向上取整" => format!("math.ceil({inner})"),
        "四舍五入" => format!("round({inner})"),
        "平方根" => format!("math.sqrt({inner})"),
        "正弦" => format!("math.sin(math.radians({inner}))"),
        "余弦" => format!("math.cos(math.radians({inner}))"),
        "正切" => format!("math.tan(math.radians({inner}))"),
        "自然对数" => format!("math.log({inner})"),
        "常用对数" => format!("math.log10({inner})"),
        _ => format!("abs({inner})"),
    }
}

/// 代码生成目标语言
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TargetLang { Python, MicroPython }

impl Block {
    pub(crate) fn hw_code(&self) -> Option<String> {
        let (name, spec) = self.hw_spec()?;
        if spec.is_empty() { return Some(format!("hw.{name}()")); }
        // 参数各占一槽：双槽=左槽+右槽（右槽可嵌入表达式），
        // 单槽语句=右槽，表达式=左槽（可嵌入引脚块等），
        // SPI 传输是双槽表达式=左槽+右槽。
        // 旧存档逗号参数（左槽空、右槽含逗号）仍兼容拆分。
        let mut raw: Vec<String> = Vec::new();
        if self.is_two_slot() {
            if self.left_text.trim().is_empty()
                && self.input.is_none() && self.value.contains(',') {
                raw = split_args(&self.value);
            } else {
                raw.push(self.left_text.clone());
                match &self.input {
                    Some(e) => raw.push(e.expr_code()),
                    // i2c_write 右槽仍是 地址,寄存器,值 三段，
                    // 与试运行 hw_eval 同一拆法；此前整段当一
                    // 个参数，后面补 None 进下载的 main.py
                    None if spec.len() > 2 => {
                        raw.extend(split_args(&self.value));
                    }
                    None => raw.push(self.value.clone()),
                }
            }
        } else if self.is_binary_expr() {
            raw.push(match &self.input {
                Some(e) => e.expr_code(),
                None => self.left_text.clone(),
            });
            raw.push(match &self.input2 {
                Some(e) => e.expr_code(),
                None => if self.right_text.trim().is_empty() {
                    self.value.clone()
                } else { self.right_text.clone() },
            });
        } else if self.shape() == Shape::Expr {
            match &self.input {
                Some(e) if spec.len() == 1 => raw.push(e.expr_code()),
                Some(e) => return Some(format!("hw.{name}(*({}))",
                                              e.expr_code())),
                None => raw = split_args(&self.left_text),
            }
        } else {
            match &self.input {
                Some(e) if spec.len() == 1 => raw.push(e.expr_code()),
                Some(e) => return Some(format!("hw.{name}(*({}))",
                                              e.expr_code())),
                None => raw = split_args(&self.value),
            }
        }
        // 嵌入表达式已是代码文本，不再按字面量归一（引脚块生成 13/A0）
        let embedded_last = self.input.is_some()
            && (self.is_two_slot() || spec.len() == 1);
        let mut args: Vec<String> = Vec::new();
        for (i, code) in spec.chars().enumerate() {
            args.push(match raw.get(i) {
                Some(v) if embedded_last && i == raw.len() - 1
                    && !self.is_binary_expr() => v.clone(),
                Some(v) => Self::hw_code_arg(v, code),
                None => "None".into(),
            });
        }
        for extra in raw.iter().skip(spec.len()) {
            args.push(Self::hw_code_arg(extra, 'n'));
        }
        // 延时切到秒：换算回毫秒再给 hw.delay_ms
        if self.kind == "hw_delay_ms" && self.delay_is_seconds()
            && !args.is_empty() {
            args[0] = format!("({}) * 1000", args[0]);
        }
        Some(format!("hw.{name}({})", args.join(", ")))
    }
    /// 扩展模板替换：{pin}=第一槽（引脚/WiFi 名称，模板里
    /// 带引号，文本转义后填入；摇杆槽嵌表达式时整段换成
    /// 表达式代码不带引号），{param}=参数槽（嵌入表达式
    /// 时同样去引号）。通用模块与自定义模块共用。
    pub(crate) fn ext_template_code(&self, def: &ExtensionBlock,
                                    arg: &str, arg_is_expr: bool)
        -> String {
        let mut code = def.code.clone();
        if self.is_unary_expr() {
            if let Some(e) = &self.input {
                let pin_expr = e.expr_code();
                code = code.replace("\"{pin}\"", &pin_expr)
                    .replace("{pin}", &pin_expr);
            }
        }
        if code.contains("{pin}") {
            let pin = self.ext_pin()
                .replace('\\', "\\\\").replace('"', "\\\"");
            code = code.replace("{pin}", &pin);
        }
        if arg_is_expr {
            code = code.replace("\"{param}\"", arg);
        }
        code.replace("{param}", arg)
    }
    pub(crate) fn expr_code(&self) -> String {
        if let Some(code) = self.hw_code() { return code; }
        if let Some(def) = ext_block_def(&self.kind) {
            let v = self.value.trim();
            return self.ext_template_code(&def,
                if v.is_empty() { "None" } else { v }, false);
        }
        if self.kind.starts_with("ext_") {
            // 已删除/未导入的扩展积木：预览占位 None，
            // 下载与试运行真报错点名（见下载拦截/未知积木）
            return "None".into();
        }
        match self.kind.as_str() {
            "hw_pin" => Self::hw_code_arg(&self.value, 'p'),
            "math_number" => {
                let v = self.value.trim();
                if v.is_empty() { "None".into() } else { v.to_string() }
            }
            "var_get" => self.var().to_string(),
            "logic_true" => "True".into(),
            "logic_false" => "False".into(),
            "logic_bool" => if self.value.trim() == "假" {
                "False".into()
            } else { "True".into() },
            "py_call" => format!("{}({})", self.value.trim(),
                                 self.left_text.trim()),
            "attr_get" => {
                let base = match &self.input {
                    Some(e) => e.expr_code(),
                    None => self.left_text.trim().to_string(),
                };
                format!("{base}.{}", self.value.trim())
            }
            _ if self.is_unary_expr() => {
                let inner = match &self.input {
                    Some(e) => e.expr_code(),
                    None if self.left_text.trim().is_empty() => "None".into(),
                    None => self.left_text.trim().to_string(),
                };
                if inner == "None"
                    && !self.value.trim().starts_with("sim:") {
                    "None".into()
                } else {
                    match self.kind.as_str() {
                        "logic_not" => format!("(not {inner})"),
                        "list_len" | "text_len" => format!("len({inner})"),
                        "math_round" => format!("round({inner})"),
                        "math_abs" => format!("abs({inner})"),
                        "math_floor" => format!("math.floor({inner})"),
                        "math_func" => math_func_code(self.value.trim(), &inner),
                        "module_call_expr" => if self.left_text.trim().is_empty() {
                            format!("{}()", self.var())
                        } else { format!("{}({inner})", self.var()) },
                        "list_slice" => format!("{inner}[{}]", self.value),
                        "enumerate" => if self.value.trim().is_empty() {
                            format!("enumerate({inner})")
                        } else {
                            format!("enumerate({inner}, {})", self.value.trim())
                        },
                        "py_convert" | "py_builtin" => {
                            let v = self.value.trim();
                            if let Some(ty) = v.strip_prefix("isinstance:") {
                                format!("isinstance({inner}, {ty})")
                            } else if v == "format" {
                                format!("format({inner}, {})",
                                        self.right_text.trim())
                            } else if v.contains(":rev")
                                || v.contains(":key=") {
                                // sorted/min/max 的 :rev / :key=函数名编码
                                let mut seg = v.split(':');
                                let base = seg.next().unwrap_or(v);
                                let mut extra = String::new();
                                for p in seg {
                                    if p == "rev" {
                                        extra.push_str(", reverse=True");
                                    } else if let Some(k) =
                                        p.strip_prefix("key=") {
                                        extra.push_str(
                                            &format!(", key={k}"));
                                    }
                                }
                                format!("{base}({inner}{extra})")
                            } else if v == "json_dumps" {
                                format!("json.dumps({inner})")
                            } else if v == "json_loads" {
                                format!("json.loads({inner})")
                            } else if v == "os_exists" {
                                format!("os.path.exists({inner})")
                            } else if v == "os_listdir" {
                                "os.listdir()".into()
                            } else if v == "os_getcwd" {
                                "os.getcwd()".into()
                            } else if v == "random_choice" {
                                format!("random.choice({inner})")
                            } else if let Some(call) =
                                v.strip_prefix("sim:") {
                                format!("{call}({})", self.left_text.trim())
                            } else if v == "counter" {
                                format!("Counter({inner})")
                            } else if v == "sum"
                                && !self.right_text.trim().is_empty() {
                                format!("sum({inner}, {})",
                                        self.right_text.trim())
                            } else {
                                format!("{v}({inner})")
                            }
                        }
                        "py_method" => if self.value.trim() == "round2" {
                            format!("round({inner}, {})", self.right_text.trim())
                        } else if self.right_text.trim().is_empty() {
                            format!("{inner}.{}()", self.value.trim())
                        } else {
                            format!("{inner}.{}({})", self.value.trim(),
                                    self.right_text.trim())
                        },
                        _ => inner,
                    }
                }
            }
            "list_comp" => {
                let elem = self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone());
                let iter = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let cond = self.body.as_ref()
                    .map(|c| format!(" if {}", c.expr_code()))
                    .unwrap_or_default();
                format!("[{elem} for {} in {iter}{cond}]", self.left_text)
            }
            "py_ternary" => {
                let a = self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone());
                let b = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let c = self.body.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.left_text.clone());
                format!("({a} if {c} else {b})")
            }
            "py_zip" => format!("zip({})", self.value.trim()),
            "dict_create" => format!("{{{}}}", self.value.trim()),
            "dict_comp" => {
                let iter = self.input2.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone());
                let cond = self.body.as_ref()
                    .map(|c| format!(" if {}", c.expr_code()))
                    .unwrap_or_default();
                format!("{{{} for {} in {iter}{cond}}}", self.value,
                        self.left_text)
            }
            "py_none" => "None".into(),
            "py_walrus" => format!("({} := {})", self.var(),
                self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.value.clone())),
            "py_map" => format!("{}({}, {})", self.label, self.value,
                self.input.as_ref().map(|e| e.expr_code())
                    .unwrap_or_else(|| self.right_text.clone())),
            "py_range" => format!("range({})", self.value.trim()),
            "py_open" => format!("open({})", self.value.trim()),
            "tuple_create" => if self.value.trim().is_empty() {
                "()".into()
            } else if split_args(self.value.trim()).len() == 1 {
                format!("({},)", self.value.trim().trim_end_matches(','))
            } else { format!("({})", self.value.trim()) },
            "list_create" => format!("[{}]", self.value.trim()),
            "text" => format!("{:?}", self.value),
            "input" => format!("input({:?})", self.value),
            _ if self.is_binary_expr() => {
                let l = match &self.input {
                    Some(e) => e.expr_code(),
                    None if self.left_text.trim().is_empty() => "None".into(),
                    None => self.left_text.trim().to_string(),
                };
                let r = match &self.input2 {
                    Some(e) => e.expr_code(),
                    None if self.right_text.trim().is_empty() => "None".into(),
                    None => self.right_text.trim().to_string(),
                };
                if l == "None" || r == "None" { "None".into() }
                else {
                    match self.kind.as_str() {
                        "compare" => format!("{l} {} {r}", self.cmp_op()),
                        "logic_and" => format!("({l} and {r})"),
                        "logic_or" => format!("({l} or {r})"),
                        "logic_op" => if self.value.trim() == "或" {
                            format!("({l} or {r})")
                        } else { format!("({l} and {r})") },
                        "list_get" => if self.value.trim() == "py" {
                            format!("{l}[{r}]")
                        } else { format!("{l}[{r} - 1]") },
                        "text_join" => format!("(str({l}) + str({r}))"),
                        "text_char" => format!("str({l})[{r} - 1]"),
                        "text_contains" => format!("(str({r}) in str({l}))"),
                        "range" => format!("range({l}, {r} + 1)"),
                        "random" => format!("random.randint({l}, {r})"),
                        _ => format!("({l} {} {r})", self.op_display()),
                    }
                }
            }
            "ultrasonic" => "ultrasonic.distance()".into(),
            "line_sensor" => "line_sensor.read()".into(),
            "light_sensor" => "light_sensor.read()".into(),
            "button_sensor" => "button.is_pressed()".into(),
            _ => {
                let v = self.value.trim();
                if v.is_empty() { "None".into() } else { v.to_string() }
            }
        }
    }
    /// 记事本注释 -> 代码注释行（每行一条 #，空行写 #）
    pub(crate) fn note_code(&self, indent: usize) -> String {
        if !self.has_note() { return String::new(); }
        let pad = "  ".repeat(indent);
        let mut out = String::new();
        for line in self.note.trim().lines() {
            let line = line.trim();
            if line.is_empty() {
                out += &format!("{pad}#\n");
            } else {
                out += &format!("{pad}# {line}\n");
            }
        }
        out
    }
    /// 嵌入表达式（含其嵌套输入）的记事本注释：表达式本身
    /// 生成不了一行，注释统一写到宿主语句上方
    pub(crate) fn expr_note_code(&self, indent: usize) -> String {
        let mut out = self.note_code(indent);
        if let Some(e) = &self.input {
            out += &e.expr_note_code(indent);
        }
        if let Some(e) = &self.input2 {
            out += &e.expr_note_code(indent);
        }
        out
    }
    pub(crate) fn code(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let mut out = String::new();
        // 记事本注释写在本积木上方；嵌入表达式的注释一并
        // 写到宿主上方（py_try 的 input/input2 是语句链，
        // 各自 code() 时带自己的注释，这里不重复收集）
        out += &self.note_code(indent);
        if self.kind != "py_try" {
            if let Some(e) = &self.input {
                out += &e.expr_note_code(indent);
            }
            if let Some(e) = &self.input2 {
                out += &e.expr_note_code(indent);
            }
        }
        match self.kind.as_str() {
            "program_start" => {} // 帽子入口：本身不生成代码，下方链照常生成
            "repeat" => {
                out += &format!("{pad}for _ in range({}):\n", self.param());
                out += &self.body_code(indent);
            }
            "if" => {
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
            }
            "if_else" => {
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
                out += &self.else_code(indent);
            }
            "elif" => {
                // 独立放置的否则如果：生成注释说明位置错误，试运行真报错
                out += &format!("{pad}# 错误：否则如果必须放在如果否则的否则分支里\n");
                out += &format!("{pad}if {}:\n", self.param());
                out += &self.body_code(indent);
                out += &self.else_code(indent);
            }
            "for_each" => {
                let var = if self.left_text.trim().is_empty() {
                    "item".to_string()
                } else { self.left_text.trim().to_string() };
                out += &format!("{pad}for {var} in {}:\n", self.param());
                out += &self.body_code(indent);
            }
            // 重复执行直到【条件】：kind=while 兼容旧存档，语义为 until
            "while" | "repeat_until" => {
                out += &format!("{pad}while not ({}):\n", self.param());
                out += &self.body_code(indent);
            }
            "py_try" => {
                out += &format!("{pad}try:\n");
                out += &self.body_code(indent);
                let exc = if self.value.trim().is_empty() {
                    "Exception".to_string()
                } else { self.value.trim().to_string() };
                out += &format!("{pad}except {exc}:\n");
                out += &match &self.body2 {
                    Some(b) => b.code(indent + 1),
                    None => format!("{}pass\n", "  ".repeat(indent + 1)),
                };
                if !self.right_text.trim().is_empty() {
                    for line in self.right_text.lines() {
                        out += &format!("{pad}{line}\n");
                    }
                }
                if let Some(els) = &self.input2 {
                    out += &format!("{pad}else:\n");
                    out += &els.code(indent + 1);
                }
                if let Some(fin) = &self.input {
                    out += &format!("{pad}finally:\n");
                    out += &fin.code(indent + 1);
                }
            }
            "py_with" => {
                out += &format!("{pad}with {}:\n", self.value.trim());
                out += &self.body_code(indent);
            }
            "module_def" | "method_def" => {
                out += &format!("{pad}def {}({}):\n", self.var(), self.value.trim());
                out += &self.body_code(indent);
            }
            "class_def" => {
                let bases = self.value.trim();
                if bases.is_empty() {
                    out += &format!("{pad}class {}:\n", self.var());
                } else {
                    out += &format!("{pad}class {}({bases}):\n", self.var());
                }
                out += &self.body_code(indent);
            }
            _ => {
                let p = self.param();
                let line = match self.kind.as_str() {
                    _ if self.hw_spec().is_some() =>
                        self.hw_code().unwrap_or_default(),
                    "motor_forward" => format!("car.forward({p})"),
                    "motor_backward" => format!("car.backward({p})"),
                    "motor_turn_left" => format!("car.turn_left({p})"),
                    "motor_turn_right" => format!("car.turn_right({p})"),
                    "motor_stop" => "car.stop()".into(),
                    "servo_angle" => format!("servo[0].angle({p})"),
                    "time_wait" => if self.delay_is_seconds() {
                        format!("time.sleep({p})")
                    } else { format!("time.sleep({p} / 1000)") },
                    "text_print" => format!("print({p})"),
                    "var_set" => format!("{} = {p}", self.var()),
                    "var_change" => format!("{} += {p}", self.var()),
                    "module_call" => format!("{}({})", self.var(),
                        match &self.input {
                            Some(e) => e.expr_code(),
                            None => self.value.trim().to_string(),
                        }),
                    "method_call" => format!("{}.{}({})",
                        self.left_text.trim(), self.var(),
                        match &self.input {
                            Some(e) => e.expr_code(),
                            None => self.value.trim().to_string(),
                        }),
                    "py_call" => format!("{}({})", self.value.trim(),
                                         self.left_text.trim()),
                    "attr_set" => format!("{}.{} = {p}",
                        self.left_text.trim(), self.var()),
                    "return" => format!("return {p}"),
                    "comment" => {
                        let v = self.value.trim();
                        // import 注释积木生成代码原样保留 import 行
                        if v.starts_with("import ")
                            || v.starts_with("from ") {
                            v.to_string()
                        } else {
                            format!("# {v}")
                        }
                    }
                    "list_set" => format!("{}[{}] = {p}",
                        self.left_text.trim(), self.value.trim()),
                    "py_unpack" => format!("{} = {p}", self.left_text.trim()),
                    "list_method" => {
                        // insert(下标, 值)/setdefault(键, 值)：首参在 right_text
                        if matches!(self.value.trim(),
                                    "insert" | "setdefault")
                            && !self.right_text.trim().is_empty() {
                            format!("{}.{}({}, {p})",
                                self.left_text.trim(), self.value.trim(),
                                self.right_text.trim())
                        } else if self.value.trim() == "sort"
                            && self.right_text.contains("reverse") {
                            format!("{}.sort({})", self.left_text.trim(),
                                    self.right_text.trim())
                        } else if self.input.is_some() {
                            format!("{}.{}({p})", self.left_text.trim(),
                                    self.value.trim())
                        } else {
                            format!("{}.{}()", self.left_text.trim(),
                                    self.value.trim())
                        }
                    }
                    "list_append" => format!("{}.append({p})",
                        if self.left_text.trim().is_empty() { "None" }
                        else { self.left_text.trim() }),
                    "py_assert" => if self.right_text.trim().is_empty() {
                        format!("assert {p}")
                    } else {
                        format!("assert {p}, {}", self.right_text.trim())
                    },
                    "py_del" => format!("del {}", self.left_text.trim()),
                    "py_raise" => format!("raise {}({p})",
                        if self.left_text.trim().is_empty() {
                            "Exception"
                        } else { self.left_text.trim() }),
                    "break" => "break".into(),
                    "continue" => "continue".into(),
                    _ if ext_block_def(&self.kind).is_some() => {
                        let def = ext_block_def(&self.kind).unwrap();
                        // 文本参数手填时自动加引号；嵌入表达式/已带引号不重复。
                        // 单槽引脚块旧程序空值回退默认引脚；
                        // WiFi 旧单槽 value 是名称，密码按空处理
                        let arg = if self.is_ext_pin_only()
                            && p == "None" {
                            self.ext_pin()
                        } else if self.kind == "ext_wifi_connect"
                            && self.input.is_none() {
                            let (_, pass) = self.wifi_name_password();
                            format!("\"{}\"",
                                pass.replace('\\', "\\\\")
                                    .replace('"', "\\\""))
                        } else if def.param_text && self.input.is_none()
                            && p != "None" && !p.starts_with('"')
                            && !p.starts_with('\'') {
                            format!("\"{}\"", p.replace('\\', "\\\\")
                                .replace('"', "\\\""))
                        } else { p.clone() };
                        self.ext_template_code(&def, &arg,
                                               self.input.is_some())
                    }
                    _ if self.kind.starts_with("ext_") => format!(
                        "# 错误：未知积木「{}」({})，已删除或未导入，请删除后再下载",
                        self.label, self.kind),
                    _ => format!("# {}", self.label),
                };
                out += &format!("{pad}{line}\n");
            }
        }
        if let Some(next) = &self.next {
            out += &next.code(indent);
        }
        out
    }
    pub(crate) fn body_code(&self, indent: usize) -> String {
        match &self.body {
            Some(b) => b.code(indent + 1),
            None => format!("{}pass\n", "  ".repeat(indent + 1)),
        }
    }
    /// 否则分支代码：body2 头部是否则如果时生成 elif 链，否则 else
    pub(crate) fn else_code(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        match &self.body2 {
            Some(b) if b.kind == "elif" => {
                let mut out = b.note_code(indent);
                if let Some(e) = &b.input {
                    out += &e.expr_note_code(indent);
                }
                out += &format!("{pad}elif {}:\n", b.param());
                out += &b.body_code(indent);
                out += &b.else_code(indent);
                if let Some(next) = &b.next {
                    out += &next.code(indent);
                }
                out
            }
            Some(b) => format!("{pad}else:\n") + &b.code(indent + 1),
            None => format!("{pad}else:\n{}pass\n", "  ".repeat(indent + 1)),
        }
    }
}

impl TargetLang {
    pub(crate) fn name(&self) -> &'static str {
        match self { TargetLang::Python => "Python", TargetLang::MicroPython => "MicroPython" }
    }
}

pub(crate) fn generated_code_for(canvas: &[Block],
                             enabled_extensions: &[String],
                             target_lang: TargetLang) -> String {
    let mut code = match target_lang {
        TargetLang::Python => String::from(
            "# 目标：Python\nimport time\nimport math\nimport random\n# 通用模块积木（舵机/LED/蜂鸣器/电机/显示屏/摇杆/WiFi）下载时注入板端驱动，桌面 Python 无此硬件接口\n\n"),
        TargetLang::MicroPython => String::from(
            "# 目标：MicroPython（语法子集；input/列表方法需板端支持）\nimport time\nimport math\nimport urandom\ndef _randint(a, b):\n    return a + urandom.getrandbits(16) % (b - a + 1)\n\n"),
    };
    if canvas.iter().any(block_has_hw) {
        code += "# 硬件通用接口 hw.*：占位接口，需由导入的开发板驱动提供映射后才能上真机\n\n";
    }
    // 停用扩展的残留积木：代码照常生成但加警告注释
    let disabled_ext: Vec<String> = ext_kinds_in_canvas(canvas)
        .iter().filter_map(|k| ext_block_def(k))
        .filter(|d| !enabled_extensions.contains(&d.extension_id))
        .map(|d| extension_name(&d.extension_id)).collect();
    if !disabled_ext.is_empty() {
        let mut names = disabled_ext.clone();
        names.sort(); names.dedup();
        code += &format!("# 警告：扩展「{}」已停用，画布上仍有其积木\n\n",
                         names.join("、"));
    }
    let unknown_ext = unknown_ext_kinds_in_canvas(canvas);
    if !unknown_ext.is_empty() {
        let names: Vec<String> = unknown_ext.iter()
            .map(|(k, l)| format!("「{l}」({k})")).collect();
        code += &format!(
            "# 错误：未知积木 {}，已删除或未导入，请删除后再下载\n\n",
            names.join("、"));
    }
    // 模块定义先生成，保证调用在定义之后；定义后面挂的语句链
    // 不随定义提升，按原顺序在主流程生成（与试运行一致）
    for b in canvas {
        if matches!(b.kind.as_str(), "module_def" | "class_def") {
            let mut def = b.clone();
            def.next = None;
            code += &def.code(0);
            code += "\n";
        }
    }
    let has_hat = canvas.iter().any(|b| b.is_hat());
    for b in canvas {
        if b.shape() != Shape::Expr && (!has_hat || b.is_hat()) {
            if matches!(b.kind.as_str(), "module_def" | "class_def") {
                if let Some(next) = &b.next { code += &next.code(0); }
            } else {
                code += &b.code(0);
            }
        }
    }
    if target_lang == TargetLang::MicroPython {
        code = code.replace("random.randint(", "_randint(");
    }
    code
}

/// 通用 MicroPython 板端驱动：把通用硬件积木的 hw.* 映射到
/// machine。随 main.py 一起下载，板端不需预装 RobotBlocks 库；
/// 不绑定某块开发板，引脚按各板命名传给 machine.Pin。
pub(crate) const MICROPYTHON_HW_DRIVER: &str = r##"import machine as _machine
import time as _time

class _RobotBlocksHW:
    def __init__(self):
        self._pins = {}
        self._pin_modes = {}
        self._pwms = {}
        self._adcs = {}
        self._uarts = {}
        self._i2cs = {}
        self._spis = {}
        self._timers = {}
        self._timer_start = {}
        self._irq_flags = {}

    def _pin_id(self, pin):
        # 通用引脚标识：数字/GPIO21/D13 归一为编号；
        # A0/PA5/P1_13 等板上命名原样交给 machine.Pin，
        # 由具体开发板的 MicroPython 解释，不写死某块板范围。
        if isinstance(pin, bool):
            raise ValueError('引脚标识不合法')
        if isinstance(pin, int):
            return pin
        text = str(pin).strip().upper().replace(' ', '')
        if text.startswith('GPIO') and text[4:].isdigit():
            return int(text[4:])
        if text.startswith('D') and text[1:].isdigit():
            return int(text[1:])
        if text.isdigit():
            return int(text)
        if not text:
            raise ValueError('引脚标识不能为空')
        return text

    def _pin(self, pin, mode=None, pull=None):
        number = self._pin_id(pin)
        current = self._pins.get(number)
        if current is None or (mode is not None
                and self._pin_modes.get(number) != (mode, pull)):
            if mode is None:
                current = _machine.Pin(number)
            elif pull is None:
                current = _machine.Pin(number, mode)
            else:
                current = _machine.Pin(number, mode, pull)
            self._pins[number] = current
            if mode is not None:
                self._pin_modes[number] = (mode, pull)
        return current

    def pin_mode(self, pin, mode):
        modes = {
            'input': (_machine.Pin.IN, None),
            'output': (_machine.Pin.OUT, None),
            'input_pullup': (_machine.Pin.IN,
                             getattr(_machine.Pin, 'PULL_UP', None)),
            'input_pulldown': (_machine.Pin.IN,
                               getattr(_machine.Pin, 'PULL_DOWN', None)),
        }
        if mode not in modes:
            raise ValueError('引脚模式不合法: ' + str(mode))
        pin_mode, pull = modes[mode]
        self._pin(pin, pin_mode, pull)

    def digital_write(self, pin, level):
        self._pin(pin, _machine.Pin.OUT).value(1 if level else 0)

    def pin_toggle(self, pin):
        target = self._pin(pin, _machine.Pin.OUT)
        target.value(0 if target.value() else 1)

    def digital_read(self, pin):
        return self._pin(pin).value()

    def analog_read(self, pin):
        number = self._pin_id(pin)
        adc = self._adcs.get(number)
        if adc is None:
            adc = _machine.ADC(_machine.Pin(number))
            try:
                adc.atten(_machine.ADC.ATTN_11DB)
            except Exception:
                pass
            self._adcs[number] = adc
        if hasattr(adc, 'read_u16'):
            return adc.read_u16() >> 4
        return adc.read()

    def _pwm(self, pin):
        number = self._pin_id(pin)
        pwm = self._pwms.get(number)
        if pwm is None:
            try:
                pwm = _machine.PWM(_machine.Pin(number),
                                   freq=1000, duty_u16=0)
            except TypeError:
                pwm = _machine.PWM(_machine.Pin(number), freq=1000)
            self._pwms[number] = pwm
        return pwm

    def pwm_write(self, pin, duty):
        if duty < 0 or duty > 255:
            raise ValueError('PWM 占空比须为 0 到 255')
        pwm = self._pwm(pin)
        if hasattr(pwm, 'duty_u16'):
            pwm.duty_u16(int(duty) * 257)
        else:
            pwm.duty(int(duty) * 1023 // 255)

    def pwm_frequency(self, pin, frequency):
        if frequency <= 0:
            raise ValueError('PWM 频率须为正整数')
        self._pwm(pin).freq(int(frequency))

    def serial_init(self, bus, baud):
        bus = int(bus)
        if bus == 0:
            try:
                self._uarts[bus] = _machine.UART(0, baudrate=int(baud))
            except Exception:
                self._uarts[bus] = None
        else:
            self._uarts[bus] = _machine.UART(bus, baudrate=int(baud))

    def _uart(self, bus):
        bus = int(bus)
        if bus not in self._uarts:
            self.serial_init(bus, 115200)
        return self._uarts[bus]

    def serial_write(self, bus, data):
        uart = self._uart(bus)
        if uart is None:
            print(data, end='')
        else:
            uart.write(data if isinstance(data, (bytes, bytearray)) else str(data))

    def serial_available(self, bus):
        uart = self._uart(bus)
        return 0 if uart is None else uart.any()

    def serial_read(self, bus):
        uart = self._uart(bus)
        if uart is None:
            return ''
        data = uart.read()
        return '' if data is None else data.decode('utf-8', 'ignore')

    def i2c_init(self, bus, frequency):
        bus = int(bus)
        # 不写死某块板的 SCL/SDA：用该板 MicroPython 的默认总线引脚；
        # 需要指定引脚的板子由导入模块模板给出，不在通用驱动里猜。
        self._i2cs[bus] = _machine.I2C(bus, freq=int(frequency))

    def _i2c(self, bus):
        bus = int(bus)
        if bus not in self._i2cs:
            self.i2c_init(bus, 100000)
        return self._i2cs[bus]

    def i2c_write(self, bus, address, register, value):
        self._i2c(bus).writeto_mem(
            int(address), int(register), bytes([int(value) & 255]))

    def i2c_read(self, bus, address, register):
        return self._i2c(bus).readfrom_mem(
            int(address), int(register), 1)[0]

    def i2c_scan(self, bus):
        return self._i2c(bus).scan()

    def spi_init(self, bus, frequency):
        bus = int(bus)
        self._spis[bus] = _machine.SPI(
            bus, baudrate=int(frequency), polarity=0, phase=0)

    def _spi(self, bus):
        bus = int(bus)
        if bus not in self._spis:
            self.spi_init(bus, 1000000)
        return self._spis[bus]

    def spi_write(self, bus, value):
        self._spi(bus).write(bytes([int(value) & 255]))

    def spi_transfer(self, bus, value):
        received = bytearray(1)
        self._spi(bus).write_readinto(
            bytes([int(value) & 255]), received)
        return received[0]

    def delay_ms(self, milliseconds):
        if milliseconds < 0:
            raise ValueError('延时不能为负数')
        _time.sleep_ms(int(milliseconds))

    def delay_us(self, microseconds):
        if microseconds < 0:
            raise ValueError('延时不能为负数')
        _time.sleep_us(int(microseconds))

    def millis(self):
        return _time.ticks_ms()

    def micros(self):
        return _time.ticks_us()

    def interrupt_enable(self, pin, trigger):
        triggers = {
            'rising': getattr(_machine.Pin, 'IRQ_RISING', None),
            'falling': getattr(_machine.Pin, 'IRQ_FALLING', None),
            'high': getattr(_machine.Pin, 'IRQ_HIGH_LEVEL', None),
            'low': getattr(_machine.Pin, 'IRQ_LOW_LEVEL', None),
        }
        if triggers['rising'] is not None \
                and triggers['falling'] is not None:
            triggers['both'] = triggers['rising'] | triggers['falling']
        if triggers.get(trigger) is None:
            raise ValueError('这块开发板不支持该中断触发方式: '
                             + str(trigger))
        number = self._pin_id(pin)
        self._irq_flags[number] = False
        def handler(_pin, number=number):
            self._irq_flags[number] = True
        self._pin(number).irq(trigger=triggers[trigger], handler=handler)

    def interrupt_disable(self, pin):
        number = self._pin_id(pin)
        self._pin(number).irq(handler=None)
        self._irq_flags.pop(number, None)

    def interrupt_triggered(self, pin):
        return bool(self._irq_flags.get(self._pin_id(pin), False))

    def interrupt_clear(self, pin):
        self._irq_flags[self._pin_id(pin)] = False

    def timer_start(self, timer_id, period_ms):
        timer_id = int(timer_id)
        if period_ms <= 0:
            raise ValueError('定时器周期须为正整数')
        timer = self._timers.get(timer_id)
        if timer is None:
            timer = _machine.Timer(timer_id)
            self._timers[timer_id] = timer
        self._timer_start[timer_id] = _time.ticks_ms()
        timer.init(period=int(period_ms), mode=_machine.Timer.PERIODIC,
                   callback=lambda _timer: None)

    def timer_stop(self, timer_id):
        timer_id = int(timer_id)
        timer = self._timers.get(timer_id)
        if timer is not None:
            timer.deinit()
        self._timer_start.pop(timer_id, None)

    def timer_read(self, timer_id):
        start = self._timer_start.get(int(timer_id))
        if start is None:
            return 0
        return _time.ticks_diff(_time.ticks_ms(), start)

hw = _RobotBlocksHW()

"##;

/// 通用 MicroPython 模块驱动：舵机/LED/蜂鸣器/电机/
/// 显示屏(SSD1306 I2C/SPI)/摇杆/WiFi，随 main.py 一起下载
/// 注入，引脚来自积木参数、不绑定某块开发板。只在画布
/// 真用到通用模块积木时注入。
pub(crate) const MICROPYTHON_MODULE_DRIVER: &str = r##"# RobotBlocks 通用模块驱动（随 main.py 下载注入）：
# 舵机/LED/蜂鸣器/电机/显示屏(SSD1306 I2C/SPI)/摇杆/WiFi。
# 引脚来自积木参数，不绑定某块开发板；各模块按需导入
# 板端库，缺库时真报错。电机单引脚只能 PWM 调速，
# 方向由驱动板接线决定（反转块同为 PWM 驱动）。
import machine as _machine

def _rb_pin_id(pin):
    if isinstance(pin, bool):
        raise ValueError('引脚标识不合法')
    if isinstance(pin, int):
        return pin
    text = str(pin).strip().upper().replace(' ', '')
    if text.startswith('GPIO') and text[4:].isdigit():
        return int(text[4:])
    if text.startswith('D') and text[1:].isdigit():
        return int(text[1:])
    if text.isdigit():
        return int(text)
    if not text:
        raise ValueError('引脚标识不能为空')
    return text

_rb_pwms = {}

def _rb_pwm(pin, freq):
    number = _rb_pin_id(pin)
    pwm = _rb_pwms.get(number)
    if pwm is None:
        try:
            pwm = _machine.PWM(_machine.Pin(number), freq=freq, duty_u16=0)
        except TypeError:
            pwm = _machine.PWM(_machine.Pin(number), freq=freq)
        _rb_pwms[number] = pwm
    elif pwm.freq() != freq:
        pwm.freq(freq)
    return pwm

def _rb_duty(pwm, percent):
    percent = max(0.0, min(100.0, float(percent)))
    if hasattr(pwm, 'duty_u16'):
        pwm.duty_u16(int(percent * 65535 / 100))
    else:
        pwm.duty(int(percent * 1023 / 100))

def _rb_pwm_stop(pin):
    number = _rb_pin_id(pin)
    pwm = _rb_pwms.pop(number, None)
    if pwm is not None:
        _rb_duty(pwm, 0)
        try:
            pwm.deinit()
        except Exception:
            pass

class _RBServo:
    def angle(self, pin, angle):
        if angle < 0 or angle > 180:
            raise ValueError('舵机角度须为 0 到 180')
        # 50Hz，0.5ms-2.5ms 脉宽对应 0-180 度
        _rb_duty(_rb_pwm(pin, 50), (500 + angle * 2000 / 180) / 200)
    def speed(self, pin, speed):
        if speed < -100 or speed > 100:
            raise ValueError('舵机速度须为 -100 到 100')
        self.angle(pin, 90 + speed * 0.9)
    def stop(self, pin):
        _rb_pwm_stop(pin)

class _RBLED:
    def __init__(self):
        self._strips = {}
        self._state = {}
    def _strip(self, pin):
        number = _rb_pin_id(pin)
        strip = self._strips.get(number)
        if strip is None:
            from neopixel import NeoPixel
            strip = NeoPixel(_machine.Pin(number), 1)
            self._strips[number] = strip
            self._state[number] = [255, 255, 255, 255]
        return number, strip
    def _show(self, pin):
        number, strip = self._strip(pin)
        r, g, b, bright = self._state[number]
        strip[0] = (r * bright // 255, g * bright // 255,
                    b * bright // 255)
        strip.write()
    def on(self, pin):
        self._show(pin)
    def off(self, pin):
        number, strip = self._strip(pin)
        strip[0] = (0, 0, 0)
        strip.write()
    def set_color(self, pin, color):
        number, strip = self._strip(pin)
        if isinstance(color, str):
            text = color.strip().lstrip('#')
            if len(text) != 6:
                raise ValueError('色值须为 #RRGGBB')
            rgb = [int(text[i:i + 2], 16) for i in (0, 2, 4)]
        else:
            rgb = [int(c) for c in color]
        if len(rgb) != 3 or any(c < 0 or c > 255 for c in rgb):
            raise ValueError('色值分量须为 0 到 255')
        self._state[number][0:3] = rgb
        self._show(pin)
    def set_brightness(self, pin, brightness):
        if brightness < 0 or brightness > 255:
            raise ValueError('LED 亮度须为 0 到 255')
        number, strip = self._strip(pin)
        self._state[number][3] = int(brightness)
        self._show(pin)

class _RBBuzzer:
    def beep(self, pin, frequency):
        if frequency < 31 or frequency > 8000:
            raise ValueError('蜂鸣频率须为 31 到 8000 Hz')
        _rb_duty(_rb_pwm(pin, int(frequency)), 50)
    def stop(self, pin):
        _rb_pwm_stop(pin)

class _RBMotor:
    def run(self, pin, speed):
        if speed < 0 or speed > 100:
            raise ValueError('电机速度须为 0 到 100')
        _rb_duty(_rb_pwm(pin, 1000), speed)
    def reverse(self, pin, speed):
        # 单引脚 PWM 只能调速，方向由驱动板接线决定
        self.run(pin, speed)
    def stop(self, pin):
        _rb_pwm_stop(pin)

class _RBDisplay:
    # SSD1306：协议 I2C/SPI、分辨率宽x高可自填、
    # I2C 地址 0x3C/0x3D 或 SPI 引脚 DC/CS/RES 由
    # 屏幕设置/接线积木决定；无设置块默认 I2C 128x64 0x3C
    def __init__(self):
        self._spi = False
        self._w = 128
        self._h = 64
        self._addr = 0x3C
        self._pins = None
        self._bus = None
        self._dc = None
        self._cs = None
        self._fb = None
        self._buf = None
    def config(self, protocol, resolution):
        proto = str(protocol).strip().upper()
        if proto not in ('I2C', 'SPI'):
            raise ValueError('屏幕协议只能选 I2C 或 SPI')
        res = str(resolution).strip().replace('x', '×').replace('X', '×').replace('*', '×').replace(' ', '')
        parts = res.split('×')
        try:
            w, h = int(parts[0]), int(parts[1])
            if len(parts) != 2 or not (8 <= w <= 1024 and 8 <= h <= 1024):
                raise ValueError
        except Exception:
            raise ValueError('屏幕分辨率不合法，宽高填 8-1024 的整数，如 128×64')
        self._spi = proto == 'SPI'
        self._w = w
        self._h = h
        self._fb = None
    def wiring(self, text):
        t = str(text).strip()
        if not self._spi:
            addr = {'0x3c': 0x3C, '60': 0x3C,
                    '0x3d': 0x3D, '61': 0x3D}.get(t.lower())
            if addr is None:
                raise ValueError('I2C 屏幕地址只能填 0x3C 或 0x3D')
            self._addr = addr
        else:
            up = t.upper()
            pins = {}
            for name in ('DC', 'CS', 'RES', 'RST'):
                pos = up.find(name)
                if pos >= 0:
                    rest = up[pos + len(name):].lstrip('=: ,')
                    pin = ''
                    for ch in rest:
                        if ch.isalnum():
                            pin += ch
                        else:
                            break
                    if pin:
                        pins[name] = pin
            if 'DC' not in pins or 'CS' not in pins:
                raise ValueError(
                    'SPI 屏幕接线请填 DC/CS 引脚，如 DC9 CS10 RES8')
            self._pins = (pins['DC'], pins['CS'],
                          pins.get('RES', pins.get('RST')))
        self._fb = None
    def _ensure(self):
        if self._fb is not None:
            return
        import framebuf
        if self._spi:
            if self._pins is None:
                raise ValueError(
                    'SPI 屏幕未设接线，请加屏幕接线积木填 DC/CS 引脚')
            dc, cs, res = self._pins
            self._bus = _machine.SPI(
                0, baudrate=8000000, polarity=0, phase=0)
            self._dc = _machine.Pin(_rb_pin_id(dc), _machine.Pin.OUT)
            self._cs = _machine.Pin(_rb_pin_id(cs), _machine.Pin.OUT)
            self._cs.value(1)
            if res:
                rst = _machine.Pin(_rb_pin_id(res), _machine.Pin.OUT)
                rst.value(1)
                rst.value(0)
                rst.value(1)
        else:
            self._bus = _machine.I2C(0)
            if self._addr not in self._bus.scan():
                raise OSError(
                    'I2C 屏幕地址 0x%02X 无响应，检查接线/地址'
                    % self._addr)
        mux = min(self._h - 1, 0x3F)
        com = 0x12 if self._h >= 64 else 0x02
        for cmd in (0xAE, 0xD5, 0x80, 0xA8, mux, 0xD3, 0x00,
                    0x40, 0x8D, 0x14, 0x20, 0x00, 0xA1, 0xC8,
                    0xDA, com, 0x81, 0xCF, 0xD9, 0xF1, 0xDB,
                    0x40, 0xA4, 0xA6, 0xAF):
            self._cmd(cmd)
        self._buf = bytearray(self._w * ((self._h + 7) // 8))
        self._fb = framebuf.FrameBuffer(
            self._buf, self._w, self._h, framebuf.MONO_VLSB)
        self.clear()
    def _cmd(self, cmd):
        if self._spi:
            self._dc.value(0)
            self._cs.value(0)
            self._bus.write(bytes([cmd]))
            self._cs.value(1)
        else:
            self._bus.writeto(self._addr, bytes([0x00, cmd]))
    def _flush(self):
        self._cmd(0x21); self._cmd(0); self._cmd(self._w - 1)
        self._cmd(0x22); self._cmd(0); self._cmd((self._h + 7) // 8 - 1)
        if self._spi:
            self._dc.value(1)
            self._cs.value(0)
            self._bus.write(self._buf)
            self._cs.value(1)
        else:
            for i in range(0, len(self._buf), 16):
                self._bus.writeto(
                    self._addr, b'\x40' + self._buf[i:i + 16])
    def show_text(self, text):
        self._ensure()
        self._fb.fill(0)
        for i, line in enumerate(
                str(text).split('\n')[:self._h // 10]):
            self._fb.text(line, 0, i * 10, 1)
        self._flush()
    def show_number(self, number):
        self.show_text(str(number))
    def clear(self):
        self._ensure()
        self._fb.fill(0)
        self._flush()
    def set_brightness(self, brightness):
        if brightness < 0 or brightness > 255:
            raise ValueError('屏幕亮度须为 0 到 255')
        self._ensure()
        self._cmd(0x81)
        self._cmd(int(brightness))

class _RBJoystick:
    def __init__(self):
        self._adcs = {}
    def _read(self, pin):
        number = _rb_pin_id(pin)
        adc = self._adcs.get(number)
        if adc is None:
            adc = _machine.ADC(_machine.Pin(number))
            try:
                adc.atten(_machine.ADC.ATTN_11DB)
            except Exception:
                pass
            self._adcs[number] = adc
        if hasattr(adc, 'read_u16'):
            return adc.read_u16() >> 4
        return adc.read()
    def x(self, pin):
        return self._read(pin)
    def y(self, pin):
        return self._read(pin)
    def pressed(self, pin):
        # 按下接地（上拉输入），低电平为按下
        try:
            target = _machine.Pin(
                _rb_pin_id(pin), _machine.Pin.IN,
                _machine.Pin.PULL_UP)
        except Exception:
            target = _machine.Pin(_rb_pin_id(pin), _machine.Pin.IN)
        return target.value() == 0

class _RBWifi:
    def __init__(self):
        self._wlan = None
    def _ensure(self):
        if self._wlan is None:
            import network
            self._wlan = network.WLAN(network.STA_IF)
            self._wlan.active(True)
        return self._wlan
    def connect(self, name, password):
        if not str(name).strip():
            raise ValueError('WiFi 名称不能为空')
        wlan = self._ensure()
        if password:
            wlan.connect(str(name), str(password))
        else:
            wlan.connect(str(name))
    def disconnect(self):
        self._ensure().disconnect()
    def is_connected(self):
        return self._ensure().isconnected()
    def signal_strength(self):
        # 未连接返回 -100（无信号），连接时为 RSSI dBm
        wlan = self._ensure()
        if not wlan.isconnected():
            return -100
        try:
            return wlan.status('rssi')
        except Exception:
            return -100

servo = _RBServo()
led = _RBLED()
buzzer = _RBBuzzer()
motor = _RBMotor()
display = _RBDisplay()
joystick = _RBJoystick()
wifi = _RBWifi()

"##;

/// 生成可直接下载到开发板 main.py 的 MicroPython 程序（通用，
/// 不绑定某块板）。停用扩展残留、已删除的未知积木、没有
/// 真机驱动的自定义模块在下载前拦下真报错；通用模块
/// （舵机/LED/蜂鸣器/电机/显示屏/摇杆/WiFi）注入板端
/// 驱动放行，不把注定 NameError 的程序写进板子装成功。
pub(crate) fn micropython_download_code_for(
    canvas: &[Block], enabled_extensions: &[String])
    -> Result<String, String> {
    let disabled: Vec<String> = ext_kinds_in_canvas(canvas)
        .iter().filter_map(|k| ext_block_def(k))
        .filter(|d| !enabled_extensions.contains(&d.extension_id))
        .map(|d| format!("「{}」的{}",
                         extension_name(&d.extension_id), d.label))
        .collect();
    if !disabled.is_empty() {
        return Err(format!(
            "扩展已停用，画布上残留积木 {}，请启用或删除后再下载",
            disabled.join("、")));
    }
    let unknown = unknown_ext_kinds_in_canvas(canvas);
    if !unknown.is_empty() {
        let names: Vec<String> = unknown.iter()
            .map(|(k, l)| format!("「{l}」({k})")).collect();
        return Err(format!(
            "未知积木 {} 已删除或未导入，请删除后再下载",
            names.join("、")));
    }
    // 自定义导入模块只有积木定义数据、没有板端驱动，
    // 下载真报错点名；内置通用模块注入驱动放行
    const GENERIC_MODULES: [&str; 7] = [
        "servo", "led", "buzzer", "motor", "display",
        "joystick", "wifi"];
    let custom: Vec<String> = ext_kinds_in_canvas(canvas)
        .iter().filter_map(|k| ext_block_def(k))
        .filter(|d| !GENERIC_MODULES.contains(
            &d.extension_id.as_str()))
        .map(|d| format!("「{}」的{}",
                         extension_name(&d.extension_id), d.label))
        .collect();
    if !custom.is_empty() {
        return Err(format!(
            "{} 没有通用真机驱动，不能下载；请改用硬件/通用模块积木",
            custom.join("、")));
    }
    // 显示屏设置/接线下载前真校验：协议/分辨率/地址/
    // SPI 引脚非法或 SPI 缺接线不写进板子
    {
        let setup = display_setup_blocks(canvas);
        let mut spi = false;
        let mut has_wiring = false;
        for b in &setup {
            if b.kind == "ext_display_config" {
                spi = parse_display_config(
                    &b.left_text, &b.value)?.0;
            }
        }
        for b in &setup {
            if b.kind == "ext_display_wiring" {
                has_wiring = true;
                if b.input.is_some() {
                    return Err(
                        "屏幕接线只能填固定地址/引脚，不能嵌表达式"
                            .into());
                }
                parse_display_wiring(&b.value, spi)?;
            }
        }
        if spi && !has_wiring {
            return Err(
                "屏幕设置选了 SPI 但没有接线，请加屏幕接线积木填 DC/CS 引脚，如 DC9 CS10 RES8"
                    .into());
        }
    }
    let use_modules = ext_kinds_in_canvas(canvas)
        .iter().filter_map(|k| ext_block_def(k))
        .any(|d| GENERIC_MODULES.contains(
            &d.extension_id.as_str()));
    let mut code = generated_code_for(
        canvas, enabled_extensions, TargetLang::MicroPython);
    // 旧传感器表达式（非 ext_ 的历史 kind）同样没有驱动
    for (needle, name) in [
        ("car.", "智能小车旧积木"), ("servo[", "舵机旧积木"),
        ("ultrasonic.", "超声波"), ("line_sensor.", "巡线传感器"),
        ("light_sensor.", "光线传感器"),
        ("button.is_pressed", "按键"),
    ] {
        if code.contains(needle) {
            return Err(format!(
                "「{name}」积木没有通用真机驱动，不能下载；请改用硬件引脚积木"));
        }
    }
    code = code.replace(
        "# 硬件通用接口 hw.*：占位接口，需由导入的开发板驱动提供映射后才能上真机\n\n",
        "");
    code = code.replace(
        "# 目标：MicroPython（语法子集；input/列表方法需板端支持）",
        "# RobotBlocks main.py");
    let mut out = String::from("# RobotBlocks\n");
    if code.contains("json.") && !code.contains("import json") {
        out += "import json\n";
    }
    if code.contains("random.") {
        out += "import urandom as random\n";
    }
    if code.contains("hw.") {
        out += MICROPYTHON_HW_DRIVER;
    }
    if use_modules {
        out += MICROPYTHON_MODULE_DRIVER;
    }
    out += &code;
    Ok(out)
}

impl App {
    pub(crate) fn generated_code(&self) -> String {
        generated_code_for(&self.canvas, &self.enabled_extensions,
                           self.target_lang)
    }
    pub(crate) fn micropython_download_code(&self)
        -> Result<String, String> {
        micropython_download_code_for(
            &self.canvas, &self.enabled_extensions)
    }
}
