//! 代码反向生成：Python 源码解析为积木。

use crate::*;

pub(crate) struct PyLine { pub(crate) no: usize, pub(crate) indent: usize, pub(crate) text: String }

pub(crate) fn py_err(line: usize, msg: &str) -> String {
    format!("第 {line} 行：{msg}")
}

pub(crate) fn py_is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().next().map(|c| c.is_alphabetic() || c == '_').unwrap_or(false)
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !matches!(s, "if" | "elif" | "else" | "for" | "while" | "def"
            | "return" | "break" | "continue" | "pass" | "import"
            | "class" | "try" | "with" | "lambda" | "and" | "or"
            | "not" | "in" | "True" | "False" | "None")
}

/// 去掉整行外层成对括号（括号内完整包住才去）
pub(crate) fn py_strip_parens(s: &str) -> &str {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('(') && s.ends_with(')') {
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in s.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth == 0 && i != s.len() - 1 { return s; }
                    }
                    _ => {}
                },
            }
        }
        if depth == 0 { return py_strip_parens(&s[1..s.len() - 1]); }
    }
    s
}

/// 找顶层（括号/引号外）运算符位置，from_right 取最右（左结合）
pub(crate) fn py_find_top_op(s: &str, ops: &[&str], from_right: bool)
    -> Option<(usize, &'static str)> {
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut found: Option<(usize, &str)> = None;
    // 已匹配多字符运算符（//、**、<= 等）的后续字符不再参与匹配：
    // 否则 (lo+hi)//2 的第二个 / 会被当单 / 覆盖，左半截成 "(lo+hi)/"，
    // 右操作数为空报「表达式为空」；** 同理。
    let mut skip_until = 0usize;
    for (i, c) in &bytes {
        let i = *i;
        match quote {
            Some(q) => if *c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(*c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && i >= skip_until => {
                    for op in ops {
                        if s[i..].starts_with(op) {
                            // 一元正负号不算二元：左侧为空或运算符/左括号时跳过
                            if matches!(*op, "+" | "-") {
                                let before = s[..i].trim_end();
                                if before.is_empty()
                                    || before.ends_with(|c| matches!(c,
                                        '(' | '[' | ',' | '+' | '-' | '*'
                                        | '/' | '%' | '=' | '<' | '>' | '!')) {
                                    continue;
                                }
                            }
                            // ** 与 // 是更高优先级整组：本组不拆，
                            // 且整组跳过，第二个 * / 不再误匹配
                            if matches!(*op, "*" | "/")
                                && (s[i..].starts_with("**")
                                    || s[i..].starts_with("//")) {
                                skip_until = i + 2;
                                break;
                            }
                            if !from_right {
                                return Some((i, leak_op(op)));
                            }
                            found = Some((i, op));
                            skip_until = i + op.len();
                            break;
                        }
                    }
                }
                _ => {}
            },
        }
    }
    found.map(|(i, op)| (i, leak_op(op)))
}

pub(crate) fn leak_op(op: &str) -> &'static str {
    match op {
        "==" => "==", "!=" => "!=", "<=" => "<=", ">=" => ">=",
        "<" => "<", ">" => ">", "+" => "+", "-" => "-",
        "*" => "*", "/" => "/", "%" => "%", "**" => "**",
        "//" => "//", "<<" => "<<", ">>" => ">>",
        "&" => "&", "|" => "|", "^" => "^", _ => "+",
    }
}

/// 找顶层关键词（and/or），要求词边界
pub(crate) fn py_find_top_keyword(s: &str, kw: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && s[i..].starts_with(kw) => {
                    let before_ok = i == 0 || !s[..i].chars().last()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                    let after = &s[i + kw.len()..];
                    let after_ok = after.is_empty() || !after.chars().next()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                    if before_ok && after_ok { return Some(i); }
                }
                _ => {}
            },
        }
    }
    None
}

pub(crate) fn py_binary(kind: &str, label: &str, colour: [u8; 3], op: &str,
             left: &str, right: &str, line: usize) -> Result<Block, String> {
    let mut b = Block::new(kind, label, colour, op);
    b.left_text = left.trim().to_string();
    b.right_text = right.trim().to_string();
    b.input = Some(Box::new(py_expr(left, line)?));
    b.input2 = Some(Box::new(py_expr(right, line)?));
    Ok(b)
}

/// 顶层（括号/引号外）是否含某字符，返回位置
pub(crate) fn py_find_top_char(s: &str, target: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => {
                // 目标本身是括号（如找 '['）时必须先判，否则被深度分支吞掉
                if depth == 0 && c == target { return Some(i); }
                match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                }
            }
        }
    }
    None
}

/// 下标/切片拆分：base[inside] 且右括号在末尾，返回 (base, inside)
pub(crate) fn py_bracket_parts(s: &str) -> Option<(&str, &str)> {
    if !s.ends_with(']') { return None; }
    // 逐个候选 '['：配对 ']' 恰在末尾的才是下标起点。
    // arr[0] 命中第一个；arr[i][j] 第一个配对在中间、第二个才命中，
    // base=arr[i] 递归解析；f(x)[0]、[1,2][0] 同理。
    for (open, c) in s.char_indices() {
        if c != '[' || open == 0 { continue; }
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        let mut matched_at_end = false;
        for (i, c2) in s[open..].char_indices() {
            match quote {
                Some(q) => if c2 == q { quote = None; },
                None => match c2 {
                    '"' | '\'' => quote = Some(c2),
                    '[' | '(' | '{' => depth += 1,
                    ']' | ')' | '}' => {
                        depth -= 1;
                        if depth == 0 {
                            matched_at_end = open + i == s.len() - 1;
                            break;
                        }
                        if depth < 0 { break; }
                    }
                    _ => {}
                },
            }
        }
        if matched_at_end {
            let base = s[..open].trim();
            if !base.is_empty() {
                return Some((base, s[open + 1..s.len() - 1].trim()));
            }
        }
    }
    None
}

/// 列表推导解析：elem for vars in iter [if cond]（单层 for）
pub(crate) fn py_list_comp(inner: &str, line: usize) -> Result<Block, String> {
    let for_i = py_find_top_keyword(inner, "for")
        .ok_or_else(|| py_err(line, "列表推导缺少 for"))?;
    let elem = inner[..for_i].trim();
    let rest = inner[for_i + 3..].trim();
    let in_i = py_find_top_keyword(rest, "in")
        .ok_or_else(|| py_err(line, "列表推导缺少 in"))?;
    let vars = rest[..in_i].trim();
    let after = rest[in_i + 2..].trim();
    if vars.is_empty() || !split_args(vars).iter()
        .all(|v| py_is_ident(v.trim())) {
        return Err(py_err(line, &format!("推导变量「{vars}」不合法")));
    }
    if py_find_top_keyword(after, "for").is_some() {
        return Err(py_err(line, "多层列表推导暂不支持，请拆成循环"));
    }
    let (iter, cond) = match py_find_top_keyword(after, "if") {
        Some(i) => (after[..i].trim(), Some(after[i + 2..].trim())),
        None => (after, None),
    };
    let mut b = Block::new("list_comp", "列表推导", [175,82,222], elem);
    b.left_text = vars.to_string();
    b.right_text = iter.to_string();
    b.input = Some(Box::new(py_expr(elem, line)?));
    b.input2 = Some(Box::new(py_expr(iter, line)?));
    if let Some(cond) = cond {
        // 条件可为布尔变量/元素真值：非比较式包一层 bool() 语义
        b.body = Some(Box::new(match py_expr(cond, line)? {
            c if c.is_bool_expr() => c,
            c => {
                let mut w = Block::new("py_convert", "bool",
                                       [255,159,10], "bool");
                w.left_text = cond.to_string();
                w.input = Some(Box::new(c));
                w
            }
        }));
    }
    Ok(b)
}

/// f-string 解析：f"文本{表达式}文本" -> 文本连接链
pub(crate) fn py_fstring(s: &str, line: usize) -> Result<Option<Block>, String> {
    let Some(rest) = s.strip_prefix('f').or_else(|| s.strip_prefix('F'))
    else { return Ok(None) };
    if rest.len() < 2 || !((rest.starts_with('"') && rest.ends_with('"'))
        || (rest.starts_with('\'') && rest.ends_with('\''))) {
        return Ok(None);
    }
    let inner = &rest[1..rest.len() - 1];
    let mut parts: Vec<Block> = Vec::new();
    let mut cur = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => { chars.next(); cur.push('{'); }
            '}' if chars.peek() == Some(&'}') => { chars.next(); cur.push('}'); }
            '{' => {
                if !cur.is_empty() {
                    parts.push(Block::new("text", "文本", [175,82,222], &cur));
                    cur.clear();
                }
                let mut expr = String::new();
                let mut depth = 1i32;
                for c2 in chars.by_ref() {
                    match c2 {
                        '{' => { depth += 1; expr.push(c2); }
                        '}' => { depth -= 1; if depth == 0 { break; } expr.push(c2); }
                        _ => expr.push(c2),
                    }
                }
                if depth != 0 {
                    return Err(py_err(line, "f-string 花括号不配对"));
                }
                // 格式规格 {x:.2f} / {x:>8} / {x!r}
                let (expr, spec) = match py_find_top_char(&expr, ':') {
                    Some(ci) => (expr[..ci].trim()
                        .trim_end_matches("!r").trim_end_matches("!s")
                        .trim_end_matches('=').to_string(),
                        Some(expr[ci + 1..].trim().to_string())),
                    None => (expr.trim().trim_end_matches("!r")
                        .trim_end_matches("!s")
                        .trim_end_matches('=').to_string(), None),
                };
                let inner_b = py_expr(&expr, line)?;
                parts.push(match spec {
                    Some(spec) if !spec.is_empty() => {
                        let mut b = Block::new("py_convert", "format",
                                               [175,82,222], "format");
                        b.left_text = expr.clone();
                        b.right_text = format!("\"{spec}\"");
                        b.input = Some(Box::new(inner_b));
                        b
                    }
                    _ => inner_b,
                });
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(Block::new("text", "文本", [175,82,222], &cur));
    }
    let mut iter = parts.into_iter();
    let mut acc = iter.next().unwrap();
    for part in iter {
        let mut join = Block::new("text_join", "连接", [175,82,222], "");
        join.left_text = acc.expr_text();
        join.right_text = part.expr_text();
        join.input = Some(Box::new(acc));
        join.input2 = Some(Box::new(part));
        acc = join;
    }
    Ok(Some(acc))
}

/// 解析表达式为可嵌入的表达式积木；不支持的写法报错（带行号）
/// Python 内置函数名全表（callable 判定/语句分发共用）
pub(crate) fn is_builtin_name(name: &str) -> bool {
    matches!(name, "abs" | "aiter" | "all" | "anext" | "any" | "ascii"
        | "bin" | "bool" | "breakpoint" | "bytearray" | "bytes"
        | "callable" | "chr" | "classmethod" | "compile" | "complex"
        | "delattr" | "dict" | "dir" | "divmod" | "enumerate" | "eval"
        | "exec" | "filter" | "float" | "format" | "frozenset"
        | "getattr" | "globals" | "hasattr" | "hash" | "help" | "hex"
        | "id" | "input" | "int" | "isinstance" | "issubclass" | "iter"
        | "len" | "list" | "locals" | "map" | "max" | "memoryview"
        | "min" | "next" | "object" | "oct" | "open" | "ord" | "pow"
        | "print" | "property" | "range" | "repr" | "reversed"
        | "round" | "set" | "setattr" | "slice" | "sorted"
        | "staticmethod" | "str" | "sum" | "super" | "tuple" | "type"
        | "vars" | "zip" | "__import__"
        // copy 库常用（deepcopy 报错修复：模块 id/deep_copy 未定义）
        | "deepcopy" | "deep_copy" | "copy")
}

pub(crate) fn py_expr(src: &str, line: usize) -> Result<Block, String> {
    // 元组字面量 (1, 2) / (1,) / ()：外层括号包住整段且内含顶层逗号
    let raw = src.trim();
    if raw.starts_with('(') && raw.ends_with(')') && raw.len() >= 2 {
        let inner = py_strip_parens(&raw[1..raw.len() - 1]);
        let whole = py_strip_parens(raw) != raw
            || inner.trim().is_empty();
        if whole && (inner.trim().is_empty()
            || py_find_top_char(inner, ',').is_some()) {
            for part in split_args(inner) {
                py_expr(&part, line)?;
            }
            return Ok(Block::new("tuple_create", "元组",
                                 [175,82,222], inner.trim()));
        }
    }
    let s = py_strip_parens(src);
    if s.is_empty() { return Err(py_err(line, "表达式为空")); }
    if py_number_value(s).is_some() {
        return Ok(Block::new("math_number", "数字", [48,209,88], s));
    }
    if s.contains("lambda") {
        return Err(py_err(line, "lambda 暂不支持，请改成 def 函数"));
    }
    // 三元表达式 a if cond else b（优先级最低）
    if let Some(i) = py_find_top_keyword(s, "if") {
        if let Some(j) = py_find_top_keyword(&s[i + 2..], "else") {
            let (a, cond, b) = (s[..i].trim(), s[i + 2..i + 2 + j].trim(),
                                 s[i + 2 + j + 4..].trim());
            if !a.is_empty() && !cond.is_empty() && !b.is_empty() {
                let mut blk = Block::new("py_ternary", "三元", [255,159,10], a);
                blk.left_text = cond.to_string();
                blk.right_text = b.to_string();
                blk.input = Some(Box::new(py_expr(a, line)?));
                blk.input2 = Some(Box::new(py_expr(b, line)?));
                blk.body = Some(Box::new(match py_expr(cond, line)? {
                    c if c.is_bool_expr() => c,
                    c => {
                        let mut w = Block::new("py_convert", "bool",
                                               [255,159,10], "bool");
                        w.left_text = cond.to_string();
                        w.input = Some(Box::new(c));
                        w
                    }
                }));
                return Ok(blk);
            }
        }
    }
    // 生成器表达式 (x for x in y)（外层括号已被剥掉）
    if py_find_top_keyword(s, "for").is_some()
        && !s.starts_with('[') {
        return py_list_comp(s, line);
    }
    // 逻辑或/与（优先级最低）
    for (kw, op) in [("or", "或"), ("and", "与")] {
        if let Some(i) = py_find_top_keyword(s, kw) {
            return py_binary("logic_op", "与或", [255,159,10], op,
                             &s[..i], &s[i + kw.len()..], line);
        }
    }
    if let Some(rest) = s.strip_prefix("not ") {
        let mut b = Block::new("logic_not", "非", [255,159,10], "");
        b.left_text = rest.trim().to_string();
        b.input = Some(Box::new(py_expr(rest, line)?));
        return Ok(b);
    }
    // 成员/身份比较 in / not in / is / is not
    for (kw, op) in [("not in", "not in"), ("in", "in"),
                     ("is not", "is not"), ("is", "is")] {
        // 多词关键词逐词定位：先找首词再核对后续
        let first = kw.split(' ').next().unwrap();
        let mut search_from = 0usize;
        while let Some(rel) = py_find_top_keyword(&s[search_from..], first) {
            let i = search_from + rel;
            if s[i..].starts_with(kw) {
                let after = &s[i + kw.len()..];
                if after.is_empty() || after.starts_with(char::is_whitespace) {
                    return py_binary("compare", "比较", [48,209,88], op,
                                     &s[..i], after, line);
                }
            }
            search_from = i + first.len();
            if search_from >= s.len() { break; }
        }
    }
    // 比较（支持链式 a < b < c -> a<b 与 b<c）
    if let Some((i, op)) = py_find_top_op(s,
        &["==", "!=", "<=", ">=", "<", ">"], false) {
        let right = &s[i + op.len()..];
        if let Some((j, op2)) = py_find_top_op(right,
            &["==", "!=", "<=", ">=", "<", ">"], false) {
            let mid = right[..j].trim();
            let left_cmp = py_binary("compare", "比较", [48,209,88], op,
                                     &s[..i], mid, line)?;
            let right_cmp = py_binary("compare", "比较", [48,209,88], op2,
                                      mid, &right[j + op2.len()..], line)?;
            let mut both = Block::new("logic_op", "与或", [255,159,10], "与");
            both.left_text = left_cmp.expr_text();
            both.right_text = right_cmp.expr_text();
            both.input = Some(Box::new(left_cmp));
            both.input2 = Some(Box::new(right_cmp));
            return Ok(both);
        }
        return py_binary("compare", "比较", [48,209,88], op,
                         &s[..i], right, line);
    }
    // 位运算（优先级低于加减、高于比较的近似处理）
    for ops in [&["|"][..], &["^"][..], &["&"][..], &["<<", ">>"][..]] {
        if let Some((i, op)) = py_find_top_op(s, ops, true) {
            return py_binary("math_arith", "运算", [48,209,88], op,
                             &s[..i], &s[i + op.len()..], line);
        }
    }
    // 加减 / 乘除取模整除
    for ops in [&["+", "-"][..], &["//", "*", "/", "%"][..]] {
        if let Some((i, op)) = py_find_top_op(s, ops, true) {
            return py_binary("math_arith", "运算", [48,209,88], op,
                             &s[..i], &s[i + op.len()..], line);
        }
    }
    // 幂运算 **（右结合，优先级最高）
    if let Some((i, op)) = py_find_top_op(s, &["**"], false) {
        return py_binary("math_arith", "运算", [48,209,88], op,
                         &s[..i], &s[i + op.len()..], line);
    }
    // 一元负号
    if let Some(rest) = s.strip_prefix('-') {
        let rest = rest.trim();
        if py_number_value(rest).is_some() {
            return Ok(Block::new("math_number", "数字", [48,209,88], s));
        }
        return py_binary("math_arith", "运算", [48,209,88], "-",
                         "0", rest, line);
    }
    if let Some(rest) = s.strip_prefix('+') {
        return py_expr(rest, line);
    }
    // 字面量
    if py_number_value(s).is_some() {
        return Ok(Block::new("math_number", "数字", [48,209,88], s));
    }
    if s == "True" || s == "False" {
        return Ok(Block::new("logic_bool", "真假", [255,159,10],
                             if s == "True" { "真" } else { "假" }));
    }
    if let Some(b) = py_fstring(s, line)? {
        return Ok(b);
    }
    if let Some(inner) = py_triple_string_content(s) {
        let decoded = inner.replace("\\n", "\n").replace("\\t", "\t")
            .replace("\\r", "\r").replace("\\\\", "\\");
        return Ok(Block::new("text", "文本", [175,82,222], &decoded));
    }
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"'))
        || (s.starts_with('\'') && s.ends_with('\''))) {
        let inner = &s[1..s.len() - 1];
        let decoded = inner.replace("\\n", "\n").replace("\\t", "\t")
            .replace("\\r", "\r").replace("\\\\", "\\")
            .replace("\\\"", "\"").replace("\\'", "'");
        return Ok(Block::new("text", "文本", [175,82,222], &decoded));
    }
    if s.starts_with('[') && s.ends_with(']') {
        let inner = &s[1..s.len() - 1];
        if py_find_top_keyword(inner, "for").is_some() {
            return py_list_comp(inner, line);
        }
        for part in split_args(inner) {
            let part = part.trim().strip_prefix('*')
                .map(|x| x.trim().to_string())
                .unwrap_or_else(|| part.trim().to_string());
            py_expr(&part, line)?; // 元素可为任意表达式/嵌套列表/星号展开
        }
        return Ok(Block::new("list_create", "列表", [175,82,222], inner.trim()));
    }
    // 下标/切片 base[idx]、base[a:b:c]（base 可为变量/调用/列表/文本）
    if let Some((base, inside)) = py_bracket_parts(s) {
        if py_find_top_char(inside, ':').is_some() {
            // 切片界限逐个校验可解析
            for part in inside.split(':') {
                if !part.trim().is_empty() { py_expr(part, line)?; }
            }
            let mut b = Block::new("list_slice", "切片", [175,82,222], inside);
            b.left_text = base.to_string();
            b.input = Some(Box::new(py_expr(base, line)?));
            return Ok(b);
        }
        let mut b = Block::new("list_get", "取项", [175,82,222], "py");
        b.left_text = base.to_string();
        b.right_text = inside.to_string();
        b.input = Some(Box::new(py_expr(base, line)?));
        b.input2 = Some(Box::new(py_expr(inside, line)?));
        return Ok(b);
    }
    if s == "None" {
        return Ok(Block::new("py_none", "None", [175,82,222], ""));
    }
    // 海象运算符 (x := expr)
    if let Some(i) = s.find(":=") {
        let (name, expr) = (s[..i].trim(), s[i + 2..].trim());
        if py_is_ident(name) {
            let mut b = Block::var_block("py_walrus", format!("{name} :="),
                                         [255,55,95], expr, name);
            b.input = Some(Box::new(py_expr(expr, line)?));
            return Ok(b);
        }
    }
    if s.starts_with('{') && s.ends_with('}') {
        let inner = s[1..s.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
        }
        if py_find_top_keyword(inner, "for").is_some() {
            // 字典推导 {k: v for ...} / 集合推导 {x for ...}（按列表）
            let for_i = py_find_top_keyword(inner, "for").unwrap();
            let elem = inner[..for_i].trim();
            if py_find_top_char(elem, ':').is_some() {
                let rest = inner[for_i + 3..].trim();
                let in_i = py_find_top_keyword(rest, "in")
                    .ok_or_else(|| py_err(line, "字典推导缺少 in"))?;
                let vars = rest[..in_i].trim();
                let after = rest[in_i + 2..].trim();
                let (iter, cond) = match py_find_top_keyword(after, "if") {
                    Some(i) => (after[..i].trim(), Some(after[i + 2..].trim())),
                    None => (after, None),
                };
                let colon = py_find_top_char(elem, ':').unwrap();
                py_expr(elem[..colon].trim(), line)?;
                py_expr(elem[colon + 1..].trim(), line)?;
                let mut b = Block::new("dict_comp", "字典推导",
                                       [175,82,222], elem);
                b.left_text = vars.to_string();
                b.right_text = iter.to_string();
                b.input2 = Some(Box::new(py_expr(iter, line)?));
                if let Some(cond) = cond {
                    b.body = Some(Box::new(py_expr(cond, line)?));
                }
                return Ok(b);
            }
            // 集合推导 {x for ...}：列表推导后去重成集合
            let comp = py_list_comp(inner, line)?;
            let mut b = Block::new("py_convert", "set", [175,82,222], "set");
            b.left_text = format!("[{inner}]");
            b.input = Some(Box::new(comp));
            return Ok(b);
        }
        if py_find_top_char(inner, ':').is_some()
            || inner.trim_start().starts_with("**") {
            for part in split_args(inner) {
                if let Some(star) = part.trim().strip_prefix("**") {
                    py_expr(star.trim(), line)?;
                    continue;
                }
                let colon = py_find_top_char(&part, ':')
                    .ok_or_else(|| py_err(line, "字典项缺少冒号"))?;
                py_expr(part[..colon].trim(), line)?;
                py_expr(part[colon + 1..].trim(), line)?;
            }
            return Ok(Block::new("dict_create", "字典", [175,82,222], inner));
        }
        // 集合字面量 {1, 2, 3}：按去重列表处理
        for part in split_args(inner) { py_expr(&part, line)?; }
        let mut b = Block::new("py_convert", "set", [175,82,222], "set");
        b.left_text = format!("[{inner}]");
        b.input = Some(Box::new(py_expr(&format!("[{inner}]"), line)?));
        return Ok(b);
    }
    // 函数调用：仅 len/abs/round
    for (fname, kind, label, colour, value) in [
        ("len", "list_len", "长度", [175,82,222], ""),
        ("abs", "math_func", "数学函数", [48,209,88], "绝对值"),
        ("round", "math_round", "四舍五入", [48,209,88], ""),
    ] {
        if let Some(rest) = s.strip_prefix(fname) {
            let rest = rest.trim_start();
            if rest.starts_with('(') && rest.ends_with(')') {
                let arg = &rest[1..rest.len() - 1];
                if split_args(arg).len() != 1 {
                    return Err(py_err(line, &format!("{fname} 只支持单参数")));
                }
                let mut b = Block::new(kind, label, colour, value);
                b.left_text = arg.trim().to_string();
                b.input = Some(Box::new(py_expr(arg, line)?));
                return Ok(b);
            }
        }
    }
    // range(a,b) 表达式 -> 范围块（右开转含尾）；带步长用 py_range
    if let Some(args) = py_call_args(s, "range") {
        if args.len() == 3 && args[2].trim() != "1" {
            for a in &args { py_expr(a, line)?; }
            return Ok(Block::new("py_range", "范围", [48,209,88],
                                 &args.join(", ")));
        }
        let (start, end) = match args.len() {
            1 => ("0".to_string(), args[0].clone()),
            2 => (args[0].clone(), args[1].clone()),
            3 => (args[0].clone(), args[1].clone()),
            _ => return Err(py_err(line, "range 只支持 1~3 个参数")),
        };
        let mut b = Block::new("range", "范围", [48,209,88], "");
        b.left_text = start.clone();
        b.right_text = format!("{end} - 1");
        b.input = Some(Box::new(py_expr(&start, line)?));
        b.input2 = Some(Box::new(py_binary(
            "math_arith", "运算", [48,209,88], "-", &end, "1", line)?));
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "input") {
        if args.len() > 1 {
            return Err(py_err(line, "input 只支持单参数提示"));
        }
        let prompt = args.first().map(|a| {
            let a = a.trim();
            if a.len() >= 2 && ((a.starts_with('"') && a.ends_with('"'))
                || (a.starts_with('\'') && a.ends_with('\''))) {
                a[1..a.len() - 1].to_string()
            } else { a.to_string() }
        }).unwrap_or_default();
        return Ok(Block::new("input", "输入", [175,82,222], &prompt));
    }
    // map(func, iter) / filter(func, iter)
    for fname in ["map", "filter"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 2 || !py_is_ident(args[0].trim()) {
                return Err(py_err(line, &format!(
                    "{fname} 只支持「{fname}(函数名, 列表)」，lambda 请先改成 def")));
            }
            let mut b = Block::new("py_map", fname, [175,82,222],
                                   args[0].trim());
            b.right_text = args[1].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[1], line)?));
            return Ok(b);
        }
    }
    // round(x, n) 双参数
    if let Some(args) = py_call_args(s, "round") {
        if args.len() == 2 {
            let mut b = Block::new("py_method", "round", [48,209,88], "round2");
            b.left_text = args[0].trim().to_string();
            b.right_text = args[1].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            py_expr(&args[1], line)?;
            return Ok(b);
        }
    }
    if let Some(args) = py_call_args(s, "sqrt") {
        if args.len() == 1 {
            let mut b = Block::new("math_func", "数学函数", [48,209,88], "平方根");
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    // enumerate(iter[, start]) / zip(a, b)
    if let Some(args) = py_call_args(s, "enumerate") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "enumerate 只支持 1~2 个参数"));
        }
        let mut b = Block::new("enumerate", "枚举", [175,82,222],
                               args.get(1).map(|a| a.trim()).unwrap_or(""));
        b.left_text = args[0].trim().to_string();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        if args.len() == 2 { py_expr(&args[1], line)?; }
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "zip") {
        if args.is_empty() {
            return Err(py_err(line, "zip 至少需要 1 个参数"));
        }
        for a in &args { py_expr(a, line)?; }
        return Ok(Block::new("py_zip", "zip", [175,82,222],
                             &args.join(", ")));
    }
    // 类型转换 int/float/str/bool/list/tuple/set（含零参默认值）
    for fname in ["int", "float", "str", "bool", "list", "tuple", "set"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() > 1 {
                return Err(py_err(line, &format!("{fname} 只支持单参数")));
            }
            let arg = if args.is_empty() {
                match fname {
                    "int" => "0", "float" => "0.0", "str" => "\"\"",
                    "bool" => "False", "tuple" => "()", _ => "[]",
                }.to_string()
            } else { args[0].clone() };
            let mut b = Block::new("py_convert", fname, [175,82,222], fname);
            b.left_text = arg.trim().to_string();
            b.input = Some(Box::new(py_expr(&arg, line)?));
            return Ok(b);
        }
    }
    // dict() / dict(a=1) / dict(键值对列表)
    if let Some(args) = py_call_args(s, "dict") {
        if args.is_empty() {
            return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
        }
        if args.iter().all(|a| py_find_assign(a, "=")
            .map(|i| py_is_ident(a[..i].trim())).unwrap_or(false)) {
            let inner = args.iter().map(|a| {
                let i = py_find_assign(a, "=").unwrap();
                format!("\"{}\": {}", a[..i].trim(), a[i + 1..].trim())
            }).collect::<Vec<_>>().join(", ");
            for a in &args {
                let i = py_find_assign(a, "=").unwrap();
                py_expr(a[i + 1..].trim(), line)?;
            }
            return Ok(Block::new("dict_create", "字典", [175,82,222], &inner));
        }
        if args.len() == 1 {
            let mut b = Block::new("py_convert", "dict", [175,82,222], "dict");
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
        return Err(py_err(line, "dict 参数写法暂不支持"));
    }
    // chr/ord/bin/hex/oct/type/repr 单参内置
    for fname in ["chr", "ord", "bin", "hex", "oct", "type", "repr"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{fname} 只支持单参数")));
            }
            let mut b = Block::new("py_convert", fname, [175,82,222], fname);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    // isinstance(x, int) / format(x, ".2f")
    if let Some(args) = py_call_args(s, "isinstance") {
        if args.len() != 2 {
            return Err(py_err(line, "isinstance 需要 2 个参数"));
        }
        let mut b = Block::new("py_convert", "isinstance", [175,82,222],
                               &format!("isinstance:{}", args[1].trim()));
        b.left_text = args[0].trim().to_string();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        return Ok(b);
    }
    if let Some(args) = py_call_args(s, "format") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "format 需要 1~2 个参数"));
        }
        let mut b = Block::new("py_convert", "format", [175,82,222], "format");
        b.left_text = args[0].trim().to_string();
        b.right_text = args.get(1).map(|a| a.trim().to_string())
            .unwrap_or_default();
        b.input = Some(Box::new(py_expr(&args[0], line)?));
        return Ok(b);
    }
    // 内置聚合 sum/min/max/sorted/reversed/any/all
    for fname in ["sum", "min", "max", "sorted", "reversed", "any", "all"] {
        if let Some(args) = py_call_args(s, fname) {
            // sorted(x, reverse=True) / sum(x, start) /
            // sorted/min/max(x, key=函数名) 特殊支持（key 可为
            // str/len 等内置或用户模块，试运行按函数引用调用）
            let mut value = fname.to_string();
            let mut positional: Vec<String> = Vec::new();
            for a in &args {
                let a = a.trim();
                if fname == "sorted" && a.starts_with("reverse=") {
                    if a["reverse=".len()..].trim() == "True" {
                        value.push_str(":rev");
                    }
                } else if matches!(fname, "sorted" | "min" | "max")
                    && a.starts_with("key=") {
                    let key = a["key=".len()..].trim();
                    if !py_is_ident(key) {
                        return Err(py_err(line, &format!(
                            "{fname} key= 只支持函数名（如 key=len）")));
                    }
                    value.push_str(&format!(":key={key}"));
                } else if a.contains('=') && !a.contains("==")
                    && py_find_assign(a, "=")
                        .map(|i| py_is_ident(a[..i].trim()))
                        .unwrap_or(false) {
                    return Err(py_err(line, &format!(
                        "{fname} 关键字参数（如 key=）暂不支持")));
                } else {
                    positional.push(a.to_string());
                }
            }
            let (arg, extra) = if positional.len() == 1 {
                (positional[0].clone(), String::new())
            } else if fname == "sum" && positional.len() == 2 {
                (positional[0].clone(), positional[1].clone())
            } else if matches!(fname, "min" | "max")
                && !positional.is_empty() {
                (format!("[{}]", positional.join(", ")), String::new())
            } else {
                return Err(py_err(line, &format!("{fname} 参数个数不对")));
            };
            let mut b = Block::new("py_builtin", fname, [175,82,222], &value);
            b.left_text = arg.trim().to_string();
            b.right_text = extra;
            b.input = Some(Box::new(py_expr(&arg, line)?));
            return Ok(b);
        }
    }
    // math.xxx / random.randint
    for (call, func) in [("math.sqrt", "平方根"), ("math.floor", "向下取整"),
                         ("math.ceil", "向上取整"), ("math.log10", "常用对数"),
                         ("math.log", "自然对数"), ("math.fabs", "绝对值"),
                         ("math.sin", "正弦"), ("math.cos", "余弦"),
                         ("math.tan", "正切"),
                         // from math import * 后的裸函数名
                         ("sqrt", "平方根"), ("floor", "向下取整"),
                         ("ceil", "向上取整"), ("log10", "常用对数"),
                         ("log", "自然对数"), ("fabs", "绝对值"),
                         ("sin", "正弦"), ("cos", "余弦"), ("tan", "正切")] {
        if let Some(args) = py_call_args(s, call) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{call} 只支持单参数")));
            }
            let mut b = Block::new("math_func", "数学函数", [48,209,88], func);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    for fname in ["random.randint", "randint",
                  "random.uniform", "uniform"] {
        if let Some(args) = py_call_args(s, fname) {
            if args.len() != 2 {
                return Err(py_err(line, &format!("{fname} 需要 2 个参数")));
            }
            return py_binary("random", "随机", [48,209,88], "",
                             &args[0], &args[1], line);
        }
    }
    // math 常量 / json / os / sys / random 常用
    for (name, val) in [("math.pi", "3.141592653589793"),
                        ("math.e", "2.718281828459045"),
                        ("math.tau", "6.283185307179586"),
                        ("pi", "3.141592653589793")] {
        if s == name {
            return Ok(Block::new("math_number", "数字", [48,209,88], val));
        }
    }
    if s == "sys.argv" {
        return Ok(Block::new("list_create", "列表", [175,82,222], ""));
    }
    for (call, kind_val) in [("json.dumps", "json_dumps"),
                             ("json.loads", "json_loads"),
                             ("os.path.exists", "os_exists"),
                             ("random.choice", "random_choice"),
                             ("choice", "random_choice"),
                             ("deque", "list"),
                             ("collections.deque", "list"),
                             ("collections.Counter", "counter"),
                             ("Counter", "counter")] {
        if let Some(args) = py_call_args(s, call) {
            if args.len() != 1 {
                return Err(py_err(line, &format!("{call} 只支持单参数")));
            }
            let mut b = Block::new("py_convert", call, [175,82,222],
                                   kind_val);
            b.left_text = args[0].trim().to_string();
            b.input = Some(Box::new(py_expr(&args[0], line)?));
            return Ok(b);
        }
    }
    if s == "random.random()" || s == "time.time()" {
        let mut b = Block::new("random", "随机", [48,209,88], "");
        b.left_text = "0".into();
        b.right_text = "1".into();
        b.input = Some(Box::new(py_expr("0", line)?));
        b.input2 = Some(Box::new(py_expr("1", line)?));
        return Ok(b);
    }
    if s == "os.listdir()" || s == "os.getcwd()" {
        return Ok(Block::new("py_convert", s, [175,82,222],
                             if s.starts_with("os.listdir") {
                                 "os_listdir"
                             } else { "os_getcwd" }));
    }
    // defaultdict(int) 模拟为空字典；deque 已在上方按 list 处理
    if py_call_args(s, "defaultdict").is_some() {
        return Ok(Block::new("dict_create", "字典", [175,82,222], ""));
    }
    // 通用内置函数 id/deepcopy/getattr/divmod/pow/iter/next/eval/
    // exec/dir/vars/callable/hash/ascii/bytearray/bytes/complex/
    // frozenset/slice/memoryview/issubclass/print 表达式等
    for fname in ["id", "hash", "deepcopy", "deep_copy", "copy",
                  "copy.deepcopy", "copy.copy", "getattr", "hasattr",
                  "setattr", "delattr", "callable", "dir", "vars",
                  "globals", "locals", "divmod", "pow", "ascii",
                  "bytearray", "bytes", "memoryview", "complex",
                  "frozenset", "slice", "iter", "next", "eval", "exec",
                  "compile", "help", "breakpoint", "issubclass",
                  "staticmethod", "classmethod", "property", "print",
                  "object", "__import__", "aiter", "anext"] {
        if let Some(args) = py_call_args(s, fname) {
            for a in &args {
                let a = match py_find_assign(a, "=") {
                    Some(i) if py_is_ident(a[..i].trim()) =>
                        a[i + 1..].trim(),
                    _ => a.trim(),
                };
                // callable/issubclass/staticmethod 的名字参数不求值校验
                if !a.is_empty()
                    && !matches!(fname, "callable" | "issubclass"
                                 | "staticmethod" | "classmethod"
                                 | "property") {
                    py_expr(a, line)?;
                }
            }
            let mut b = Block::new("py_call", fname, [175,82,222],
                                   fname);
            b.left_text = args.join(", ");
            return Ok(b);
        }
    }
    // 常见库模块调用模拟：np.array(x)/plt.figure()/datetime.now() 等
    // 试运行返回首参（无参返回 None），生成代码原样保留调用
    if s.ends_with(')') {
        if let Some(open) = s.find('(') {
            let call = s[..open].trim();
            let root = call.split('.').next().unwrap_or("");
            if call.contains('.')
                && (py_is_common_module(root)
                    || matches!(root, "np" | "pd" | "plt" | "date"
                                | "datetime" | "turtle" | "screen"))
                && call.split('.').all(py_is_ident) {
                let args = py_call_args(s, call).unwrap_or_default();
                for a in &args {
                    let a = match py_find_assign(a, "=") {
                        Some(i) if py_is_ident(a[..i].trim()) =>
                            a[i + 1..].trim(),
                        _ => a.trim(),
                    };
                    if !a.is_empty() { py_expr(a, line)?; }
                }
                let mut b = Block::new("py_convert", call, [175,82,222],
                                       &format!("sim:{call}"));
                b.left_text = args.join(", ");
                if let Some(first) = args.first() {
                    let first = match py_find_assign(first, "=") {
                        Some(i) if py_is_ident(first[..i].trim()) =>
                            first[i + 1..].trim(),
                        _ => first.trim(),
                    };
                    if !first.is_empty() {
                        b.input = Some(Box::new(py_expr(first, line)?));
                    }
                }
                return Ok(b);
            }
        }
    }
    // 方法调用 base.method(args)：列表/文本/字典常见方法，支持链式
    if s.ends_with(')') {
        // 找最后一个顶层点，使其后是完整 method(args)
        let mut dots = Vec::new();
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in s.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    '.' if depth == 0 => dots.push(i),
                    _ => {}
                },
            }
        }
        for dot in dots.into_iter().rev() {
            let (base, rest) = (s[..dot].trim(), s[dot + 1..].trim());
            if base.is_empty() || py_number_value(base).is_some() { continue; }
            let Some(open) = rest.find('(') else { continue };
            let method = rest[..open].trim();
            if !py_is_ident(method) { continue; }
            if let Some(args) = py_call_args(rest, method) {
                for a in &args {
                    let a = match py_find_assign(a, "=") {
                        Some(i) if py_is_ident(a[..i].trim()) =>
                            a[i + 1..].trim(),
                        _ => a.trim(),
                    };
                    py_expr(a, line)?;
                }
                let mut b = Block::new("py_method", method,
                                       [175,82,222], method);
                b.left_text = base.to_string();
                b.right_text = args.join(", ");
                b.input = Some(Box::new(py_expr(base, line)?));
                return Ok(b);
            }
        }
    }
    // 属性读取 base.attr（self.x/obj.name/a.b.c/items[0].x）
    if !s.ends_with(')') {
        if let Some(dot) = s.rfind('.') {
            let (base, attr) = (s[..dot].trim(), s[dot + 1..].trim());
            if py_is_ident(attr) && !base.is_empty()
                && py_number_value(base).is_none()
                && !matches!(base, "math" | "random" | "os" | "sys"
                             | "time" | "json") {
                if let Ok(base_block) = py_expr(base, line) {
                    let mut b = Block::new("attr_get", attr,
                                           [255,55,95], attr);
                    b.left_text = base.to_string();
                    b.input = Some(Box::new(base_block));
                    return Ok(b);
                }
            }
        }
    }
    // open(path[, mode]) 文件（试运行虚拟文件）
    if let Some(args) = py_call_args(s, "open") {
        if args.is_empty() || args.len() > 2 {
            return Err(py_err(line, "open 需要文件名和可选模式"));
        }
        for a in &args { py_expr(a, line)?; }
        return Ok(Block::new("py_open", "打开文件", [175,82,222],
                             &args.join(", ")));
    }
    // 普通函数调用 -> 模块调用表达式（未定义时试运行真报错）
    if s.ends_with(')') {
        if let Some(open) = s.find('(') {
            let fname = s[..open].trim();
            if py_is_ident(fname) {
                if let Some(args) = py_call_args(s, fname) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        py_expr(a, line)?;
                    }
                    let mut b = Block::var_block(
                        "module_call_expr", format!("调用 {fname}"),
                        [0,168,150], "", fname);
                    b.left_text = args.join(", ");
                    if args.len() == 1
                        && py_find_assign(&args[0], "=").is_none() {
                        b.input = Some(Box::new(py_expr(&args[0], line)?));
                    }
                    return Ok(b);
                }
            }
        }
    }
    if py_is_ident(s) {
        return Ok(Block::var_block("var_get", format!("变量 {s}"),
                                   [255,55,95], "", s));
    }
    Err(py_err(line, &format!("表达式「{s}」暂不支持")))
}

/// 给语句块参数槽填表达式（文本 + 嵌入表达式块，试运行真求值）
pub(crate) fn py_set_param(block: &mut Block, expr: &str, line: usize)
    -> Result<(), String> {
    // list_set 的 value 存下标/键、list_method 的 value 存方法名，
    // 不能被参数文本覆盖（否则 d['self']=d 把 d 当键、
    // copy.extend(生成器) 方法名丢失）；参数只进 input 槽
    if !matches!(block.kind.as_str(), "list_set" | "list_method") {
        block.value = expr.trim().to_string();
    }
    block.input = Some(Box::new(py_expr(expr, line)?));
    Ok(())
}

pub(crate) fn py_chain(blocks: Vec<Block>) -> Option<Block> {
    let mut iter = blocks.into_iter().rev();
    let mut chain: Option<Block> = None;
    for mut b in iter.by_ref() {
        // b 本身可能是链（交换/多赋值脱糖）：把后续链接到其尾部，不覆盖
        let mut tail = &mut b;
        while tail.next.is_some() {
            tail = tail.next.as_mut().unwrap();
        }
        tail.next = chain.map(Box::new);
        chain = Some(b);
    }
    chain
}

/// 解析缩进块体：消费 indent 大于 parent 的行，返回积木链
pub(crate) fn py_parse_body(lines: &[PyLine], idx: &mut usize, parent_indent: usize,
                 vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let Some(first) = lines.get(*idx) else {
        return Err("代码块为空：冒号下一行需要缩进的语句".into());
    };
    if first.indent <= parent_indent {
        return Err(py_err(first.no, "代码块为空：冒号下一行需要缩进"));
    }
    let indent = first.indent;
    let mut blocks = Vec::new();
    while *idx < lines.len() && lines[*idx].indent == indent {
        if let Some(b) = py_parse_stmt(lines, idx, vars, modules)? {
            blocks.push(b);
        }
    }
    if *idx < lines.len() && lines[*idx].indent > indent {
        return Err(py_err(lines[*idx].no, "缩进不一致"));
    }
    Ok(py_chain(blocks))
}

/// 单个目标构造赋值块：变量/下标/切片/嵌套下标（脱糖临时变量）
pub(crate) fn py_make_assign(target: &str, rhs: &str, no: usize,
                  vars: &mut Vec<String>) -> Result<Block, String> {
    let target = target.trim()
        .trim_matches(|c| c == '(' || c == ')').trim();
    if py_is_ident(target) {
        if !vars.contains(&target.to_string()) {
            vars.push(target.to_string());
        }
        let mut b = Block::var_block("var_set", format!("设 {target} 为"),
                                     [255,55,95], "", target);
        py_set_param(&mut b, rhs, no)?;
        return Ok(b);
    }
    // 属性赋值 obj.x / self.x / a.b.c / items[0].x
    if let Some(dot) = target.rfind('.') {
        let (base, attr) = (target[..dot].trim(),
                            target[dot + 1..].trim());
        if py_is_ident(attr) && !base.is_empty()
            && py_number_value(base).is_none() {
            // base 须是合法表达式（变量/属性链/下标链）
            py_expr(base, no)?;
            let root = base.split(|c| c == '.' || c == '[')
                .next().unwrap_or("").trim();
            if py_is_ident(root) && !vars.contains(&root.to_string()) {
                vars.push(root.to_string());
            }
            let mut b = Block::var_block("attr_set",
                format!("设 {base}.{attr} 为"), [255,55,95], "", attr);
            b.left_text = base.to_string();
            py_set_param(&mut b, rhs, no)?;
            return Ok(b);
        }
    }
    if let Some((base, inside)) = py_bracket_parts(target) {
        if py_find_top_char(inside, ':').is_some() {
            for part in inside.split(':') {
                if !part.trim().is_empty() { py_expr(part, no)?; }
            }
        } else {
            py_expr(inside, no)?;
        }
        if py_is_ident(base) {
            if !vars.contains(&base.to_string()) {
                vars.push(base.to_string());
            }
            let mut b = Block::new("list_set", "下标赋值",
                                   [175,82,222], inside);
            b.left_text = base.to_string();
            py_set_param(&mut b, rhs, no)?;
            return Ok(b);
        }
        // 嵌套下标 arr[i][j] = v：临时变量取出内层、改完写回
        if py_bracket_parts(base).is_some() {
            let tmp = "__nested".to_string();
            if !vars.contains(&tmp) { vars.push(tmp.clone()); }
            let mut get = Block::var_block("var_set",
                format!("设 {tmp} 为"), [255,55,95], "", &tmp);
            py_set_param(&mut get, base, no)?;
            let set_inner = py_make_assign(
                &format!("{tmp}[{inside}]"), rhs, no, vars)?;
            let write_back = py_make_assign(base, &tmp, no, vars)?;
            return Ok(py_chain(vec![get, set_inner, write_back])
                .unwrap());
        }
    }
    Err(py_err(no, &format!(
        "赋值目标「{target}」暂不支持（支持变量/属性/列表[下标]/列表[切片]/解包）")))
}

/// 三引号字符串整体判定："""...""" / '''...'''（可带 r 前缀，
/// 内容可跨行）。整段恰为一个三引号字符串才返回内容，
/// """a""" + "b" 这类拼接不算文档字符串语句。
pub(crate) fn py_triple_string_content(t: &str) -> Option<String> {
    let t = t.trim();
    let body = t.strip_prefix('r').or_else(|| t.strip_prefix('R'))
        .unwrap_or(t);
    for delim in ["\"\"\"", "'''"] {
        if body.len() >= 6 && body.starts_with(delim)
            && body.ends_with(delim) {
            let inner = &body[3..body.len() - 3];
            if !inner.contains(delim) {
                return Some(inner.to_string());
            }
            return None;
        }
    }
    None
}

/// 行内未闭合三引号的定界符：行首（文档字符串）或 =/括号/逗号后
/// （赋值/参数里的多行字符串）出现三引号且本行无闭合时返回。
/// 单引号字符串里含三引号这类不触发，避免误吞后续行。
pub(crate) fn py_unclosed_triple(text: &str) -> Option<&'static str> {
    for delim in ["\"\"\"", "'''"] {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(delim) {
            let i = from + rel;
            let before = text[..i].trim_end();
            let head_ok = before.is_empty()
                || matches!(before, "r" | "R" | "f" | "F")
                || before.ends_with(['=', '(', '[', '{', ',', ':'])
                || before.ends_with("return");
            if head_ok {
                return if text[i + 3..].contains(delim) {
                    None
                } else {
                    Some(delim)
                };
            }
            from = i + 3;
        }
    }
    None
}

/// 常见库根模块：标准库 + 学生/机器人常用第三方与 MicroPython 库。
/// import 这些库无操作转注释积木（生成代码原样保留 import 行），
/// 常用调用在试运行时模拟；未知库仍报行号拒绝，不假装支持。
pub(crate) const PY_COMMON_MODULES: &[&str] = &[
    "math", "time", "random", "os", "sys", "json", "re", "collections",
    "datetime", "itertools", "functools", "heapq", "bisect", "string",
    "statistics", "typing", "pathlib", "io", "copy", "operator", "array",
    "queue", "threading", "calendar", "decimal", "fractions", "hashlib",
    "base64", "urllib", "csv", "sqlite3", "tkinter", "turtle", "pygame",
    "numpy", "pandas", "matplotlib", "requests", "cv2", "PIL", "sklearn",
    "scipy", "sympy", "flask", "serial", "machine", "utime", "urandom",
    "micropython", "esp32", "network", "bluetooth", "robot",
];

pub(crate) fn py_is_common_module(root: &str) -> bool {
    PY_COMMON_MODULES.contains(&root)
}

/// import 语句判定：import a, b.c as d / from a.b import x, y as z / *
/// 根模块在常见库名单内才算支持，返回 true。
pub(crate) fn py_is_supported_import(t: &str) -> bool {
    let valid_path = |p: &str| {
        !p.is_empty() && p.split('.').all(py_is_ident)
    };
    let valid_item = |item: &str| {
        let item = item.trim().trim_matches(|c| c == '(' || c == ')');
        match item.split_once(" as ") {
            Some((path, alias)) => valid_path(path.trim())
                && py_is_ident(alias.trim()),
            None => item == "*" || valid_path(item),
        }
    };
    if let Some(rest) = t.strip_prefix("import ") {
        return rest.split(',').all(|item| {
            let item = item.trim();
            let path = item.split_once(" as ")
                .map(|(p, _)| p.trim()).unwrap_or(item);
            valid_item(item)
                && py_is_common_module(path.split('.').next().unwrap_or(""))
        });
    }
    if let Some(rest) = t.strip_prefix("from ") {
        if let Some((module, names)) = rest.split_once(" import ") {
            let module = module.trim();
            return valid_path(module)
                && py_is_common_module(
                    module.split('.').next().unwrap_or(""))
                && names.split(',').all(valid_item);
        }
    }
    false
}

pub(crate) fn py_parse_stmt(lines: &[PyLine], idx: &mut usize,
                 vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let line = &lines[*idx];
    let (no, indent, text) = (line.no, line.indent, line.text.clone());
    let t = text.trim();
    *idx += 1;
    if t == "pass" { return Ok(None); }
    if t == "break" {
        return Ok(Some(Block::new("break", "跳出循环", [94,92,230], "")));
    }
    if t == "continue" {
        return Ok(Some(Block::new("continue", "继续", [94,92,230], "")));
    }
    if let Some(comment) = t.strip_prefix('#') {
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  comment.trim())));
    }
    // 文档字符串语句（模块/函数开头三引号，单行或多行）：
    // 转注释积木，内容压成一行，试运行不输出、生成代码为 # 注释
    if let Some(doc) = py_triple_string_content(t) {
        let flat = doc.lines().map(|l| l.trim())
            .filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  &flat)));
    }
    if t.starts_with('@') {
        return Ok(Some(Block::new("comment", "注释", [255,159,10],
                                  &format!("装饰器 {t}（已忽略）"))));
    }
    // 常见库 import 无操作：转注释积木，生成代码原样保留 import 行；
    // 库的常用调用在试运行时模拟（math/random/json 等真算，
    // 图形/硬件类调用无操作或返回首参）
    if py_is_supported_import(t)
        || t.starts_with("global ") || t.starts_with("nonlocal ") {
        return Ok(Some(Block::new("comment", "注释", [255,159,10], t)));
    }
    for kw in ["import ", "from ", "yield",
               "async ", "await "] {
        if t.starts_with(kw) {
            return Err(py_err(no, &format!("「{}」暂不支持",
                kw.trim())));
        }
    }
    if t == "try:" {
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut except_body: Option<Block> = None;
        let mut else_body: Option<Block> = None;
        let mut finally_body: Option<Block> = None;
        let mut exc = String::new();
        let mut exc_var = String::new();
        // 额外 except 子句以代码文本保存在 right_text（生成时原样输出；
        // 试运行按第一个 except 处理，不区分异常类型）
        let mut extra_except = String::new();
        loop {
            let Some(next) = lines.get(*idx) else { break };
            if next.indent != indent { break; }
            let nt = next.text.trim().to_string();
            if nt.starts_with("except") && nt.ends_with(':') {
                let spec = nt["except".len()..nt.len() - 1].trim().to_string();
                let (ty, var) = match spec.split_once(" as ") {
                    Some((ty, var)) => (ty.trim().to_string(),
                                        var.trim().to_string()),
                    None => (spec.clone(), String::new()),
                };
                if !var.is_empty() && !vars.contains(&var) {
                    vars.push(var.clone());
                }
                *idx += 1;
                let clause_body =
                    py_parse_body(lines, idx, indent, vars, modules)?;
                if except_body.is_none() && extra_except.is_empty() {
                    exc = ty;
                    exc_var = var;
                    except_body = clause_body;
                } else {
                    let head = if var.is_empty() {
                        format!("except {ty}:")
                    } else {
                        format!("except {ty} as {var}:")
                    };
                    extra_except += &format!("{head}\n{}",
                        clause_body.as_ref()
                            .map(|b| b.code(1))
                            .unwrap_or_else(|| "  pass\n".into()));
                }
            } else if nt == "finally:" {
                *idx += 1;
                finally_body = py_parse_body(lines, idx, indent, vars, modules)?;
            } else if nt == "else:" {
                *idx += 1;
                else_body = py_parse_body(lines, idx, indent, vars, modules)?;
            } else { break; }
        }
        if except_body.is_none() && finally_body.is_none() {
            return Err(py_err(no, "try 后面需要 except 或 finally"));
        }
        let mut b = Block::new("py_try", "尝试", [255,159,10], &exc);
        b.left_text = exc_var;
        b.right_text = extra_except;
        b.body = body.map(Box::new);
        b.body2 = except_body.map(Box::new);
        b.input = finally_body.map(Box::new);
        b.input2 = else_body.map(Box::new);
        return Ok(Some(b));
    }
    if t.starts_with("except") || t == "finally:" {
        return Err(py_err(no, "except/finally 必须跟在 try 代码块之后"));
    }
    if let Some(rest) = t.strip_prefix("assert ") {
        let parts = split_args(rest);
        let cond = parts.first().cloned().unwrap_or_default();
        let mut b = Block::new("py_assert", "断言", [255,159,10], "");
        if parts.len() > 1 {
            b.right_text = parts[1].trim().to_string();
            py_expr(&parts[1], no)?;
        }
        py_set_param(&mut b, &cond, no)?;
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("del ") {
        let mut b = Block::new("py_del", "删除", [255,159,10], "");
        b.left_text = rest.trim().to_string();
        return Ok(Some(b));
    }
    if t == "raise" || t.starts_with("raise ") {
        let msg = t["raise".len()..].trim();
        let (ty, inner) = if msg.is_empty() {
            ("Exception".to_string(), "\"重新抛出\"".to_string())
        } else if let Some(open) = msg.find('(') {
            let name = msg[..open].trim();
            if py_is_ident(name) && msg.ends_with(')') {
                (name.to_string(),
                 msg[open + 1..msg.len() - 1].trim().to_string())
            } else {
                ("Exception".to_string(), msg.to_string())
            }
        } else if py_is_ident(msg) {
            (msg.to_string(), "\"\"".to_string())
        } else {
            ("Exception".to_string(), msg.to_string())
        };
        let mut b = Block::new("py_raise", "抛出错误", [255,159,10], "");
        b.left_text = ty;
        py_set_param(&mut b, if inner.is_empty() { "\"\"" } else { &inner },
                     no)?;
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("with ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "with 行末需要冒号"))?.trim();
        let (expr, var) = match head.rsplit_once(" as ") {
            Some((e, v)) => (e.trim(), v.trim()),
            None => (head, ""),
        };
        if !var.is_empty() && !py_is_ident(var) {
            return Err(py_err(no, &format!("with 变量「{var}」不合法")));
        }
        if !var.is_empty() && !vars.contains(&var.to_string()) {
            vars.push(var.to_string());
        }
        let open_b = py_expr(expr, no)?;
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut b = Block::new("py_with", "打开文件", [175,82,222], head);
        b.left_text = var.to_string();
        b.input = Some(Box::new(open_b));
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    // if / elif / else（elif/else 由 if 分支内部消费，单独出现报错）
    if t.starts_with("elif ") || t == "else:" || t.starts_with("else ") {
        return Err(py_err(no, "elif/else 必须跟在 if 代码块之后"));
    }
    if let Some(rest) = t.strip_prefix("if ") {
        let cond = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "if 行末需要冒号"))?.trim();
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // 收集 elif/else 链
        let mut else_body: Option<Block> = None;
        let mut has_else = false;
        loop {
            let Some(next) = lines.get(*idx) else { break };
            if next.indent != indent { break; }
            let nt = next.text.trim().to_string();
            if let Some(erest) = nt.strip_prefix("elif ") {
                let econd = erest.strip_suffix(':')
                    .ok_or_else(|| py_err(next.no, "elif 行末需要冒号"))?
                    .trim().to_string();
                let eno = next.no;
                *idx += 1;
                let ebody = py_parse_body(lines, idx, indent, vars, modules)?;
                let mut elif = Block::new("elif", "否则如果", [255,159,10], "");
                py_set_param(&mut elif, &econd, eno)?;
                elif.body = ebody.map(Box::new);
                // 后续 elif/else 挂到本 elif 的否则腔（递归收集在下方完成）
                let tail = py_parse_else_tail(lines, idx, indent, vars, modules)?;
                if tail.is_some() { elif.body2 = tail.map(Box::new); }
                else_body = Some(elif);
                has_else = true;
                break;
            } else if nt == "else:" {
                *idx += 1;
                else_body = py_parse_body(lines, idx, indent, vars, modules)?;
                has_else = true;
                break;
            } else { break; }
        }
        let mut b = Block::new(if has_else { "if_else" } else { "if" },
                               if has_else { "如果否则" } else { "如果" },
                               [255,159,10], "");
        py_set_param(&mut b, cond, no)?;
        b.body = body.map(Box::new);
        b.body2 = else_body.map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("while ") {
        let cond = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "while 行末需要冒号"))?.trim();
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // 积木 while 语义为「重复执行直到」，条件取非
        let mut b = Block::new("while", "重复执行直到", [94,92,230], "");
        b.value = format!("not ({cond})");
        let mut not_b = Block::new("logic_not", "非", [255,159,10], "");
        not_b.left_text = cond.to_string();
        not_b.input = Some(Box::new(py_expr(cond, no)?));
        b.input = Some(Box::new(not_b));
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("for ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "for 行末需要冒号"))?.trim();
        let in_i = py_find_top_keyword(head, "in")
            .ok_or_else(|| py_err(no, "for 需要「变量 in 对象」写法"))?;
        let (var, iterable) = (head[..in_i].trim(),
                               head[in_i + 2..].trim());
        let var = var.trim_matches(|c| c == '(' || c == ')').trim();
        let loop_vars = split_args(var);
        if loop_vars.is_empty()
            || !loop_vars.iter().all(|v| py_is_ident(v.trim())) {
            return Err(py_err(no, &format!("循环变量「{var}」不合法")));
        }
        for v in &loop_vars {
            if !vars.contains(&v.trim().to_string()) {
                vars.push(v.trim().to_string());
            }
        }
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        // for _ in range(n) -> 重复执行【n】次
        if var == "_" {
            if let Some(args) = py_call_args(iterable, "range") {
                if args.len() == 1 {
                    let mut b = Block::new("repeat", "重复执行",
                                           [94,92,230], "");
                    py_set_param(&mut b, &args[0], no)?;
                    b.body = body.map(Box::new);
                    return Ok(Some(b));
                }
            }
        }
        let mut b = Block::new("for_each", "遍历", [94,92,230], "");
        b.left_text = var.to_string();
        if let Some(args) = py_call_args(iterable, "range") {
            // range(a,b) 右开 -> 范围块 a 到 b-1（含）；步长仅支持 1
            if args.len() == 3 && args[2].trim() != "1" {
                // 带步长（含负步长倒序）：走 py_range 表达式
                py_set_param(&mut b, iterable, no)?;
                b.body = body.map(Box::new);
                return Ok(Some(b));
            }
            let (start, end) = match args.len() {
                1 => ("0".to_string(), args[0].clone()),
                2 => (args[0].clone(), args[1].clone()),
                3 => (args[0].clone(), args[1].clone()),
                _ => return Err(py_err(no, "range 只支持 1~3 个参数")),
            };
            let mut range_b = Block::new("range", "范围", [48,209,88], "");
            range_b.left_text = start.clone();
            range_b.right_text = format!("{end} - 1");
            range_b.input = Some(Box::new(py_expr(&start, no)?));
            range_b.input2 = Some(Box::new(py_binary(
                "math_arith", "运算", [48,209,88], "-", &end, "1", no)?));
            b.value = iterable.to_string();
            b.input = Some(Box::new(range_b));
        } else {
            py_set_param(&mut b, iterable, no)?;
        }
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    // class 类名[(基类)]: 类体含方法 def/类属性/文档字符串/pass
    if let Some(rest) = t.strip_prefix("class ") {
        let head = rest.strip_suffix(':')
            .ok_or_else(|| py_err(no, "class 行末需要冒号"))?.trim();
        let (name, bases) = match head.find('(') {
            Some(open) => {
                if !head.ends_with(')') {
                    return Err(py_err(no, "class 基类括号不完整"));
                }
                (head[..open].trim(),
                 head[open + 1..head.len() - 1].trim())
            }
            None => (head, ""),
        };
        if !py_is_ident(name) {
            return Err(py_err(no, &format!("类名「{name}」不合法")));
        }
        for base in split_args(bases) {
            let base = base.trim();
            if base.starts_with("metaclass=") {
                return Err(py_err(no, "class metaclass 暂不支持"));
            }
            if !base.split('.').all(py_is_ident) {
                return Err(py_err(no,
                    &format!("基类「{base}」不合法")));
            }
        }
        if !modules.contains(&name.to_string()) {
            modules.push(name.to_string());
        }
        // 类体逐条解析：def 转 method_def（left_text=类名），
        // 其余（类属性赋值/注释/pass/嵌套类）原样保留
        let Some(first) = lines.get(*idx) else {
            return Err(py_err(no, "class 类体为空"));
        };
        if first.indent <= indent {
            return Err(py_err(first.no, "class 类体需要缩进"));
        }
        let body_indent = first.indent;
        let mut blocks = Vec::new();
        while *idx < lines.len() && lines[*idx].indent == body_indent {
            if let Some(mut b) =
                py_parse_stmt(lines, idx, vars, modules)? {
                // 方法链头可能是装饰器注释链，逐个转换链上 def
                let mut cur = Some(&mut b);
                while let Some(block) = cur {
                    if block.kind == "module_def" {
                        block.kind = "method_def".into();
                        block.label = format!("方法 {}", block.var());
                        block.left_text = name.to_string();
                        let mname = format!("{name}.{}", block.var());
                        if !modules.contains(&mname) {
                            modules.push(mname);
                        }
                    }
                    cur = block.next.as_deref_mut();
                }
                blocks.push(b);
            }
        }
        if *idx < lines.len() && lines[*idx].indent > body_indent {
            return Err(py_err(lines[*idx].no, "缩进不一致"));
        }
        let mut b = Block::var_block("class_def",
            format!("类 {name}"), [94,92,230], bases, name);
        b.body = py_chain(blocks).map(Box::new);
        return Ok(Some(b));
    }
    if let Some(rest) = t.strip_prefix("def ") {
        // 行末冒号已在预处理自动补；此处再兜底容忍缺冒号/中文冒号
        let head = rest.strip_suffix(':')
            .or_else(|| rest.strip_suffix('：'))
            .unwrap_or(rest).trim();
        let open = head.find('(')
            .ok_or_else(|| py_err(no, "def 需要括号参数"))?;
        // 返回类型标注 def f(x) -> int: 去掉标注
        let head_owned: String = if head.ends_with(')') {
            head.to_string()
        } else {
            match head.rfind("->") {
                Some(arrow) => head[..arrow].trim().to_string(),
                None => return Err(py_err(no, "def 参数括号不完整")),
            }
        };
        if !head_owned.ends_with(')') {
            return Err(py_err(no, "def 参数括号不完整"));
        }
        let head = head_owned.as_str();
        let name = head[..open].trim();
        let params = head[open + 1..head.len() - 1].trim();
        if !py_is_ident(name) {
            return Err(py_err(no, &format!("函数名「{name}」不合法")));
        }
        for p in split_args(params) {
            let p = p.trim();
            if p.starts_with('*') {
                return Err(py_err(no, "def *args/**kwargs 暂不支持"));
            }
            // 支持默认值与类型标注：name=1 / name: int = 1
            let name_part = p.split('=').next().unwrap_or(p)
                .split(':').next().unwrap_or(p).trim();
            if !py_is_ident(name_part) {
                return Err(py_err(no, &format!("def 参数「{p}」不合法")));
            }
            if let Some((_, default)) = p.split_once('=') {
                py_expr(default.trim(), no)?;
            }
            if !vars.contains(&name_part.to_string()) {
                vars.push(name_part.to_string());
            }
        }
        if !modules.contains(&name.to_string()) {
            modules.push(name.to_string());
        }
        let body = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut b = Block::var_block("module_def", format!("定义 {name}"),
                                     [0,168,150], params, name);
        b.body = body.map(Box::new);
        return Ok(Some(b));
    }
    if t == "return" || t.starts_with("return ") {
        let expr = t["return".len()..].trim();
        let mut b = Block::new("return", "返回", [255,159,10], "");
        if expr.is_empty() {
            b.value = "0".into();
            b.input = Some(Box::new(py_expr("0", no)?));
        } else if split_args(expr).len() > 1 {
            // return a, b -> 返回列表（解包赋值可接）
            py_set_param(&mut b, &format!("({expr})"), no)?;
        } else {
            py_set_param(&mut b, expr, no)?;
        }
        return Ok(Some(b));
    }
    if let Some(args) = py_call_args(t, "print") {
        // 多参数 print(a, b) 以空格连接；支持 sep=，end= 仅接受换行
        let mut sep = " ".to_string();
        let mut positional: Vec<String> = Vec::new();
        for a in &args {
            let a = a.trim();
            if let Some(v) = a.strip_prefix("sep=") {
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                sep = v.to_string();
            } else if let Some(v) = a.strip_prefix("end=") {
                let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                if v != "\\n" && !v.is_empty() {
                    return Err(py_err(no, "print end= 非换行暂不支持"));
                }
            } else {
                positional.push(a.to_string());
            }
        }
        let mut b = Block::new("text_print", "输出", [255,159,10], "");
        if positional.is_empty() {
            b.value = "\"\"".into();
            b.input = Some(Box::new(py_expr("\"\"", no)?));
        } else if positional.len() == 1 {
            py_set_param(&mut b, &positional[0], no)?;
        } else {
            let mut acc = py_expr(&positional[0], no)?;
            for part in &positional[1..] {
                if !sep.is_empty() {
                    let mut j = Block::new("text_join", "连接",
                                           [175,82,222], "");
                    j.left_text = acc.expr_text();
                    j.right_text = sep.clone();
                    j.input = Some(Box::new(acc));
                    j.input2 = Some(Box::new(Block::new(
                        "text", "文本", [175,82,222], &sep)));
                    acc = j;
                }
                let mut j = Block::new("text_join", "连接", [175,82,222], "");
                j.left_text = acc.expr_text();
                j.right_text = part.clone();
                j.input = Some(Box::new(acc));
                j.input2 = Some(Box::new(py_expr(part, no)?));
                acc = j;
            }
            b.value = positional.join(", ");
            b.input = Some(Box::new(acc));
        }
        return Ok(Some(b));
    }
    for (fname, factor) in [("time.sleep_ms", None), ("sleep_ms", None),
                            ("utime.sleep_ms", None),
                            ("time.sleep", Some(1000)),
                            ("utime.sleep", Some(1000)),
                            ("sleep", Some(1000))] {
        if let Some(args) = py_call_args(t, fname) {
            if args.len() != 1 {
                return Err(py_err(no, &format!("{fname} 只支持单参数")));
            }
            let mut b = Block::new("time_wait", "等待", [255,159,10], "");
            match factor {
                None => py_set_param(&mut b, &args[0], no)?,
                Some(f) => {
                    b.value = format!("{} * {f}", args[0]);
                    b.input = Some(Box::new(py_binary(
                        "math_arith", "运算", [48,209,88], "*",
                        &args[0], &f.to_string(), no)?));
                }
            }
            return Ok(Some(b));
        }
    }
    // 常见库调用语句无操作模拟：random.seed()/plt.show()/
    // turtle.forward(100)/pygame.init() 等转注释积木
    if t.ends_with(')') {
        if let Some(open) = t.find('(') {
            let call = t[..open].trim();
            let root = call.split('.').next().unwrap_or("");
            if call.contains('.')
                && (py_is_common_module(root)
                    || matches!(root, "np" | "pd" | "plt" | "screen"))
                && call.split('.').all(py_is_ident) {
                if let Some(args) = py_call_args(t, call) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        if !a.is_empty() { py_expr(a, no)?; }
                    }
                    return Ok(Some(Block::new(
                        "comment", "注释", [255,159,10],
                        &format!("{t}（模拟）"))));
                }
            }
        }
    }
    // 普通函数调用语句 -> 模块调用（未定义时试运行真报错）
    if t.ends_with(')') && !t.contains('.') {
        if let Some(open) = t.find('(') {
            let fname = t[..open].trim();
            if py_is_ident(fname) {
                if let Some(args) = py_call_args(t, fname) {
                    for a in &args {
                        let a = match py_find_assign(a, "=") {
                            Some(i) if py_is_ident(a[..i].trim()) =>
                                a[i + 1..].trim(),
                            _ => a.trim(),
                        };
                        py_expr(a, no)?;
                    }
                    if is_builtin_name(fname) {
                        return Ok(Some(py_expr(t, no)?));
                    }
                    let mut b = Block::var_block(
                        "module_call", format!("调用 {fname}"),
                        [0,168,150], &args.join(", "), fname);
                    if args.len() == 1
                        && py_find_assign(&args[0], "=").is_none() {
                        b.input = Some(Box::new(py_expr(&args[0], no)?));
                    }
                    return Ok(Some(b));
                }
            }
        }
    }
    // 方法调用语句 base.方法(args)：base 可为变量/self.x/a[0]/
    // obj.child/super()，append 各种形式（元组/嵌套参数）都在这里
    if t.ends_with(')') && py_find_assign(t, "=").is_none() {
        // 找最后一个顶层点，其后是完整 方法(args)
        let mut dots = Vec::new();
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in t.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    '.' if depth == 0 => dots.push(i),
                    _ => {}
                },
            }
        }
        for dot in dots.into_iter().rev() {
            let (base, rest) = (t[..dot].trim(), t[dot + 1..].trim());
            if base.is_empty() || py_number_value(base).is_some() {
                continue;
            }
            let Some(open) = rest.find('(') else { continue };
            let method = rest[..open].trim();
            if !py_is_ident(method) { continue; }
            let Some(args) = py_call_args(rest, method) else {
                continue;
            };
            // base 须合法表达式（super() 特殊放行）
            if base != "super()" && py_expr(base, no).is_err() {
                continue;
            }
            for a in &args {
                let a = match py_find_assign(a, "=") {
                    Some(i) if py_is_ident(a[..i].trim()) =>
                        a[i + 1..].trim(),
                    _ => a.trim(),
                };
                if !a.is_empty() { py_expr(a, no)?; }
            }
            let root = base.split(|c| c == '.' || c == '[' || c == '(')
                .next().unwrap_or("").trim();
            if py_is_ident(root) && root != "super"
                && !vars.contains(&root.to_string()) {
                vars.push(root.to_string());
            }
            if matches!(format!("{base}.{method}").as_str(),
                        "copy.deepcopy" | "copy.copy") {
                return Ok(Some(py_expr(t, no)?));
            }
            if method == "append" {
                if args.len() != 1 {
                    return Err(py_err(no,
                        "append 只支持单参数（元组请写 append((x, y))）"));
                }
                let mut b = Block::new("list_append", "向",
                                       [175,82,222], "");
                b.left_text = base.to_string();
                py_set_param(&mut b, &args[0], no)?;
                return Ok(Some(b));
            }
            if matches!(method, "sort" | "reverse" | "clear" | "pop"
                | "extend" | "remove" | "insert" | "update" | "add"
                | "discard" | "write" | "writelines" | "close"
                | "setdefault" | "intersection_update"
                | "difference_update" | "symmetric_difference_update") {
                let mut b = Block::new("list_method", method,
                                       [175,82,222], method);
                b.left_text = base.to_string();
                if !args.is_empty() {
                    if matches!(method, "insert" | "setdefault")
                        && args.len() == 2 {
                        b.right_text = args[0].trim().to_string();
                        py_set_param(&mut b, &args[1], no)?;
                    } else if method == "sort" && args.len() == 1
                        && args[0].trim().starts_with("reverse=") {
                        b.right_text = args[0].trim().to_string();
                    } else if args.len() == 1 {
                        if py_find_assign(&args[0], "=")
                            .map(|i| py_is_ident(args[0][..i].trim()))
                            .unwrap_or(false) {
                            return Err(py_err(no, &format!(
                                ".{method}() 关键字参数暂不支持")));
                        }
                        py_set_param(&mut b, &args[0], no)?;
                    } else {
                        return Err(py_err(no, &format!(
                            ".{method}() 参数个数不对")));
                    }
                }
                return Ok(Some(b));
            }
            // 普通对象方法调用语句
            let mut b = Block::var_block("method_call",
                format!("{base}.{method}"), [0,168,150],
                &args.join(", "), method);
            b.left_text = base.to_string();
            return Ok(Some(b));
        }
    }
    // 列表方法语句 name.sort()/reverse()/extend(x)/remove(x)/pop()/clear()
    for method in ["sort", "reverse", "clear", "pop", "extend", "remove",
                   "insert", "update", "add", "discard", "write",
                   "writelines", "close", "setdefault",
                   "intersection_update", "difference_update",
                   "symmetric_difference_update"] {
        if let Some(dot) = t.find(&format!(".{method}(")) {
            if t.ends_with(')') {
                let name = t[..dot].trim();
                let arg = t[dot + method.len() + 2..t.len() - 1].trim();
                if py_is_ident(name) {
                    if arg.contains('=') && !arg.contains("==")
                        && !(method == "sort"
                             && arg.trim().starts_with("reverse=")) {
                        return Err(py_err(no, &format!(
                            ".{method}() 关键字参数暂不支持")));
                    }
                    let mut b = Block::new("list_method", method,
                                           [175,82,222], method);
                    b.left_text = name.to_string();
                    if !arg.is_empty() {
                        let parts = split_args(arg);
                        if method == "insert" && parts.len() == 2 {
                            // insert(下标, 值)：下标存 right_text
                            py_expr(&parts[0], no)?;
                            b.right_text = parts[0].trim().to_string();
                            py_set_param(&mut b, &parts[1], no)?;
                        } else if method == "setdefault"
                            && parts.len() == 2 {
                            py_expr(&parts[0], no)?;
                            b.right_text = parts[0].trim().to_string();
                            py_set_param(&mut b, &parts[1], no)?;
                        } else if parts.len() != 1 {
                            return Err(py_err(no, &format!(
                                ".{method}() 参数个数不对")));
                        } else if method == "sort"
                            && arg.trim().starts_with("reverse=") {
                            b.right_text = arg.trim().to_string();
                        } else {
                            py_set_param(&mut b, arg, no)?;
                        }
                    }
                    return Ok(Some(b));
                }
            }
        }
    }
    // 列表添加 name.append(expr)
    if let Some(dot) = t.find(".append(") {
        if t.ends_with(')') {
            let name = t[..dot].trim();
            let arg = &t[dot + ".append(".len()..t.len() - 1];
            if py_is_ident(name) && split_args(arg).len() == 1 {
                let mut b = Block::new("list_append", "向", [175,82,222], "");
                b.left_text = name.to_string();
                py_set_param(&mut b, arg, no)?;
                return Ok(Some(b));
            }
        }
        return Err(py_err(no, "append 只支持「列表.append(单参数)」"));
    }
    // lambda 赋值 f = lambda x: x * 2 -> 模块定义
    if let Some(i) = py_find_assign(t, "=") {
        let (target, expr) = (t[..i].trim(), t[i + 1..].trim());
        if py_is_ident(target) {
            if let Some(rest) = expr.strip_prefix("lambda") {
                let rest = rest.trim();
                if let Some(colon) = py_find_top_char(rest, ':') {
                    let params = rest[..colon].trim();
                    let body_expr = rest[colon + 1..].trim();
                    for prm in split_args(params) {
                        if !py_is_ident(prm.trim()) {
                            return Err(py_err(no, "lambda 参数不合法"));
                        }
                        if !vars.contains(&prm.trim().to_string()) {
                            vars.push(prm.trim().to_string());
                        }
                    }
                    if !modules.contains(&target.to_string()) {
                        modules.push(target.to_string());
                    }
                    let mut ret = Block::new("return", "返回",
                                             [255,159,10], "");
                    py_set_param(&mut ret, body_expr, no)?;
                    let mut b = Block::var_block(
                        "module_def", format!("定义 {target}"),
                        [0,168,150], params, target);
                    b.body = Some(Box::new(ret));
                    return Ok(Some(b));
                }
            }
        }
    }
    // 赋值：普通/下标/切片/解包交换/链式/复合赋值
    for (op, aug) in [("**=", Some("**")), ("//=", Some("//")),
                      ("<<=", Some("<<")), (">>=", Some(">>")),
                      ("+=", Some("+")), ("-=", Some("-")),
                      ("*=", Some("*")), ("/=", Some("/")),
                      ("%=", Some("%")), ("|=", Some("|")),
                      ("&=", Some("&")), ("^=", Some("^")),
                      ("=", None)] {
        if let Some(i) = py_find_assign(t, op) {
            let (target, expr) = (t[..i].trim(), t[i + op.len()..].trim());
            if expr.is_empty() {
                return Err(py_err(no, "赋值右侧为空"));
            }
            let make_assign = |target: &str, rhs: &str,
                               vars: &mut Vec<String>|
                -> Result<Block, String> {
                py_make_assign(target, rhs, no, vars)
            };
            if let Some(aug_op) = aug {
                // 复合赋值脱糖：target = target op expr
                let rhs = format!("({target}) {aug_op} ({expr})");
                return Ok(Some(make_assign(target, &rhs, vars)?));
            }
            // 链式赋值 a = b = expr（右侧再找顶层 =）
            if let Some(j) = py_find_assign(expr, "=") {
                let (target2, expr2) = (expr[..j].trim(), expr[j + 1..].trim());
                if py_is_ident(target2)
                    || py_bracket_parts(target2).is_some() {
                    let first = make_assign(target, expr2, vars)?;
                    let second = make_assign(target2, expr2, vars)?;
                    return Ok(py_chain(vec![first, second]));
                }
            }
            let targets = split_args(target);
            if targets.len() > 1 {
                // 解包/交换：arr[j], arr[j+1] = arr[j+1], arr[j]
                // 先把右侧逐个存临时变量，再逐个赋值（交换不丢值）
                let values = split_args(expr);
                if values.len() == targets.len() {
                    let mut blocks = Vec::new();
                    for (k, v) in values.iter().enumerate() {
                        let tmp = format!("__swap{k}");
                        if !vars.contains(&tmp) { vars.push(tmp.clone()); }
                        let mut b = Block::var_block(
                            "var_set", format!("设 {tmp} 为"),
                            [255,55,95], "", &tmp);
                        py_set_param(&mut b, v, no)?;
                        blocks.push(b);
                    }
                    for (k, tg) in targets.iter().enumerate() {
                        blocks.push(make_assign(
                            tg, &format!("__swap{k}"), vars)?);
                    }
                    return Ok(py_chain(blocks));
                }
                // a, b = func() / a, b = [1, 2]：解包块
                if targets.iter().all(|tg|
                    py_is_ident(tg.trim().trim_start_matches('*'))) {
                    for tg in &targets {
                        let tg = tg.trim().trim_start_matches('*');
                        if !vars.contains(&tg.to_string()) {
                            vars.push(tg.to_string());
                        }
                    }
                    let mut b = Block::new("py_unpack", "解包",
                                           [255,55,95], "");
                    b.left_text = targets.join(", ");
                    py_set_param(&mut b, expr, no)?;
                    return Ok(Some(b));
                }
                return Err(py_err(no,
                    "解包赋值左右个数不一致或目标不支持"));
            }
            // 元组右侧 x = 1, 2 -> 列表
            let rhs = if split_args(expr).len() > 1 {
                format!("({expr})")
            } else { expr.to_string() };
            return Ok(Some(make_assign(target, &rhs, vars)?));
        }
    }
    Err(py_err(no, &format!("语句「{t}」暂不支持")))
}

/// elif 之后的 else/elif 尾巴（挂在 elif 的否则腔）
pub(crate) fn py_parse_else_tail(lines: &[PyLine], idx: &mut usize, indent: usize,
                      vars: &mut Vec<String>, modules: &mut Vec<String>)
    -> Result<Option<Block>, String> {
    let Some(next) = lines.get(*idx) else { return Ok(None) };
    if next.indent != indent { return Ok(None); }
    let nt = next.text.trim().to_string();
    if let Some(erest) = nt.strip_prefix("elif ") {
        let econd = erest.strip_suffix(':')
            .ok_or_else(|| py_err(next.no, "elif 行末需要冒号"))?
            .trim().to_string();
        let eno = next.no;
        *idx += 1;
        let ebody = py_parse_body(lines, idx, indent, vars, modules)?;
        let mut elif = Block::new("elif", "否则如果", [255,159,10], "");
        py_set_param(&mut elif, &econd, eno)?;
        elif.body = ebody.map(Box::new);
        elif.body2 = py_parse_else_tail(lines, idx, indent, vars, modules)?
            .map(Box::new);
        Ok(Some(elif))
    } else if nt == "else:" {
        *idx += 1;
        py_parse_body(lines, idx, indent, vars, modules)
    } else {
        Ok(None)
    }
}

/// 整行是否为 fname(...) 调用，返回参数列表
pub(crate) fn py_call_args(t: &str, fname: &str) -> Option<Vec<String>> {
    let rest = t.strip_prefix(fname)?.trim_start();
    if rest.starts_with('(') && rest.ends_with(')') {
        let inner = &rest[1..rest.len() - 1];
        // 确认右括号与左括号配对到行尾（避免 print(1) + 2 误判）
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in rest.char_indices() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth == 0 && i != rest.len() - 1 {
                            return None;
                        }
                    }
                    _ => {}
                },
            }
        }
        Some(split_args(inner))
    } else {
        None
    }
}

/// 找顶层赋值运算符（= 不与 == 混淆）
pub(crate) fn py_find_assign(t: &str, op: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in t.char_indices() {
        match quote {
            Some(q) => if c == q { quote = None; },
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if depth == 0 && t[i..].starts_with(op) => {
                    if op == "=" && (t[i..].starts_with("==")
                        || t[..i].ends_with(|c| matches!(c,
                            '<' | '>' | '!' | '+' | '-' | '*' | '/' | '%'))) {
                        continue;
                    }
                    return Some(i);
                }
                _ => {}
            },
        }
    }
    None
}

/// 缩进容错归一：tab/空格混用、2/4/8 空格混用、兄弟行宽度不一、
/// 整段粘贴带统一前导缩进时，按相对层级把原始宽度映射为 level*4，
/// 不再报「缩进不一致」。判定：上一行是复合语句头（冒号结尾）时
/// 更深的缩进是新层级；否则更深/略浅都按同层兄弟行收纳（记别名）；
/// 退格到已知宽度精确对齐，退到两层之间按最近层吸附。
/// else/elif/except/finally 强制对齐到上一层；注释行不参与层级判定。
pub(crate) fn py_normalize_indents(lines: &mut [PyLine]) {
    if lines.is_empty() { return; }
    let min_indent = lines.iter().map(|l| l.indent).min().unwrap_or(0);
    if min_indent > 0 {
        for l in lines.iter_mut() { l.indent -= min_indent; }
    }
    // 每层已见过的原始宽度别名（同层不同写法都收进来）
    let mut stack: Vec<Vec<usize>> = Vec::new();
    let mut prev_opens = false;
    let mut prev_level = 0usize;
    for line in lines.iter_mut() {
        let w = line.indent;
        let text = line.text.trim_start();
        if text.starts_with('#') {
            line.indent = if prev_opens {
                stack.len() * 4
            } else {
                prev_level * 4
            };
            continue;
        }
        let else_like = ["else:", "else :", "elif ", "except",
                         "finally:", "finally :"]
            .iter().any(|kw| text.starts_with(kw));
        let level = if stack.is_empty() {
            stack.push(vec![w]);
            0
        } else if else_like && stack.len() > 1 {
            // else 等与对应 if/try 同层：退一层（宽度写错也对齐）
            stack.truncate(stack.len() - 1);
            let lv = stack.len() - 1;
            if !stack[lv].contains(&w) { stack[lv].push(w); }
            lv
        } else if prev_opens {
            // 复合语句头下一行必是块体：无条件新层级，
            // 即使宽度与浅层别名撞上或比头还窄（风格混用）
            stack.push(vec![w]);
            stack.len() - 1
        } else if let Some(lv) = (0..stack.len()).rev()
            .find(|&lv| stack[lv].contains(&w)) {
            // 精确命中已知层级宽度：退格/同层
            stack.truncate(lv + 1);
            lv
        } else if w > *stack.last().unwrap().iter().min().unwrap() {
            // 简单语句后更深：同层兄弟的另一种写法
            let lv = stack.len() - 1;
            stack[lv].push(w);
            lv
        } else {
            // 退到两层之间：吸附到最近的已知层级（等距取深层，
            // 兄弟行写窄比退格写宽更常见），并记别名
            let mut best = 0usize;
            let mut best_dist = usize::MAX;
            for (lv, aliases) in stack.iter().enumerate() {
                for &a in aliases {
                    let d = a.abs_diff(w);
                    if d <= best_dist {
                        best_dist = d;
                        best = lv;
                    }
                }
            }
            stack.truncate(best + 1);
            if !stack[best].contains(&w) { stack[best].push(w); }
            best
        };
        line.indent = level * 4;
        prev_level = level;
        prev_opens = text.ends_with(':')
            && ["if ", "elif ", "for ", "while ", "def ", "class ",
                "else", "try", "except", "finally", "with "]
                .iter().any(|kw| text.starts_with(kw));
    }
}

/// 代码反向生成入口：整段解析成功才返回积木链 + 新变量/模块名，
/// 任一行不支持则报错（全有或全无，不生成半截链）
pub(crate) fn parse_python_to_blocks(code: &str)
    -> Result<(Block, Vec<String>, Vec<String>), String> {
    // 预处理：括号续行/反斜杠续行合并、去行尾注释、
    // 单行复合语句展开（if x: print(x)）、分号拆行
    let mut logical: Vec<(usize, usize, String)> = Vec::new();
    let mut pending: Option<(usize, usize, String)> = None;
    // 多行三引号（文档字符串/多行文本）：整段原样累积，
    // 内容里的 #/分号/空行都不当代码处理，闭合后作为一条逻辑行
    let mut triple_pending: Option<(usize, usize, String, &'static str)> =
        None;
    for (i, raw) in code.lines().enumerate() {
        // 行首 tab 按 4 列制表位展开，与 4 空格风格对齐；
        // 字符串内部的 tab 不动
        let mut expanded = String::with_capacity(raw.len());
        let mut col = 0usize;
        let mut chars = raw.chars().peekable();
        while matches!(chars.peek(), Some(' ') | Some('\t')) {
            match chars.next() {
                Some('\t') => {
                    let n = 4 - col % 4;
                    expanded.push_str(&" ".repeat(n));
                    col += n;
                }
                _ => { expanded.push(' '); col += 1; }
            }
        }
        expanded.push_str(&chars.collect::<String>());
        if let Some((no, ind, mut acc, delim)) = triple_pending.take() {
            acc.push('\n');
            acc.push_str(expanded.trim_end());
            if expanded.contains(delim) {
                logical.push((no, ind, acc.trim().to_string()));
            } else {
                triple_pending = Some((no, ind, acc, delim));
            }
            continue;
        }
        let trimmed = expanded.trim();
        if pending.is_none() && trimmed.is_empty() { continue; }
        let indent = expanded.len() - expanded.trim_start().len();
        // 去行尾注释（引号外 #，整行注释保留）
        let mut text = trimmed.to_string();
        if !text.starts_with('#') {
            if let Some(hash) = py_find_top_char(&text, '#') {
                text = text[..hash].trim_end().to_string();
            }
        }
        if text.is_empty() && pending.is_none() { continue; }
        if pending.is_none() {
            if let Some(delim) = py_unclosed_triple(&text) {
                triple_pending = Some((i + 1, indent, text, delim));
                continue;
            }
        }
        let (no, ind, acc) = match pending.take() {
            Some((no, ind, acc)) => (no, ind, format!("{acc} {text}")),
            None => (i + 1, indent, text),
        };
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for c in acc.chars() {
            match quote {
                Some(q) => if c == q { quote = None; },
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth -= 1,
                    _ => {}
                },
            }
        }
        if depth > 0 || acc.ends_with('\\') {
            pending = Some((no, ind,
                            acc.trim_end_matches('\\').trim_end().to_string()));
        } else {
            logical.push((no, ind, acc));
        }
    }
    if let Some((no, _, _, _)) = triple_pending {
        return Err(py_err(no, "三引号字符串未闭合"));
    }
    if let Some((no, ind, acc)) = pending {
        logical.push((no, ind, acc));
    }
    let mut lines: Vec<PyLine> = Vec::new();
    for (no, indent, text) in logical {
        // 文档字符串整段直达，不做复合语句展开/分号拆行
        // （内容里可能有分号、冒号、撇号）
        if py_triple_string_content(&text).is_some() {
            lines.push(PyLine { no, indent, text });
            continue;
        }
        // 单行复合语句：if/for/while/def/else/try/except/finally 头: 语句
        let mut expanded_lines = vec![(indent, text.clone())];
        for kw in ["if ", "elif ", "for ", "while ", "def ", "class ",
                   "else:",
                   "try:", "except", "finally:"] {
            if text.starts_with(kw) {
                if let Some(colon) = py_find_top_char(&text, ':') {
                    let rest = text[colon + 1..].trim();
                    if !rest.is_empty() {
                        expanded_lines = vec![
                            (indent, text[..=colon].to_string()),
                            (indent + 4, rest.to_string()),
                        ];
                    }
                }
                break;
            }
        }
        for (ind, text) in expanded_lines {
            // 分号拆行（顶层）
            let mut rest = text.as_str();
            loop {
                match py_find_top_char(rest, ';') {
                    Some(semi) => {
                        let part = rest[..semi].trim();
                        if !part.is_empty() {
                            lines.push(PyLine { no, indent: ind,
                                                text: part.to_string() });
                        }
                        rest = rest[semi + 1..].trim();
                    }
                    None => {
                        if !rest.is_empty() {
                            lines.push(PyLine { no, indent: ind,
                                                text: rest.to_string() });
                        }
                        break;
                    }
                }
            }
        }
    }
    if lines.is_empty() {
        return Err("代码为空：粘贴 Python 代码后再生成".into());
    }
    // def 冒号容错：行末漏写冒号（或误写中文冒号）时自动补，
    // 须在缩进归一前补，否则下一行块体不被认作新层级。
    // 参数里的冒号（类型标注/字典默认值/lambda）不在行末，不受影响；
    // 文档字符串内容不处理。
    for line in lines.iter_mut() {
        let text = line.text.trim().to_string();
        if text.starts_with("def ")
            && py_triple_string_content(&text).is_none() {
            if let Some(head) = text.strip_suffix('：') {
                line.text = format!("{}:", head.trim_end());
            } else if !text.ends_with(':') {
                line.text = format!("{text}:");
            }
        }
    }
    py_normalize_indents(&mut lines);
    if lines[0].indent != 0 {
        return Err(py_err(lines[0].no, "第一行不能缩进"));
    }
    let mut vars: Vec<String> = Vec::new();
    let mut modules: Vec<String> = Vec::new();
    let mut idx = 0usize;
    let mut blocks = Vec::new();
    while idx < lines.len() {
        if lines[idx].indent != 0 {
            return Err(py_err(lines[idx].no, "缩进不一致"));
        }
        if let Some(b) = py_parse_stmt(&lines, &mut idx, &mut vars, &mut modules)? {
            blocks.push(b);
        }
    }
    match py_chain(blocks) {
        Some(chain) => Ok((chain, vars, modules)),
        None => Err("没有可生成的语句（只有 pass/空行）".into()),
    }
}

/// AI 生成代码：从回复提取 Python（容忍 ```python 围栏与围栏外说明文字）
pub(crate) fn extract_python_code(text: &str) -> String {
    let t = text.trim();
    if let Some(start) = t.find("```") {
        let rest = &t[start + 3..];
        let rest = rest.strip_prefix("python")
            .or_else(|| rest.strip_prefix("py"))
            .unwrap_or(rest);
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        if let Some(end) = rest.find("```") {
            return rest[..end].trim().to_string();
        }
        return rest.trim().to_string();
    }
    t.to_string()
}

impl App {
    /// 代码反向解析并生成积木：模块面板页签与右侧快速面板共用。
    /// 成功返回 true（调用方关闭所在面板看画布）；失败报行号留面板改。
    pub(crate) fn apply_code_reverse(&mut self) -> bool {
        match parse_python_to_blocks(&self.code_reverse_input.clone()) {
            Ok((mut chain, new_vars, new_modules)) => {
                self.snapshot();
                let slot = self.canvas.len();
                chain.x = 80.0 + (slot % 4) as f32 * 48.0;
                chain.y = 80.0 + (slot % 3) as f32 * 40.0;
                for v in &new_vars {
                    if !self.variables.contains(v) {
                        self.variables.push(v.clone());
                    }
                }
                for m in &new_modules {
                    if !self.modules.contains(m) {
                        self.modules.push(m.clone());
                    }
                }
                let has_hat = self.canvas.iter().any(|b| b.is_hat());
                self.canvas.push(chain);
                self.selected = Some(self.canvas.len() - 1);
                self.code_reverse_msg = format!(
                    "已生成积木链（新变量 {} 个、新模块 {} 个）{}",
                    new_vars.len(), new_modules.len(),
                    if has_hat {
                        "；画布已有程序开始帽子，试运行只跑帽子链，请把新链拼到帽子下方"
                    } else { "" });
                self.output.push(self.code_reverse_msg.clone().into());
                true
            }
            Err(e) => {
                self.code_reverse_msg = format!("错误：{e}");
                self.output.push(self.code_reverse_msg.clone().into());
                false
            }
        }
    }
}
