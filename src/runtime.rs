//! 试运行：Value 语义、表达式求值、语句执行（真执行、真报错）。

use crate::*;

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Value { Num(f64), Bool(bool), Str(String), List(Vec<Value>),
             Tuple(Vec<Value>), Set(Vec<Value>),
             Dict(Vec<(Value, Value)>), None,
             // 类实例：类名 + 实例属性（self.x 赋值写入这里）
             Object(String, Vec<(String, Value)>) }

/// 试运行控制流信号：break/continue 穿透嵌套传到最近循环，
/// return 穿透循环/条件传回模块调用处
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Flow { Normal, Break, Continue, Return(Value), Error }

/// 试运行全局步数预算计数（trial_run 开始时清零）
pub(crate) static RUN_STEPS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// 试运行交互输入：试运行在后台线程真执行，遇到 input 积木暂停，
/// 把提示和已产生输出发给界面弹窗，用户填写后回传继续执行
/// （循环里多次 input 就逐个弹窗）。取消回传 None，试运行报错停止。
pub(crate) enum TrialEvent {
    Input { prompt: String, output: Vec<String> },
    Done(Vec<String>),
}
thread_local! {
    pub(crate) static TRIAL_IO: std::cell::RefCell<Option<(
        std::sync::mpsc::Sender<TrialEvent>,
        std::sync::mpsc::Receiver<Option<String>>)>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) fn fmt_num(v: Option<f64>) -> String {
    match v {
        Some(n) if n.fract() == 0.0 => format!("{}", n as i64),
        Some(n) => format!("{n}"),
        None => "空值".into(),
    }
}

pub(crate) fn parse_val(s: &str, vars: &HashMap<String, Value>) -> Option<f64> {
    if let Some(v) = py_number_value(s) { return Some(v); }
    vars.get(s.trim()).and_then(|v| v.as_num())
}

/// Python 真值：0/空文本/空列表/False 为假
/// 变量别名归一：b = a 后 b 的身份键归到 a（var_set 时记录 __alias_b）
pub(crate) fn canonical_var(name: &str, vars: &HashMap<String, Value>) -> String {
    let mut cur = name.to_string();
    for _ in 0..20 {
        match vars.get(&format!("__alias_{cur}")) {
            Some(Value::Str(next)) if next != &cur => cur = next.clone(),
            _ => break,
        }
    }
    cur
}

pub(crate) fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0,
        Value::Str(t) => !t.is_empty(),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            !items.is_empty(),
        Value::Dict(pairs) => !pairs.is_empty(),
        Value::Object(_, _) => true,
        Value::None => false,
    }
}

/// 可迭代值展开：列表原样、文本拆字符
pub(crate) fn py_iter_items(v: Value) -> Result<Vec<Value>, String> {
    match v {
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            Ok(items),
        Value::Str(t) => Ok(t.chars()
            .map(|c| Value::Str(c.to_string())).collect()),
        Value::Dict(pairs) => Ok(pairs.into_iter().map(|(k, _)| k).collect()),
        _ => Err("空值：对象不可迭代（不是列表/文本）".into()),
    }
}

/// dict.update 参数展开：字典本身或键值对可迭代
/// （生成器 (k, v) for ... 求值为元组列表）
pub(crate) fn py_dict_pairs(v: &Value) -> Option<Vec<(Value, Value)>> {
    match v {
        Value::Dict(pairs) => Some(pairs.clone()),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Value::List(kv) | Value::Tuple(kv)
                        if kv.len() == 2 => {
                        out.push((kv[0].clone(), kv[1].clone()));
                    }
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// 解包赋值：names 与值个数须一致（单名直接赋值）
pub(crate) fn py_unpack_into(names: &[String], v: Value,
                  vars: &mut HashMap<String, Value>) -> Result<(), String> {
    if names.len() == 1 {
        vars.insert(names[0].clone(), v);
        return Ok(());
    }
    let items = py_iter_items(v)?;
    if let Some(star) = names.iter().position(|n| n.trim().starts_with('*')) {
        let tail = names.len() - star - 1;
        if items.len() < star + tail {
            return Err("解包个数不对：值太少".into());
        }
        for (i, n) in names.iter().enumerate() {
            let n = n.trim().trim_start_matches('*');
            if i < star {
                vars.insert(n.to_string(), items[i].clone());
            } else if i == star {
                vars.insert(n.to_string(), Value::List(
                    items[star..items.len() - tail].to_vec()));
            } else {
                vars.insert(n.to_string(),
                            items[items.len() - (names.len() - i)].clone());
            }
        }
        return Ok(());
    }
    if items.len() != names.len() {
        return Err(format!("解包个数不对：{} 个变量、{} 个值",
                           names.len(), items.len()));
    }
    for (n, it) in names.iter().zip(items) {
        vars.insert(n.clone(), it);
    }
    Ok(())
}

/// 切片规格 "a:b:c" 求值（空缺为 None）
pub(crate) fn py_slice_spec(spec: &str, vars: &mut HashMap<String, Value>,
                 out: &mut Vec<String>, modules: &HashMap<String, Block>,
                 depth: usize)
    -> Result<(Option<i64>, Option<i64>, i64), String> {
    let parts: Vec<&str> = spec.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(format!("切片「{spec}」写法不对"));
    }
    let mut nums: Vec<Option<i64>> = Vec::new();
    for part in &parts {
        let part = part.trim();
        if part.is_empty() { nums.push(None); }
        else {
            nums.push(Some(py_expr(part, 0)?
                .eval_expr(vars, out, modules, depth)?
                .as_num().ok_or("空值：切片下标不是数值")? as i64));
        }
    }
    let step = nums.get(2).copied().flatten().unwrap_or(1);
    if step == 0 { return Err("切片步长不能为 0".into()); }
    Ok((nums[0], nums[1], step))
}

/// Python 切片下标序列（负下标/越界钳制/负步长）
pub(crate) fn py_slice_indices(len: usize, start: Option<i64>, stop: Option<i64>,
                    step: i64) -> Vec<usize> {
    let len = len as i64;
    let norm = |v: i64| if v < 0 { (v + len).max(if step > 0 { 0 } else { -1 }) }
                         else { v.min(if step > 0 { len } else { len - 1 }) };
    let mut i = match start {
        Some(v) => norm(v),
        None => if step > 0 { 0 } else { len - 1 },
    };
    let end = match stop {
        Some(v) => norm(v),
        None => if step > 0 { len } else { -1 },
    };
    let mut idx = Vec::new();
    while (step > 0 && i < end) || (step < 0 && i > end) {
        if i >= 0 && i < len { idx.push(i as usize); }
        i += step;
    }
    idx
}

pub(crate) fn py_slice_value(base: Value, start: Option<i64>, stop: Option<i64>,
                  step: i64) -> Result<Value, String> {
    match base {
        Value::List(items) => Ok(Value::List(
            py_slice_indices(items.len(), start, stop, step)
                .into_iter().map(|i| items[i].clone()).collect())),
        Value::Tuple(items) => Ok(Value::Tuple(
            py_slice_indices(items.len(), start, stop, step)
                .into_iter().map(|i| items[i].clone()).collect())),
        Value::Str(t) => {
            let chars: Vec<char> = t.chars().collect();
            Ok(Value::Str(py_slice_indices(chars.len(), start, stop, step)
                .into_iter().map(|i| chars[i]).collect()))
        }
        _ => Err("空值：切片对象不是列表或文本".into()),
    }
}

/// Python format 规格子集：[[fill]align][sign][0][width][,.prec][f/e/g/%/d/s/x/o/b]
pub(crate) fn py_format_value(v: &Value, spec: &str) -> Result<String, String> {
    let spec = spec.trim();
    if spec.is_empty() { return Ok(v.display()); }
    let chars: Vec<char> = spec.chars().collect();
    let mut i = 0usize;
    let (mut fill, mut align) = (' ', None::<char>);
    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^' | '=') {
        fill = chars[0]; align = Some(chars[1]); i = 2;
    } else if !chars.is_empty() && matches!(chars[0], '<' | '>' | '^' | '=') {
        align = Some(chars[0]); i = 1;
    }
    let mut sign = "";
    if i < chars.len() && matches!(chars[i], '+' | '-' | ' ') {
        if chars[i] == '+' { sign = "+"; }
        i += 1;
    }
    let mut zero = false;
    if i < chars.len() && chars[i] == '0' { zero = true; i += 1; }
    let mut width = String::new();
    while i < chars.len() && chars[i].is_ascii_digit() {
        width.push(chars[i]); i += 1;
    }
    let width: usize = width.parse().unwrap_or(0);
    if i < chars.len() && chars[i] == ',' { i += 1; }
    let mut prec: Option<usize> = None;
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        let mut p = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            p.push(chars[i]); i += 1;
        }
        prec = p.parse().ok();
    }
    let ty = if i < chars.len() { chars[i] } else { ' ' };
    let num = v.as_num();
    let mut body = match ty {
        'f' | 'F' => format!("{:.*}", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")?),
        'e' | 'E' => format!("{:.*e}", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")?),
        '%' => format!("{:.*}%", prec.unwrap_or(6),
            num.ok_or("格式化对象不是数值")? * 100.0),
        'd' | 'i' => format!("{}", num.ok_or("格式化对象不是数值")? as i64),
        'x' => format!("{:x}", num.ok_or("格式化对象不是数值")? as i64),
        'X' => format!("{:X}", num.ok_or("格式化对象不是数值")? as i64),
        'o' => format!("{:o}", num.ok_or("格式化对象不是数值")? as i64),
        'b' => format!("{:b}", num.ok_or("格式化对象不是数值")? as i64),
        's' => {
            let t = v.display();
            match prec {
                Some(p) => t.chars().take(p).collect(),
                None => t,
            }
        }
        'g' | 'G' | ' ' => match (num, prec) {
            (Some(n), Some(p)) => {
                let t = format!("{:.*}", p, n);
                t.trim_end_matches('0').trim_end_matches('.').to_string()
            }
            _ => v.display(),
        },
        _ => return Err(format!("format 规格「{spec}」暂不支持")),
    };
    if !sign.is_empty() && !body.starts_with('-') && num.is_some() {
        body = format!("{sign}{body}");
    }
    if body.chars().count() >= width { return Ok(body); }
    let pad = width - body.chars().count();
    let align = align.unwrap_or(if num.is_some() { '>' } else { '<' });
    Ok(match align {
        '<' => format!("{body}{}", fill.to_string().repeat(pad)),
        '^' => format!("{}{body}{}",
            fill.to_string().repeat(pad / 2),
            fill.to_string().repeat(pad - pad / 2)),
        '=' if zero || fill == '0' => {
            if let Some(rest) = body.strip_prefix('-') {
                format!("-{}{rest}", "0".repeat(pad))
            } else { format!("{}{body}", "0".repeat(pad)) }
        }
        _ if zero && num.is_some() => {
            if let Some(rest) = body.strip_prefix('-') {
                format!("-{}{rest}", "0".repeat(pad))
            } else { format!("{}{body}", "0".repeat(pad)) }
        }
        _ => format!("{}{body}", fill.to_string().repeat(pad)),
    })
}

/// 字符串 % 格式化："%s=%d %.2f" % (name, n, x) / % 单值 / %% 转义
pub(crate) fn py_percent_format(fmt: &str, arg: &Value) -> Result<Value, String> {
    let args: Vec<Value> = match arg {
        Value::Tuple(items) => items.clone(),
        other => vec![other.clone()],
    };
    let mut out = String::new();
    let mut ai = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '%' { out.push(chars[i]); i += 1; continue; }
        if i + 1 < chars.len() && chars[i + 1] == '%' {
            out.push('%'); i += 2; continue;
        }
        // 收集 % 后规格直到转换字符
        let mut j = i + 1;
        let mut spec = String::new();
        while j < chars.len()
            && !matches!(chars[j], 'd'|'i'|'s'|'f'|'e'|'g'|'x'|'X'|'o'|'c'|'r') {
            spec.push(chars[j]); j += 1;
        }
        if j >= chars.len() {
            return Err("字符串 % 格式化规格不完整".into());
        }
        let ty = chars[j];
        let v = args.get(ai)
            .ok_or("字符串 % 格式化参数不够")?.clone();
        ai += 1;
        let spec2 = format!("{spec}{}", if ty == 'r' { 's' } else { ty });
        out += &py_format_value(&v, &spec2)?;
        i = j + 1;
    }
    Ok(Value::Str(out))
}

pub(crate) fn py_json_dumps(v: &Value) -> String {
    match v {
        Value::Str(t) => format!("{:?}", t),
        Value::Bool(b) => if *b { "true".into() } else { "false".into() },
        Value::None => "null".into(),
        Value::List(items) | Value::Tuple(items) | Value::Set(items) =>
            format!("[{}]", items.iter().map(py_json_dumps)
                .collect::<Vec<_>>().join(", ")),
        Value::Dict(pairs) => format!("{{{}}}", pairs.iter()
            .map(|(k, x)| format!("{:?}: {}",
                k.display().trim_matches('\''), py_json_dumps(x)))
            .collect::<Vec<_>>().join(", ")),
        other => other.display(),
    }
}

/// str.format 占位：{} {0} {name}，可带 :规格（走 py_format_value）
pub(crate) fn py_str_format(fmt: &str, positional: &[Value],
                 named: &[(String, Value)]) -> Result<String, String> {
    let mut out = String::new();
    let mut auto = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '{' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                out.push('{'); i += 2;
            }
            '}' if i + 1 < chars.len() && chars[i + 1] == '}' => {
                out.push('}'); i += 2;
            }
            '{' => {
                let mut j = i + 1;
                let mut inner = String::new();
                while j < chars.len() && chars[j] != '}' {
                    inner.push(chars[j]); j += 1;
                }
                if j >= chars.len() {
                    return Err("format 花括号不配对".into());
                }
                let (key, spec) = match inner.split_once(':') {
                    Some((k, sp)) => (k.trim(), sp),
                    None => (inner.trim(), ""),
                };
                let key = key.trim_end_matches("!r").trim_end_matches("!s");
                let v = if key.is_empty() {
                    let v = positional.get(auto)
                        .ok_or("format 参数不够")?.clone();
                    auto += 1; v
                } else if let Ok(idx) = key.parse::<usize>() {
                    positional.get(idx)
                        .ok_or("format 下标越界")?.clone()
                } else {
                    named.iter().find(|(n, _)| n == key)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| format!("format 缺少参数 {key}"))?
                };
                out += &py_format_value(&v, spec)?;
                i = j + 1;
            }
            c => { out.push(c); i += 1; }
        }
    }
    Ok(out)
}

// 试运行虚拟文件系统：open/with/read/write 在应用内内存文件上真执行，
// 不写用户真实磁盘；生成代码仍是标准 Python 文件操作。
thread_local! {
    pub(crate) static VIRTUAL_FILES: std::cell::RefCell<
        std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn py_file_path(v: &Value) -> Option<String> {
    if let Value::Dict(pairs) = v {
        pairs.iter().find(|(k, _)| *k == Value::Str("__file__".into()))
            .and_then(|(_, x)| if let Value::Str(t) = x {
                Some(t.clone())
            } else { None })
    } else { None }
}

pub(crate) fn py_open_virtual(path: &str, mode: &str) -> Result<Value, String> {
    VIRTUAL_FILES.with(|fs| {
        let mut fs = fs.borrow_mut();
        if mode.contains('w') {
            fs.insert(path.to_string(), String::new());
        } else if mode.contains('a') {
            fs.entry(path.to_string()).or_default();
        } else if !fs.contains_key(path) {
            return Err(format!("文件不存在：{path}（试运行虚拟文件）"));
        }
        Ok(Value::Dict(vec![
            (Value::Str("__file__".into()), Value::Str(path.to_string())),
            (Value::Str("__mode__".into()), Value::Str(mode.to_string())),
        ]))
    })
}

pub(crate) fn py_file_content(path: &str) -> String {
    VIRTUAL_FILES.with(|fs| fs.borrow().get(path).cloned()
        .unwrap_or_default())
}
/// 常见方法试运行：列表/文本/字典方法

/// 修改型容器方法（append/extend/insert/remove/pop/clear/sort/reverse/
/// add/discard/update/setdefault）：直接改原容器，返回值同 Python
pub(crate) fn py_container_method(name: &str, container: &mut Value,
                       args: Vec<Value>) -> Result<Value, String> {
    let need = |n: usize| -> Result<(), String> {
        if args.len() == n { Ok(()) } else {
            Err(format!(".{name}() 需要 {n} 个参数，实际 {} 个",
                        args.len()))
        }
    };
    match (name, &mut *container) {
        ("append", Value::List(items)) => {
            need(1)?; items.push(args[0].clone()); Ok(Value::None)
        }
        ("extend", Value::List(items)) => {
            need(1)?;
            items.extend(py_iter_items(args[0].clone())?);
            Ok(Value::None)
        }
        ("insert", Value::List(items)) => {
            need(2)?;
            let idx = args[0].as_num()
                .ok_or_else(|| "insert 下标不是数值".to_string())? as i64;
            let i = if idx < 0 {
                (idx + items.len() as i64).max(0) as usize
            } else { (idx as usize).min(items.len()) };
            items.insert(i, args[1].clone());
            Ok(Value::None)
        }
        ("remove", Value::List(items)) => {
            need(1)?;
            match items.iter().position(|x| *x == args[0]) {
                Some(i) => { items.remove(i); Ok(Value::None) }
                None => Err("列表里没有这个元素，无法 remove".into()),
            }
        }
        ("pop", Value::List(items)) => {
            if args.len() > 1 {
                return Err(".pop() 最多 1 个参数".into());
            }
            let idx = args.first().and_then(|a| a.as_num())
                .map(|n| n as i64).unwrap_or(-1);
            let i = if idx < 0 { idx + items.len() as i64 } else { idx };
            if i < 0 || i as usize >= items.len() {
                Err("pop 下标越界（列表为空或下标不存在）".into())
            } else {
                Ok(items.remove(i as usize))
            }
        }
        ("clear", Value::List(items)) => {
            need(0)?; items.clear(); Ok(Value::None)
        }
        ("clear", Value::Dict(pairs)) => {
            need(0)?; pairs.clear(); Ok(Value::None)
        }
        ("clear", Value::Set(items)) => {
            need(0)?; items.clear(); Ok(Value::None)
        }
        ("sort", Value::List(items)) => {
            items.sort_by(|a, b| match (a.as_num(), b.as_num()) {
                (Some(x), Some(y)) => x.partial_cmp(&y)
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => a.display().cmp(&b.display()),
            });
            if matches!(args.first(), Some(Value::Bool(true))) {
                items.reverse();
            }
            Ok(Value::None)
        }
        ("reverse", Value::List(items)) => {
            need(0)?; items.reverse(); Ok(Value::None)
        }
        ("add", Value::Set(items)) => {
            need(1)?;
            if !items.contains(&args[0]) { items.push(args[0].clone()); }
            Ok(Value::None)
        }
        ("discard", Value::Set(items)) => {
            need(1)?;
            items.retain(|x| *x != args[0]);
            Ok(Value::None)
        }
        ("remove", Value::Set(items)) => {
            need(1)?;
            if items.contains(&args[0]) {
                items.retain(|x| *x != args[0]);
                Ok(Value::None)
            } else {
                Err("集合里没有这个元素，无法 remove".into())
            }
        }
        ("pop", Value::Set(items)) => {
            need(0)?;
            items.pop().ok_or_else(|| "pop 空集合".to_string())
        }
        ("update", Value::Dict(pairs)) => {
            need(1)?;
            match py_dict_pairs(&args[0]) {
                Some(more) => {
                    for (k, v) in more {
                        if let Some(slot) = pairs.iter_mut()
                            .find(|(ek, _)| *ek == k) {
                            slot.1 = v;
                        } else {
                            pairs.push((k, v));
                        }
                    }
                    Ok(Value::None)
                }
                None => Err("update 需要字典或键值对可迭代".into()),
            }
        }
        ("update", Value::Set(items)) => {
            need(1)?;
            for x in py_iter_items(args[0].clone())? {
                if !items.contains(&x) { items.push(x); }
            }
            Ok(Value::None)
        }
        ("setdefault", Value::Dict(pairs)) => {
            if args.is_empty() || args.len() > 2 {
                return Err(".setdefault() 需要 1~2 个参数".into());
            }
            if let Some((_, v)) = pairs.iter()
                .find(|(k, _)| *k == args[0]) {
                Ok(v.clone())
            } else {
                let v = args.get(1).cloned().unwrap_or(Value::None);
                pairs.push((args[0].clone(), v.clone()));
                Ok(v)
            }
        }
        _ => Err(format!("该值没有方法 .{name}() 或类型不匹配")),
    }
}

pub(crate) fn py_method_eval(name: &str, base: Value, args: Vec<Value>)
    -> Result<Value, String> {
    let arg = args.first().cloned();
    match (name.trim(), &base) {
        ("round2", _) => {
            let n = base.as_num().ok_or("空值：round 操作数不是数值")?;
            let d = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as i32;
            let f = 10f64.powi(d);
            Ok(Value::Num((n * f).round() / f))
        }
        ("index", Value::List(items)) => {
            let a = arg.ok_or("index 需要参数")?;
            items.iter().position(|v| *v == a)
                .map(|i| Value::Num(i as f64))
                .ok_or_else(|| "列表里没有这个元素".to_string())
        }
        ("count", Value::List(items)) => {
            let a = arg.ok_or("count 需要参数")?;
            Ok(Value::Num(items.iter().filter(|v| **v == a).count() as f64))
        }
        ("count", Value::Str(t)) => {
            let a = arg.ok_or("count 需要参数")?.display();
            Ok(Value::Num(t.matches(&a).count() as f64))
        }
        ("get", Value::Dict(pairs)) => {
            let k = arg.ok_or("get 需要键")?;
            Ok(pairs.iter().find(|(ek, _)| *ek == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::None)))
        }
        ("keys", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(k, _)| k.clone()).collect())),
        ("values", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(_, v)| v.clone()).collect())),
        ("items", Value::Dict(pairs)) => Ok(Value::List(
            pairs.iter().map(|(k, v)|
                Value::List(vec![k.clone(), v.clone()])).collect())),
        ("upper", Value::Str(t)) => Ok(Value::Str(t.to_uppercase())),
        ("lower", Value::Str(t)) => Ok(Value::Str(t.to_lowercase())),
        ("title", Value::Str(t)) => Ok(Value::Str(t.split_whitespace()
            .map(|w| {
                let mut cs = w.chars();
                match cs.next() {
                    Some(c) => c.to_uppercase().collect::<String>()
                        + &cs.as_str().to_lowercase(),
                    None => String::new(),
                }
            }).collect::<Vec<_>>().join(" "))),
        ("capitalize", Value::Str(t)) => {
            let mut cs = t.chars();
            Ok(Value::Str(match cs.next() {
                Some(c) => c.to_uppercase().collect::<String>()
                    + &cs.as_str().to_lowercase(),
                None => String::new(),
            }))
        }
        ("strip" | "lstrip" | "rstrip", Value::Str(t)) => Ok(Value::Str(
            match name.trim() {
                "lstrip" => t.trim_start().to_string(),
                "rstrip" => t.trim_end().to_string(),
                _ => t.trim().to_string(),
            })),
        ("isdigit", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))),
        ("isalpha", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_alphabetic()))),
        ("isalnum", Value::Str(t)) => Ok(Value::Bool(
            !t.is_empty() && t.chars().all(|c| c.is_alphanumeric()))),
        ("find", Value::Str(t)) => {
            let a = arg.ok_or("find 需要参数")?.display();
            Ok(Value::Num(t.find(&a).map(|i| i as f64).unwrap_or(-1.0)))
        }
        ("split", Value::Str(t)) => {
            let parts: Vec<Value> = match &arg {
                Some(Value::Str(sep)) if !sep.is_empty() => t.split(sep.as_str())
                    .map(|x| Value::Str(x.to_string())).collect(),
                _ => t.split_whitespace()
                    .map(|x| Value::Str(x.to_string())).collect(),
            };
            Ok(Value::List(parts))
        }
        ("join", Value::Str(sep)) => {
            let items = py_iter_items(arg.ok_or("join 需要列表参数")?)?;
            Ok(Value::Str(items.iter().map(|v| v.display())
                .collect::<Vec<_>>().join(sep)))
        }
        ("startswith", Value::Str(t)) => Ok(Value::Bool(
            arg.map(|a| t.starts_with(&a.display())).unwrap_or(false))),
        ("endswith", Value::Str(t)) => Ok(Value::Bool(
            arg.map(|a| t.ends_with(&a.display())).unwrap_or(false))),
        ("replace", Value::Str(t)) => {
            if args.len() != 2 {
                return Err("replace 需要 2 个参数".into());
            }
            Ok(Value::Str(t.replace(&args[0].display(), &args[1].display())))
        }
        ("format", Value::Str(t)) => {
            let mut out = t.clone();
            for (i, a) in args.iter().enumerate() {
                out = out.replacen(&format!("{{{i}}}"), &a.display(), 1);
            }
            for a in &args {
                out = out.replacen("{}", &a.display(), 1);
            }
            Ok(Value::Str(out))
        }
        // 集合方法（集合以 Value::Set 表示）
        ("union", Value::Set(items)) => {
            let mut v = items.clone();
            for x in py_iter_items(arg.ok_or("union 需要参数")?)? {
                if !v.contains(&x) { v.push(x); }
            }
            Ok(Value::Set(v))
        }
        ("intersection", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("intersection 需要参数")?)?;
            Ok(Value::Set(items.iter()
                .filter(|x| other.contains(x)).cloned().collect()))
        }
        ("difference", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("difference 需要参数")?)?;
            Ok(Value::Set(items.iter()
                .filter(|x| !other.contains(x)).cloned().collect()))
        }
        ("symmetric_difference", Value::Set(items)) => {
            let other = py_iter_items(
                arg.ok_or("symmetric_difference 需要参数")?)?;
            let mut v: Vec<Value> = items.iter()
                .filter(|x| !other.contains(x)).cloned().collect();
            v.extend(other.iter().filter(|x| !items.contains(x)).cloned());
            Ok(Value::Set(v))
        }
        ("issubset", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("issubset 需要参数")?)?;
            Ok(Value::Bool(items.iter().all(|x| other.contains(x))))
        }
        ("issuperset", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("issuperset 需要参数")?)?;
            Ok(Value::Bool(other.iter().all(|x| items.contains(x))))
        }
        ("isdisjoint", Value::Set(items)) => {
            let other = py_iter_items(arg.ok_or("isdisjoint 需要参数")?)?;
            Ok(Value::Bool(!items.iter().any(|x| other.contains(x))))
        }
        ("copy", _) => Ok(base.clone()),
        ("setdefault", Value::Dict(pairs)) => {
            let k = arg.ok_or("setdefault 需要键")?;
            Ok(pairs.iter().find(|(ek, _)| *ek == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| args.get(1).cloned()
                    .unwrap_or(Value::None)))
        }
        // 字符串补充方法
        ("removeprefix", Value::Str(t)) => {
            let a = arg.ok_or("removeprefix 需要参数")?.display();
            Ok(Value::Str(t.strip_prefix(&a).unwrap_or(t).to_string()))
        }
        ("removesuffix", Value::Str(t)) => {
            let a = arg.ok_or("removesuffix 需要参数")?.display();
            Ok(Value::Str(t.strip_suffix(&a).unwrap_or(t).to_string()))
        }
        ("zfill", Value::Str(t)) => {
            let w = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as usize;
            if t.chars().count() >= w { Ok(Value::Str(t.clone())) }
            else if let Some(rest) = t.strip_prefix('-') {
                Ok(Value::Str(format!("-{}{rest}",
                    "0".repeat(w - t.chars().count()))))
            } else {
                Ok(Value::Str(format!("{}{t}",
                    "0".repeat(w - t.chars().count()))))
            }
        }
        ("center" | "ljust" | "rjust", Value::Str(t)) => {
            let w = arg.and_then(|a| a.as_num()).unwrap_or(0.0) as usize;
            let fill = args.get(1).map(|a| a.display())
                .and_then(|f| f.chars().next()).unwrap_or(' ');
            py_format_value(&Value::Str(t.clone()),
                &format!("{fill}{}{w}", match name.trim() {
                    "center" => '^', "ljust" => '<', _ => '>',
                })).map(Value::Str)
        }
        ("isupper", Value::Str(t)) =>
            Ok(Value::Bool(t.chars().any(|c| c.is_alphabetic())
                && t == &t.to_uppercase())),
        ("islower", Value::Str(t)) =>
            Ok(Value::Bool(t.chars().any(|c| c.is_alphabetic())
                && t == &t.to_lowercase())),
        ("isspace", Value::Str(t)) =>
            Ok(Value::Bool(!t.is_empty()
                && t.chars().all(|c| c.is_whitespace()))),
        ("swapcase", Value::Str(t)) => Ok(Value::Str(t.chars().map(|c|
            if c.is_uppercase() { c.to_lowercase().collect::<String>() }
            else { c.to_uppercase().collect::<String>() })
            .collect())),
        ("splitlines", Value::Str(t)) => Ok(Value::List(
            t.lines().map(|x| Value::Str(x.to_string())).collect())),
        ("partition" | "rpartition", Value::Str(t)) => {
            let sep = arg.ok_or("partition 需要参数")?.display();
            let found = if name.trim() == "partition" {
                t.find(&sep)
            } else { t.rfind(&sep) };
            Ok(Value::Tuple(match found {
                Some(i) => vec![
                    Value::Str(t[..i].to_string()),
                    Value::Str(sep.clone()),
                    Value::Str(t[i + sep.len()..].to_string())],
                None => vec![Value::Str(t.clone()),
                             Value::Str(String::new()),
                             Value::Str(String::new())],
            }))
        }
        ("read" | "readlines" | "readline", Value::Dict(_))
            if py_file_path(&base).is_some() => {
            let content = py_file_content(&py_file_path(&base).unwrap());
            Ok(match name.trim() {
                "read" => Value::Str(content),
                "readlines" => Value::List(content.lines()
                    .map(|l| Value::Str(format!("{l}\n"))).collect()),
                _ => Value::Str(content.lines().next()
                    .map(|l| format!("{l}\n")).unwrap_or_default()),
            })
        }
        ("pop", Value::List(_)) =>
            Err("pop() 会改列表，请单独写一行语句".into()),
        _ => Err(format!("方法 .{}() 暂不支持试运行", name.trim())),
    }
}

/// 解析参数文本为值：数字/布尔/带引号字符串/变量；空或未赋值报错
pub(crate) fn parse_value_text(s: &str, vars: &HashMap<String, Value>) -> Result<Value, String> {
    let t = s.trim();
    if t.is_empty() { return Err("空值：未填写".into()); }
    if let Some(v) = py_number_value(t) { return Ok(Value::Num(v)); }
    match t {
        "None" => return Ok(Value::None),
        "True" | "真" => return Ok(Value::Bool(true)),
        "False" | "假" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"'))
        || (t.starts_with('\'') && t.ends_with('\''))) {
        return Ok(Value::Str(t[1..t.len() - 1].to_string()));
    }
    vars.get(t).cloned()
        .ok_or_else(|| format!("空值：变量 {t} 未赋值"))
}

/// 按顶层逗号拆参数（括号/引号内不拆），空文本返回空 vec
pub(crate) fn split_args(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    // 生成器表达式顶层 for 之后的逗号是循环变量分隔，不是参数分隔：
    // update((k, v) for k, v in d.items()) 整体是一个参数
    let mut in_generator = false;
    let chars: Vec<char> = s.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let c = *c;
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q { quote = None; }
            }
            None => match c {
                '"' | '\'' => { quote = Some(c); cur.push(c); }
                '(' | '[' | '{' => { depth += 1; cur.push(c); }
                ')' | ']' | '}' => { depth -= 1; cur.push(c); }
                ',' if depth == 0 && !in_generator => {
                    parts.push(cur.trim().to_string());
                    cur = String::new();
                }
                _ => {
                    if depth == 0 && c == 'f'
                        && chars[i..].starts_with(&['f', 'o', 'r', ' '])
                        && (i == 0 || !chars[i - 1].is_alphanumeric()
                            && chars[i - 1] != '_') {
                        in_generator = true;
                    }
                    cur.push(c);
                }
            },
        }
    }
    if !cur.trim().is_empty() || !parts.is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts.into_iter().filter(|p| !p.is_empty()).collect()
}

/// 条件文本是否合法完整：布尔/比较/逻辑组合；纯数字与裸变量不合法
pub(crate) fn cond_text_valid(expr: &str) -> bool {
    let expr = expr.trim();
    if expr.is_empty() { return false; }
    if matches!(expr, "True" | "False" | "真" | "假") { return true; }
    if py_number_value(expr).is_some() { return false; }
    for kw in [" and ", " or "] {
        if let Some((l, r)) = expr.split_once(kw) {
            return cond_text_valid(l) && cond_text_valid(r);
        }
    }
    if let Some(rest) = expr.strip_prefix("not ") {
        return cond_text_valid(rest);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            return !l.trim().is_empty() && !r.trim().is_empty();
        }
    }
    false
}

/// 条件文本求值：空/纯数字/不完整报错说明；支持 and/or/not/比较/真假
pub(crate) fn eval_cond_text(expr: &str, vars: &HashMap<String, Value>) -> Result<bool, String> {
    let expr = expr.trim();
    if expr.is_empty() {
        return Err("空值：条件未填写".into());
    }
    if matches!(expr, "True" | "真") { return Ok(true); }
    if matches!(expr, "False" | "假") { return Ok(false); }
    if py_number_value(expr).is_some() {
        return Err("条件不能是纯数字，须用比较或逻辑表达式".into());
    }
    // or 优先级低于 and，先拆 or（短路）
    if let Some((l, r)) = expr.split_once(" or ") {
        if eval_cond_text(l, vars)? { return Ok(true); }
        return eval_cond_text(r, vars);
    }
    if let Some((l, r)) = expr.split_once(" and ") {
        if !eval_cond_text(l, vars)? { return Ok(false); }
        return eval_cond_text(r, vars);
    }
    if let Some(rest) = expr.strip_prefix("not ") {
        return Ok(!eval_cond_text(rest, vars)?);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = expr.split_once(op) {
            if l.trim().is_empty() || r.trim().is_empty() {
                return Err("条件不完整：比较左右两侧都要填写".into());
            }
            // 文本条件也要能比字符串（如 __name__ == "__main__"）：
            // 按值解析两侧，不能只认数值，否则字符串变量误报未赋值
            let lv = parse_value_text(l, vars)?;
            let rv = parse_value_text(r, vars)?;
            return match (&lv, &rv) {
                (Value::Str(a), Value::Str(b)) => Ok(match op {
                    "==" => a == b, "!=" => a != b,
                    "<=" => a <= b, ">=" => a >= b,
                    "<" => a < b, _ => a > b,
                }),
                _ => match (lv.as_num(), rv.as_num()) {
                    (Some(a), Some(b)) => Ok(match op {
                        "==" => a == b, "!=" => a != b,
                        "<=" => a <= b, ">=" => a >= b,
                        "<" => a < b, _ => a > b,
                    }),
                    // 不同类型 ==/!= 按 Python 语义判不等，大小比较真报错
                    _ if op == "==" => Ok(lv == rv),
                    _ if op == "!=" => Ok(lv != rv),
                    _ => Err("条件两侧类型不同，不能比较大小".into()),
                },
            };
        }
    }
    // 裸变量：布尔变量可用，数值变量报错
    match vars.get(expr) {
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Num(_)) => Err(
            "条件不能是纯数值变量，须用比较或逻辑表达式".into()),
        Some(_) => Err("条件不是布尔值，须用比较或逻辑表达式".into()),
        None => Err(format!("条件不完整或变量 {expr} 未赋值")),
    }
}

/// 调用模块：绑定参数（保存/恢复同名变量），执行 body，返回 return 值。
/// 模块内 break/continue 不穿透到调用处循环（loop_depth 重置为 0）。

// ---------- 类/对象/路径容器（class 支持） ----------
// 路径段：self.items、a[0].tags、obj.child.name 这类容器定位，
// append/方法/属性赋值都按路径真修改 vars 里的原容器，不改克隆副本
#[derive(Clone, Debug)]
pub(crate) enum PathSeg { Attr(String), Index(Value) }

/// 解析容器路径文本为 (根变量名, 段列表)，下标表达式先求值
pub(crate) fn py_path_segments(base: &str, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
    -> Result<(String, Vec<PathSeg>), String> {
    let t = base.trim();
    let mut i = 0usize;
    let bytes = t.as_bytes();
    while i < t.len() && (bytes[i].is_ascii_alphanumeric()
        || bytes[i] == b'_' || bytes[i] >= 0x80) {
        i += t[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    let root = t[..i].trim().to_string();
    if !py_is_ident(&root) {
        return Err(format!("容器「{base}」不是可修改的变量路径"));
    }
    let mut segs = Vec::new();
    while i < t.len() {
        match bytes[i] {
            b'.' => {
                i += 1;
                let start = i;
                while i < t.len() && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_' || bytes[i] >= 0x80) {
                    i += t[i..].chars().next()
                        .map(|c| c.len_utf8()).unwrap_or(1);
                }
                let attr = t[start..i].trim().to_string();
                if !py_is_ident(&attr) {
                    return Err(format!("属性名「{attr}」不合法"));
                }
                segs.push(PathSeg::Attr(attr));
            }
            b'[' => {
                // 找配对 ]（引号/嵌套括号内不算）
                let mut d = 0i32;
                let mut quote: Option<char> = None;
                let mut end = None;
                for (j, c) in t[i..].char_indices() {
                    match quote {
                        Some(q) => if c == q { quote = None; },
                        None => match c {
                            '"' | '\'' => quote = Some(c),
                            '[' | '(' | '{' => d += 1,
                            ']' | ')' | '}' => {
                                d -= 1;
                                if d == 0 { end = Some(i + j); break; }
                            }
                            _ => {}
                        },
                    }
                }
                let end = end.ok_or_else(||
                    format!("容器「{base}」下标括号不完整"))?;
                let inside = t[i + 1..end].trim();
                if inside.contains(':') {
                    return Err("切片容器不能直接 append/赋值".into());
                }
                let key = py_expr(inside, 0)?
                    .eval_expr(vars, out, modules, depth)?;
                segs.push(PathSeg::Index(key));
                i = end + 1;
            }
            b' ' | b'\t' => i += 1,
            _ => return Err(format!("容器「{base}」不是可修改的变量路径")),
        }
    }
    Ok((root, segs))
}

/// 按路径取可变容器引用（对象属性/列表下标/字典键逐层走）
pub(crate) fn py_container_mut<'a>(vars: &'a mut HashMap<String, Value>,
                        root: &str, segs: &[PathSeg])
    -> Result<&'a mut Value, String> {
    let mut cur = vars.get_mut(root)
        .ok_or_else(|| format!("空值：变量 {root} 未赋值"))?;
    for seg in segs {
        cur = match seg {
            PathSeg::Attr(attr) => match &mut *cur {
                Value::Object(_, fields) => fields.iter_mut()
                    .find(|(k, _)| k == attr).map(|(_, v)| v)
                    .ok_or_else(|| format!("属性 {attr} 不存在"))?,
                _ => return Err(format!("该值没有属性 {attr}")),
            },
            PathSeg::Index(key) => match &mut *cur {
                Value::List(items) => {
                    let idx = key.as_num()
                        .ok_or_else(|| "下标不是数值".to_string())? as i64;
                    let i = if idx < 0 { idx + items.len() as i64 }
                            else { idx };
                    if i < 0 || i as usize >= items.len() {
                        return Err(format!("下标越界：下标 {idx} 不存在"));
                    }
                    &mut items[i as usize]
                }
                Value::Dict(pairs) => pairs.iter_mut()
                    .find(|(k, _)| k == key).map(|(_, v)| v)
                    .ok_or_else(|| format!("键不存在：{}",
                                            key.display()))?,
                _ => return Err("该值不能用下标取项".into()),
            },
        };
    }
    Ok(cur)
}

/// 按路径文本写回值（方法调用后 self 写回、属性赋值、setattr 共用）
pub(crate) fn py_assign_path(base: &str, value: Value,
                  vars: &mut HashMap<String, Value>,
                  out: &mut Vec<String>,
                  modules: &HashMap<String, Block>, depth: usize)
    -> Result<(), String> {
    let (root, segs) = py_path_segments(base, vars, out, modules, depth)?;
    if segs.is_empty() {
        vars.insert(root, value);
        return Ok(());
    }
    let (last, parents) = segs.split_last().unwrap();
    let parent = py_container_mut(vars, &root, parents)?;
    match last {
        PathSeg::Attr(attr) => parent.set_field(attr, value),
        PathSeg::Index(key) => match &mut *parent {
            Value::List(items) => {
                let idx = key.as_num()
                    .ok_or_else(|| "下标不是数值".to_string())? as i64;
                let i = if idx < 0 { idx + items.len() as i64 }
                        else { idx };
                if i < 0 || i as usize >= items.len() {
                    Err(format!("下标越界：下标 {idx} 不存在"))
                } else {
                    items[i as usize] = value;
                    Ok(())
                }
            }
            Value::Dict(pairs) => {
                if let Some(slot) = pairs.iter_mut()
                    .find(|(k, _)| k == key) {
                    slot.1 = value;
                } else {
                    pairs.push((key.clone(), value));
                }
                Ok(())
            }
            _ => Err("该值不能用下标赋值".into()),
        },
    }
}

/// 类的基类名列表（class_def 的 value 存基类文本）
pub(crate) fn class_bases(class: &str, modules: &HashMap<String, Block>)
    -> Vec<String> {
    modules.get(&format!("class:{class}"))
        .map(|def| split_args(&def.value).into_iter()
            .map(|b| b.trim().split('.').last().unwrap_or("")
                .trim().to_string())
            .filter(|b| py_is_ident(b) && b != "object")
            .collect())
        .unwrap_or_default()
}

/// 查方法定义（含继承链），返回 (定义所在类, 方法块)
pub(crate) fn find_method(class: &str, method: &str,
               modules: &HashMap<String, Block>, depth: usize)
    -> Option<(String, Block)> {
    if depth > 20 { return None; }
    if let Some(def) = modules.get(&format!("{class}.{method}")) {
        return Some((class.to_string(), def.clone()));
    }
    for base in class_bases(class, modules) {
        if let Some(found) = find_method(&base, method, modules, depth + 1) {
            return Some(found);
        }
    }
    None
}

/// 类属性值：运行期改过的优先，其次类体赋值（含继承）
pub(crate) fn class_attr_value(class: &str, attr: &str,
                    vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
    -> Option<Value> {
    if let Some(v) = vars.get(&format!("__classattr_{class}_{attr}")) {
        return Some(v.clone());
    }
    if let Some(def) = modules.get(&format!("class:{class}")).cloned() {
        let mut cur = def.body.as_deref();
        while let Some(b) = cur {
            if b.kind == "var_set" && b.var() == attr {
                return b.eval_param(vars, out, modules, depth).ok();
            }
            cur = b.next.as_deref();
        }
    }
    for base in class_bases(class, modules) {
        if let Some(v) = class_attr_value(&base, attr, vars, out,
                                          modules, depth + 1) {
            return Some(v);
        }
    }
    None
}

/// 是否为某类或其子类实例（isinstance 用）
pub(crate) fn is_instance_of(class: &str, target: &str,
                  modules: &HashMap<String, Block>, depth: usize) -> bool {
    if class == target || target == "object" { return true; }
    if depth > 20 { return false; }
    class_bases(class, modules).iter()
        .any(|b| is_instance_of(b, target, modules, depth + 1))
}

/// 调用方法：绑定 self、执行、返回 (返回值, 修改后的 self)
pub(crate) fn call_method(obj: Value, class: &str, method: &str,
               args: Vec<(Option<String>, Value)>,
               vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>,
               modules: &HashMap<String, Block>, depth: usize)
    -> Result<(Value, Value), String> {
    let (owner, def) = find_method(class, method, modules, 0)
        .ok_or_else(|| format!("类 {class} 没有方法 {method}"))?;
    let first_param = split_args(&def.value).first()
        .map(|p| p.split('=').next().unwrap_or(p)
            .split(':').next().unwrap_or(p).trim().to_string())
        .unwrap_or_default();
    // 首参 self/cls 才绑实例；无 self 的按静态方法调用
    let (full_args, self_name) =
        if matches!(first_param.as_str(), "self" | "cls") {
            let mut a = vec![(None, obj.clone())];
            a.extend(args);
            (a, Some(first_param))
        } else {
            (args, None)
        };
    // super() 上下文：当前类与 self 变量名
    let saved_class = vars.insert("__current_class".into(),
                                  Value::Str(owner.clone()));
    let saved_self = self_name.as_ref().map(|n|
        vars.insert("__current_self".into(), Value::Str(n.clone())));
    let result = call_module_inner(
        &format!("{owner}.{method}"), full_args, vars, out, modules,
        depth, self_name.as_deref());
    match saved_class {
        Some(v) => { vars.insert("__current_class".into(), v); }
        None => { vars.remove("__current_class"); }
    }
    if self_name.is_some() {
        match saved_self.flatten() {
            Some(v) => { vars.insert("__current_self".into(), v); }
            None => { vars.remove("__current_self"); }
        }
    }
    let (ret, new_self) = result?;
    Ok((ret, new_self.unwrap_or(obj)))
}

/// 实例化类：类属性作初始字段、跑 __init__（含继承），返回对象
pub(crate) fn instantiate_class(class: &str, args: Vec<(Option<String>, Value)>,
                     vars: &mut HashMap<String, Value>,
                     out: &mut Vec<String>,
                     modules: &HashMap<String, Block>, depth: usize)
    -> Result<Value, String> {
    if depth >= 50 {
        return Err(format!("类 {class} 实例化递归过深，已停止"));
    }
    if !modules.contains_key(&format!("class:{class}")) {
        return Err(format!("类 {class} 未定义"));
    }
    // 初始字段：基类类属性在前、本类在后（同名覆盖）
    let mut fields: Vec<(String, Value)> = Vec::new();
    let collect_attrs = |cls: &str,
                             vars: &mut HashMap<String, Value>,
                             out: &mut Vec<String>,
                             fields: &mut Vec<(String, Value)>| {
        if let Some(d) = modules.get(&format!("class:{cls}")).cloned() {
            let mut cur = d.body.as_deref();
            while let Some(b) = cur {
                if b.kind == "var_set" {
                    if let Ok(v) = b.eval_param(vars, out, modules, depth) {
                        if let Some(slot) = fields.iter_mut()
                            .find(|(k, _)| k == b.var()) {
                            slot.1 = v;
                        } else {
                            fields.push((b.var().to_string(), v));
                        }
                    }
                }
                cur = b.next.as_deref();
            }
        }
    };
    for base in class_bases(class, modules) {
        collect_attrs(&base, vars, out, &mut fields);
    }
    collect_attrs(class, vars, out, &mut fields);
    let obj = Value::Object(class.to_string(), fields);
    if find_method(class, "__init__", modules, 0).is_some() {
        let (_, new_obj) = call_method(obj, class, "__init__", args,
                                       vars, out, modules, depth)?;
        Ok(new_obj)
    } else if args.is_empty() {
        Ok(obj)
    } else {
        Err(format!("类 {class} 没有 __init__，不能传入 {} 个参数",
                    args.len()))
    }
}

pub(crate) fn call_module(name: &str, args: Vec<(Option<String>, Value)>, vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>, modules: &HashMap<String, Block>,
               depth: usize) -> Result<Value, String> {
    // 类名调用即实例化；异常类名调用造异常对象；其余走模块/函数
    if modules.contains_key(&format!("class:{name}")) {
        return instantiate_class(name, args, vars, out, modules, depth);
    }
    if is_exception_name(name) && !modules.contains_key(name) {
        let msg = args.first().map(|(_, v)| v.display())
            .unwrap_or_default();
        return Ok(Value::Object(name.to_string(), vec![
            ("__message".into(), Value::Str(msg)),
            ("args".into(), Value::Tuple(
                args.into_iter().map(|(_, v)| v).collect())),
        ]));
    }
    if name == "object" && args.is_empty() {
        return Ok(Value::Object("object".into(), Vec::new()));
    }
    // 内置函数当函数引用传参（map(str, xs)/filter(int, xs) 等）：
    // 无同名用户模块时按内置语义求值，不报「模块 str 未定义」；
    // 用户自己 def str(...) 时上面的模块查找优先，不被截胡
    if !modules.contains_key(name) {
        if let Some(r) = call_builtin_by_name(name, args.clone(), out) {
            return r;
        }
    }
    call_module_inner(name, args, vars, out, modules, depth, None)
        .map(|(v, _)| v)
}

/// 按名字调用内置函数（函数引用场景：map/filter 的第一参数、
/// 模块调用块填了 str/int 等）。非内置名返回 None 走模块查找报错；
/// 语义与 py_convert/py_builtin 直接调用保持一致
pub(crate) fn call_builtin_by_name(name: &str,
        args: Vec<(Option<String>, Value)>, out: &mut Vec<String>)
    -> Option<Result<Value, String>> {
    if !matches!(name, "str" | "int" | "float" | "bool" | "list"
            | "tuple" | "set" | "dict" | "chr" | "ord" | "bin" | "hex"
            | "oct" | "type" | "repr" | "abs" | "len" | "round"
            | "sorted" | "reversed" | "sum" | "min" | "max" | "any"
            | "all" | "print") {
        return None;
    }
    let mut positional: Vec<Value> = Vec::new();
    let mut reverse = false;
    let mut sep = " ".to_string();
    for (k, v) in args {
        match k.as_deref() {
            None => positional.push(v),
            Some("reverse") if name == "sorted" => reverse = py_truthy(&v),
            Some("sep") if name == "print" => sep = v.display(),
            Some(kw) => return Some(Err(format!(
                "{name} 不支持关键字参数 {kw}"))),
        }
    }
    let one = |positional: &Vec<Value>| -> Result<Value, String> {
        match positional.len() {
            0 => Ok(Value::None),
            1 => Ok(positional[0].clone()),
            n => Err(format!("{name} 只支持单参数，实际 {n} 个")),
        }
    };
    let result = (|| -> Result<Value, String> {
        match name {
            "print" => {
                out.push(positional.iter().map(|v| v.display())
                    .collect::<Vec<_>>().join(&sep));
                Ok(Value::None)
            }
            "min" | "max" => {
                let items = if positional.len() == 1 {
                    py_iter_items(positional[0].clone())?
                } else if positional.is_empty() {
                    return Err(format!("{name} 需要参数"));
                } else {
                    positional.clone()
                };
                let mut best: Option<Value> = None;
                for it in items {
                    best = Some(match best {
                        None => it,
                        Some(b) => {
                            let less = match (it.as_num(), b.as_num()) {
                                (Some(x), Some(y)) => x < y,
                                _ => it.display() < b.display(),
                            };
                            if (name == "min") == less { it } else { b }
                        }
                    });
                }
                best.ok_or_else(|| "空序列没有最小/最大值".to_string())
            }
            "sum" => {
                if positional.is_empty() || positional.len() > 2 {
                    return Err("sum 需要 1~2 个参数".into());
                }
                let mut total = if positional.len() == 2 {
                    positional[1].as_num()
                        .ok_or("空值：sum 起点不是数值")?
                } else { 0.0 };
                for it in py_iter_items(positional[0].clone())? {
                    total += it.as_num()
                        .ok_or("空值：sum 元素不是数值")?;
                }
                Ok(Value::Num(total))
            }
            "round" => {
                if positional.is_empty() || positional.len() > 2 {
                    return Err("round 需要 1~2 个参数".into());
                }
                let n = positional[0].as_num()
                    .ok_or("空值：round 操作数不是数值")?;
                if positional.len() == 2 {
                    let digits = positional[1].as_num()
                        .ok_or("空值：round 位数不是数值")? as i32;
                    let f = 10f64.powi(digits);
                    Ok(Value::Num((n * f).round() / f))
                } else {
                    Ok(Value::Num(n.round()))
                }
            }
            _ => {
                let v = one(&positional)?;
                match name {
                    "str" => Ok(Value::Str(
                        if positional.is_empty() { String::new() }
                        else { v.display() })),
                    "int" => match &v {
                        Value::None if positional.is_empty() =>
                            Ok(Value::Num(0.0)),
                        Value::Str(t) => t.trim().parse::<f64>()
                            .map(|n| Value::Num(n.trunc()))
                            .map_err(|_| format!(
                                "无法把文本「{t}」转成整数")),
                        _ => v.as_num().map(|n| Value::Num(n.trunc()))
                            .ok_or_else(|| "空值：int 操作数不是数值"
                                .to_string()),
                    },
                    "float" => match &v {
                        Value::None if positional.is_empty() =>
                            Ok(Value::Num(0.0)),
                        Value::Str(t) => t.trim().parse::<f64>()
                            .map(Value::Num)
                            .map_err(|_| format!(
                                "无法把文本「{t}」转成小数")),
                        _ => v.as_num().map(Value::Num)
                            .ok_or_else(|| "空值：float 操作数不是数值"
                                .to_string()),
                    },
                    "bool" => Ok(Value::Bool(
                        !positional.is_empty() && py_truthy(&v))),
                    "list" => Ok(Value::List(
                        if positional.is_empty() { Vec::new() }
                        else { py_iter_items(v)? })),
                    "tuple" => Ok(Value::Tuple(
                        if positional.is_empty() { Vec::new() }
                        else { py_iter_items(v)? })),
                    "set" => {
                        let mut uniq: Vec<Value> = Vec::new();
                        if !positional.is_empty() {
                            for it in py_iter_items(v)? {
                                if !uniq.contains(&it) { uniq.push(it); }
                            }
                        }
                        Ok(Value::Set(uniq))
                    }
                    "dict" => match &v {
                        Value::None if positional.is_empty() =>
                            Ok(Value::Dict(Vec::new())),
                        Value::Dict(pairs) =>
                            Ok(Value::Dict(pairs.clone())),
                        _ => {
                            let mut pairs: Vec<(Value, Value)> =
                                Vec::new();
                            for item in py_iter_items(v.clone())? {
                                let kv = py_iter_items(item)?;
                                if kv.len() != 2 {
                                    return Err(
                                        "dict 键值对须为二元组".into());
                                }
                                pairs.push((kv[0].clone(),
                                            kv[1].clone()));
                            }
                            Ok(Value::Dict(pairs))
                        }
                    },
                    "chr" => {
                        let n = v.as_num()
                            .ok_or("空值：chr 操作数不是数值")? as u32;
                        char::from_u32(n)
                            .map(|c| Value::Str(c.to_string()))
                            .ok_or_else(|| "chr 编码不合法".to_string())
                    }
                    "ord" => match &v {
                        Value::Str(t) if t.chars().count() == 1 =>
                            Ok(Value::Num(
                                t.chars().next().unwrap() as u32 as f64)),
                        _ => Err("ord 需要单个字符".into()),
                    },
                    "bin" | "hex" | "oct" => {
                        let n = v.as_num()
                            .ok_or("空值：进制转换操作数不是数值")? as i64;
                        Ok(Value::Str(match name {
                            "bin" => format!("{n:#b}"),
                            "hex" => format!("{n:#x}"),
                            _ => format!("{n:#o}"),
                        }))
                    }
                    "type" => Ok(Value::Str(format!("<class '{}'>",
                        match &v {
                            Value::Num(n) if n.fract() == 0.0 => "int",
                            Value::Num(_) => "float",
                            Value::Bool(_) => "bool",
                            Value::Str(_) => "str",
                            Value::List(_) => "list",
                            Value::Tuple(_) => "tuple",
                            Value::Set(_) => "set",
                            Value::Dict(_) => "dict",
                            Value::Object(class, _) => class.as_str(),
                            Value::None => "NoneType",
                        }))),
                    "repr" => Ok(Value::Str(match &v {
                        Value::Str(t) => format!("'{t}'"),
                        other => other.display(),
                    })),
                    "abs" => v.as_num().map(|n| Value::Num(n.abs()))
                        .ok_or_else(|| "空值：abs 操作数不是数值"
                            .to_string()),
                    "len" => match &v {
                        Value::Str(t) =>
                            Ok(Value::Num(t.chars().count() as f64)),
                        Value::List(items) | Value::Tuple(items)
                        | Value::Set(items) =>
                            Ok(Value::Num(items.len() as f64)),
                        Value::Dict(pairs) =>
                            Ok(Value::Num(pairs.len() as f64)),
                        _ => Err("len 需要列表/文本/字典".into()),
                    },
                    "sorted" => {
                        let mut items = py_iter_items(v)?;
                        items.sort_by(|a, b| {
                            match (a.as_num(), b.as_num()) {
                                (Some(x), Some(y)) => x.partial_cmp(&y)
                                    .unwrap_or(
                                        std::cmp::Ordering::Equal),
                                _ => a.display().cmp(&b.display()),
                            }
                        });
                        if reverse { items.reverse(); }
                        Ok(Value::List(items))
                    }
                    "reversed" => {
                        let mut items = py_iter_items(v)?;
                        items.reverse();
                        Ok(Value::List(items))
                    }
                    "any" => Ok(Value::Bool(
                        py_iter_items(v)?.iter().any(py_truthy))),
                    "all" => Ok(Value::Bool(
                        py_iter_items(v)?.iter().all(py_truthy))),
                    _ => unreachable!(),
                }
            }
        }
    })();
    Some(result)
}

/// 内置异常类名（ValueError("x") 等可直接造异常对象）
pub(crate) fn is_exception_name(name: &str) -> bool {
    matches!(name, "Exception" | "ValueError" | "TypeError" | "KeyError"
        | "IndexError" | "ZeroDivisionError" | "NameError"
        | "AttributeError" | "RuntimeError" | "StopIteration"
        | "FileNotFoundError" | "IOError" | "OSError" | "ImportError"
        | "AssertionError" | "NotImplementedError" | "OverflowError"
        | "RecursionError" | "ArithmeticError" | "LookupError")
}

pub(crate) fn call_module_inner(name: &str, args: Vec<(Option<String>, Value)>,
                     vars: &mut HashMap<String, Value>,
                     out: &mut Vec<String>,
                     modules: &HashMap<String, Block>, depth: usize,
                     self_param: Option<&str>)
    -> Result<(Value, Option<Value>), String> {
    if depth >= 50 {
        return Err(format!("模块 {name} 递归调用过深，已停止"));
    }
    let def = modules.get(name)
        .ok_or_else(|| format!("模块 {name} 未定义"))?.clone();
    let raw_params: Vec<String> = split_args(&def.value);
    let mut params: Vec<String> = Vec::new();
    let mut defaults: Vec<Option<String>> = Vec::new();
    for p in &raw_params {
        let (name_part, default) = match p.split_once('=') {
            Some((n, d)) => (n, Some(d.trim().to_string())),
            None => (p.as_str(), None),
        };
        params.push(name_part.split(':').next().unwrap_or(name_part)
            .trim().to_string());
        defaults.push(default);
    }
    // 组装位置参数 + 关键字参数
    let mut positional: Vec<Value> = Vec::new();
    let mut kwargs: Vec<(String, Value)> = Vec::new();
    for (k, v) in args {
        match k {
            Some(k) => kwargs.push((k, v)),
            None => positional.push(v),
        }
    }
    if positional.len() > params.len() {
        return Err(format!("模块 {name} 需要 {} 个参数，实际传入 {} 个",
                           params.len(), positional.len()));
    }
    let mut args = positional;
    for (k, v) in kwargs {
        match params.iter().position(|p| p == &k) {
            Some(pos) if pos >= args.len() => {
                while args.len() < pos {
                    match &defaults[args.len()] {
                        Some(d) => {
                            let dv = py_expr(d, 0).and_then(|b|
                                b.eval_expr(vars, out, modules, depth))?;
                            args.push(dv);
                        }
                        None => return Err(format!(
                            "模块 {name} 参数 {} 未传值", params[args.len()])),
                    }
                }
                args.push(v);
            }
            Some(_) => return Err(format!(
                "模块 {name} 参数 {k} 重复传值")),
            None => return Err(format!(
                "模块 {name} 没有参数 {k}")),
        }
    }
    while args.len() < params.len() {
        match &defaults[args.len()] {
            Some(d) => {
                let v = py_expr(d, 0)
                    .and_then(|b| b.eval_expr(vars, out, modules, depth))?;
                args.push(v);
            }
            None => return Err(format!(
                "模块 {name} 需要 {} 个参数，实际传入 {} 个",
                params.len(), args.len())),
        }
    }
    {
        let mut seen = std::collections::HashSet::new();
        if params.iter().any(|p| !seen.insert(p.clone())) {
            return Err(format!("模块 {name} 参数名重复"));
        }
    }
    let mut saved: Vec<(String, Option<Value>)> = Vec::new();
    let mut saved_alias: Vec<(String, Option<Value>)> = Vec::new();
    for (param, arg) in params.iter().zip(args) {
        saved.push((param.clone(), vars.get(param).cloned()));
        // 参数身份独立：清掉同名变量旧别名，恢复时还原
        let alias_key = format!("__alias_{param}");
        saved_alias.push((alias_key.clone(),
                          vars.remove(&alias_key)));
        vars.insert(param.clone(), arg);
    }
    let flow = def.body.as_ref()
        .map(|b| b.run(vars, out, modules, depth + 1, 0, 1))
        .unwrap_or(Flow::Normal);
    // 方法调用：恢复参数前取回修改后的 self（self.x 赋值/append 结果）
    let new_self = self_param.and_then(|n| vars.get(n).cloned());
    for (param, old) in saved.into_iter().rev() {
        match old {
            Some(v) => { vars.insert(param, v); }
            None => { vars.remove(&param); }
        }
    }
    for (alias_key, old) in saved_alias.into_iter().rev() {
        match old {
            Some(v) => { vars.insert(alias_key, v); }
            None => { vars.remove(&alias_key); }
        }
    }
    match flow {
        Flow::Return(v) => Ok((v, new_self)),
        Flow::Error => Err(format!("模块 {name} 执行已停止")),
        // 无 return 返回 None（与 Python 一致）
        _ => Ok((Value::None, new_self)),
    }
}

/// 数学函数试运行求值：定义域错误真报错，不装样子
pub(crate) fn math_func_eval(name: &str, n: f64) -> Result<f64, String> {
    Ok(match name {
        "向下取整" | "取整" => n.floor(),
        "向上取整" => n.ceil(),
        "四舍五入" => n.round(),
        "平方根" => {
            if n < 0.0 { return Err("定义域错误：负数不能开平方根".into()); }
            n.sqrt()
        }
        "正弦" => n.to_radians().sin(),
        "余弦" => n.to_radians().cos(),
        "正切" => n.to_radians().tan(),
        "自然对数" => {
            if n <= 0.0 { return Err("定义域错误：对数的真数必须大于 0".into()); }
            n.ln()
        }
        "常用对数" => {
            if n <= 0.0 { return Err("定义域错误：对数的真数必须大于 0".into()); }
            n.log10()
        }
        _ => n.abs(),
    })
}

/// 收集画布上所有模块定义（递归 next/body/body2）
pub(crate) fn collect_modules(block: &Block, map: &mut HashMap<String, Block>) {
    if block.kind == "module_def" {
        map.insert(block.var().to_string(), block.clone());
    }
    if block.kind == "class_def" {
        map.insert(format!("class:{}", block.var()), block.clone());
    }
    if block.kind == "method_def" {
        // left_text 存所属类名，键为 类.方法
        let key = if block.left_text.trim().is_empty() {
            block.var().to_string()
        } else {
            format!("{}.{}", block.left_text.trim(), block.var())
        };
        map.insert(key, block.clone());
    }
    if let Some(body) = &block.body { collect_modules(body, map); }
    if let Some(body2) = &block.body2 { collect_modules(body2, map); }
    if let Some(next) = &block.next { collect_modules(next, map); }
}

impl Value {
    pub(crate) fn as_num(&self) -> Option<f64> {
        match self { Value::Num(n) => Some(*n),
                     Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                     _ => None }
    }
    pub(crate) fn display(&self) -> String {
        match self {
            Value::Num(n) => fmt_num(Some(*n)),
            Value::Bool(b) => if *b { "True".into() } else { "False".into() },
            Value::Str(t) => t.clone(),
            Value::List(items) => format!("[{}]",
                items.iter().map(|v| v.display()).collect::<Vec<_>>().join(", ")),
            Value::Tuple(items) => if items.len() == 1 {
                format!("({},)", items[0].display())
            } else {
                format!("({})", items.iter().map(|v| v.display())
                    .collect::<Vec<_>>().join(", "))
            },
            Value::Set(items) => if items.is_empty() {
                "set()".into()
            } else {
                format!("{{{}}}", items.iter().map(|v| v.display())
                    .collect::<Vec<_>>().join(", "))
            },
            Value::Dict(pairs) => format!("{{{}}}",
                pairs.iter().map(|(k, v)| format!("{}: {}",
                    match k { Value::Str(t) => format!("'{t}'"),
                              _ => k.display() }, v.display()))
                    .collect::<Vec<_>>().join(", ")),
            Value::None => "None".into(),
            Value::Object(class, fields) => {
                if class == "__cycle_ref" {
                    return match self.field("__cycle") {
                        Some(Value::Str(k)) if k == "list" => "[...]".into(),
                        Some(Value::Str(k)) if k == "dict" => "{...}".into(),
                        _ => "<...>".into(),
                    };
                }
                if class == "complex" {
                    let re = self.field("real").map(|v| v.display())
                        .unwrap_or_else(|| "0".into());
                    let im = self.field("imag").map(|v| v.display())
                        .unwrap_or_else(|| "0".into());
                    return format!("({re}+{im}j)");
                }
                // 异常对象显示消息；普通对象显示类名与属性（学生看得懂）
                if let Some((_, msg)) = fields.iter()
                    .find(|(k, _)| k == "__message") {
                    msg.display()
                } else if fields.is_empty() {
                    format!("<{class} 对象>")
                } else {
                    format!("<{class} {}>", fields.iter()
                        .map(|(k, v)| format!("{k}={}", v.display()))
                        .collect::<Vec<_>>().join(", "))
                }
            }
        }
    }
    /// 循环引用标记（d['self']=d / a.append(a)）：树形 Value 无法真成环，
    /// 用标记占位，读取时解析回父容器，显示 {...}/[...] 与 Python 一致
    pub(crate) fn is_cycle_ref(&self) -> bool {
        matches!(self, Value::Object(c, _) if c == "__cycle_ref")
    }
    pub(crate) fn cycle_marker_for(v: &Value) -> Value {
        let kind = match v {
            Value::Dict(_) => "dict",
            Value::List(_) | Value::Tuple(_) | Value::Set(_) => "list",
            _ => "object",
        };
        Value::Object("__cycle_ref".into(), vec![
            ("__cycle".into(), Value::Str(kind.into()))])
    }
    /// 对象属性读取（实例属性优先）
    pub(crate) fn field(&self, name: &str) -> Option<Value> {
        match self {
            Value::Object(_, fields) => fields.iter()
                .find(|(k, _)| k == name).map(|(_, v)| v.clone()),
            _ => None,
        }
    }
    /// 对象属性写入（已有覆盖、没有新增，保持插入顺序）
    pub(crate) fn set_field(&mut self, name: &str, value: Value) -> Result<(), String> {
        match self {
            Value::Object(_, fields) => {
                if let Some(slot) = fields.iter_mut()
                    .find(|(k, _)| k == name) {
                    slot.1 = value;
                } else {
                    fields.push((name.to_string(), value));
                }
                Ok(())
            }
            _ => Err(format!("{} 不是对象，不能设置属性 {name}",
                             self.display())),
        }
    }
}

impl Block {
    pub(crate) fn hw_eval_raw(&self, raw: &str, code: char,
                   vars: &mut HashMap<String, Value>,
                   out: &mut Vec<String>,
                   modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        let t = raw.trim();
        if t.is_empty() { return Err("空值：硬件参数未填写".into()); }
        let generic = |vars: &mut HashMap<String, Value>,
                       out: &mut Vec<String>| -> Result<Value, String> {
            if let Some(v) = py_number_value(t) {
                return Ok(Value::Num(v));
            }
            match py_expr(t, 0) {
                Ok(b) => b.eval_expr(vars, out, modules, depth),
                Err(_) => parse_value_text(t, vars),
            }
        };
        match code {
            'm' => match Self::hw_normalize_mode(t) {
                Some(m) => Ok(Value::Str(m.into())),
                None if vars.contains_key(t) => generic(vars, out),
                None => Ok(Value::Str(
                    t.trim_matches(|c| c == '"' || c == '\'').into())),
            },
            'g' => match Self::hw_normalize_trigger(t) {
                Some(g) => Ok(Value::Str(g.into())),
                None if vars.contains_key(t) => generic(vars, out),
                None => Ok(Value::Str(
                    t.trim_matches(|c| c == '"' || c == '\'').into())),
            },
            'l' => match Self::hw_normalize_level(t) {
                Some(v) => Ok(Value::Num(v)),
                None => generic(vars, out),
            },
            'p' => {
                if let Some(n) = Self::hw_pin_number(t) {
                    Ok(Value::Num(n as f64))
                } else if vars.contains_key(t) {
                    generic(vars, out)
                } else if let Some(pin) = Self::hw_custom_pin(t) {
                    // 自定义引脚归一（gpio21 与 GPIO21 同一状态键）；
                    // 纯数字编号也走这里，与引脚块嵌入时一致
                    match py_number_value(&pin) {
                        Some(n) => Ok(Value::Num(n)),
                        None => Ok(Value::Str(pin)),
                    }
                } else if py_number_value(t).is_some() || t.starts_with('"')
                    || t.starts_with('\'') {
                    generic(vars, out)
                } else { Ok(Value::Str(t.into())) }
            }
            't' => {
                if t.starts_with('"') || t.starts_with('\'')
                    || py_number_value(t).is_some() || vars.contains_key(t)
                    || t.contains(['+', '*', '(', '[']) {
                    generic(vars, out)
                } else { Ok(Value::Str(t.into())) }
            }
            _ => generic(vars, out),
        }
    }
    pub(crate) fn hw_eval(&self, vars: &mut HashMap<String, Value>,
               out: &mut Vec<String>,
               modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        let (_, spec) = self.hw_spec()
            .ok_or_else(|| format!("未知硬件积木 {}", self.kind))?;
        let mut values: Vec<Value> = Vec::new();
        // 与代码生成同一参数布局：双槽左+右、表达式左槽、
        // SPI 传输双槽表达式左+右；旧存档逗号参数兼容。
        if self.is_two_slot() {
            if self.left_text.trim().is_empty()
                && self.input.is_none() && self.value.contains(',') {
                for (i, v) in split_args(&self.value).iter().enumerate() {
                    let code = spec.chars().nth(i).unwrap_or('n');
                    values.push(self.hw_eval_raw(
                        v, code, vars, out, modules, depth)?);
                }
            } else {
                let codes: Vec<char> = spec.chars().collect();
                values.push(self.hw_eval_raw(
                    &self.left_text, codes[0], vars, out, modules, depth)?);
                // i2c_write 右槽仍是 地址,寄存器,值 三段
                if self.input.is_none() && spec.len() > 2 {
                    for (i, v) in split_args(&self.value).iter().enumerate() {
                        let code = codes.get(i + 1).copied().unwrap_or('n');
                        values.push(self.hw_eval_raw(
                            v, code, vars, out, modules, depth)?);
                    }
                } else {
                    values.push(match &self.input {
                        Some(e) => e.eval_expr(vars, out, modules, depth)?,
                        None => self.hw_eval_raw(
                            &self.value, codes[1], vars, out, modules,
                            depth)?,
                    });
                }
            }
        } else if self.is_binary_expr() {
            let codes: Vec<char> = spec.chars().collect();
            values.push(match &self.input {
                Some(e) => e.eval_expr(vars, out, modules, depth)?,
                None => self.hw_eval_raw(
                    &self.left_text, codes[0], vars, out, modules, depth)?,
            });
            values.push(match &self.input2 {
                Some(e) => e.eval_expr(vars, out, modules, depth)?,
                None => self.hw_eval_raw(
                    if self.right_text.trim().is_empty() {
                        &self.value
                    } else { &self.right_text },
                    codes[1], vars, out, modules, depth)?,
            });
        } else if let Some(e) = &self.input {
            let v = e.eval_expr(vars, out, modules, depth)?;
            match v {
                Value::Tuple(items) | Value::List(items)
                | Value::Set(items) if spec.len() > 1 => values = items,
                single => values.push(single),
            }
        } else if !spec.is_empty() {
            let text = if self.shape() == Shape::Expr {
                &self.left_text
            } else { &self.value };
            let raw = split_args(text);
            for (i, code) in spec.chars().enumerate() {
                match raw.get(i) {
                    Some(v) => values.push(
                        self.hw_eval_raw(v, code, vars, out, modules, depth)?),
                    None => break,
                }
            }
            for extra in raw.iter().skip(spec.len()) {
                values.push(self.hw_eval_raw(
                    extra, 'n', vars, out, modules, depth)?);
            }
        }
        if values.len() != spec.len() {
            return Err(format!("{}参数应为 {} 个，实际 {} 个",
                               self.prefix_label(), spec.len(),
                               values.len()));
        }
        let mut args: Vec<Value> = Vec::new();
        for (v, code) in values.into_iter().zip(spec.chars()) {
            args.push(self.hw_normalize_value(v, code)?);
        }
        let key = args.first().map(|v| v.display()).unwrap_or_default();
        let num = |i: usize| args.get(i).and_then(|v| v.as_num())
            .unwrap_or(0.0);
        let now_ms = || std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
        // 试运行模拟状态：只记在本轮 vars 的 __hw_ 隐藏键里，非真机动作
        match self.kind.as_str() {
            "hw_pin_mode" => {
                vars.insert(format!("__hw_pin_{key}_mode"), args[1].clone());
                Ok(Value::None)
            }
            "hw_digital_write" => {
                vars.insert(format!("__hw_pin_{key}_level"), args[1].clone());
                Ok(Value::None)
            }
            "hw_pin_toggle" => {
                let cur = vars.get(&format!("__hw_pin_{key}_level"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0);
                vars.insert(format!("__hw_pin_{key}_level"),
                            Value::Num(if cur == 0.0 { 1.0 } else { 0.0 }));
                Ok(Value::None)
            }
            "hw_digital_read" => Ok(Value::Bool(
                vars.get(&format!("__hw_pin_{key}_level"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0) != 0.0)),
            "hw_analog_read" => Ok(Value::Num(
                vars.get(&format!("__hw_adc_{key}"))
                    .and_then(|v| v.as_num()).unwrap_or(0.0))),
            "hw_pwm_write" => {
                // 占空比 8 位 0-255（与滑块范围 slot_range 一致，
                // 默认值 128 即半亮；此前误写 0-100 与默认值矛盾）
                if !(0.0..=255.0).contains(&num(1)) {
                    return Err(format!(
                        "PWM占空比须为 0 到 255，实际 {}", num(1)));
                }
                vars.insert(format!("__hw_pin_{key}_pwm"), args[1].clone());
                Ok(Value::None)
            }
            "hw_pwm_frequency" => {
                vars.insert(format!("__hw_pin_{key}_pwm_hz"),
                            args[1].clone());
                Ok(Value::None)
            }
            "hw_serial_init" => {
                vars.insert(format!("__hw_serial_{key}_baud"),
                            args[1].clone());
                vars.entry(format!("__hw_serial_{key}_queue"))
                    .or_insert_with(|| Value::Str(String::new()));
                Ok(Value::None)
            }
            "hw_serial_write" => {
                let qkey = format!("__hw_serial_{key}_queue");
                let old = vars.get(&qkey).map(|v| v.display())
                    .unwrap_or_default();
                vars.insert(qkey, Value::Str(
                    format!("{old}{}", args[1].display())));
                Ok(Value::None)
            }
            "hw_serial_available" => Ok(Value::Num(
                vars.get(&format!("__hw_serial_{key}_queue"))
                    .map(|v| v.display().chars().count() as f64)
                    .unwrap_or(0.0))),
            "hw_serial_read" => {
                let qkey = format!("__hw_serial_{key}_queue");
                let old = vars.get(&qkey).map(|v| v.display())
                    .unwrap_or_default();
                vars.insert(qkey, Value::Str(String::new()));
                Ok(Value::Str(old))
            }
            "hw_i2c_init" => {
                vars.insert(format!("__hw_i2c_{key}_hz"), args[1].clone());
                Ok(Value::None)
            }
            "hw_i2c_write" => {
                vars.insert(format!("__hw_i2c_{key}_{}_{}",
                                    num(1), num(2)), args[3].clone());
                let akey = format!("__hw_i2c_{key}_addrs");
                let mut addrs = match vars.get(&akey) {
                    Some(Value::List(items)) => items.clone(),
                    _ => Vec::new(),
                };
                if !addrs.contains(&args[1]) { addrs.push(args[1].clone()); }
                vars.insert(akey, Value::List(addrs));
                Ok(Value::None)
            }
            "hw_i2c_read" => Ok(Value::Num(
                vars.get(&format!("__hw_i2c_{key}_{}_{}", num(1), num(2)))
                    .and_then(|v| v.as_num()).unwrap_or(0.0))),
            "hw_i2c_scan" => Ok(vars.get(&format!("__hw_i2c_{key}_addrs"))
                .cloned().unwrap_or_else(|| Value::List(Vec::new()))),
            "hw_spi_init" => {
                vars.insert(format!("__hw_spi_{key}_hz"), args[1].clone());
                Ok(Value::None)
            }
            "hw_spi_write" => {
                vars.insert(format!("__hw_spi_{key}_tx"), args[1].clone());
                Ok(Value::None)
            }
            // SPI 传输模拟接收字节固定 0（非真机数据）
            "hw_spi_transfer" => {
                vars.insert(format!("__hw_spi_{key}_tx"), args[1].clone());
                Ok(Value::Num(0.0))
            }
            "hw_delay_ms" | "hw_delay_us" => {
                if num(0) < 0.0 {
                    return Err(format!("延时不能为负数，实际 {}", num(0)));
                }
                Ok(Value::None)
            }
            "hw_interrupt_enable" => {
                vars.insert(format!("__hw_irq_{key}_trigger"),
                            args[1].clone());
                vars.insert(format!("__hw_irq_{key}_flag"),
                            Value::Bool(false));
                Ok(Value::None)
            }
            "hw_interrupt_disable" => {
                vars.remove(&format!("__hw_irq_{key}_trigger"));
                vars.remove(&format!("__hw_irq_{key}_flag"));
                Ok(Value::None)
            }
            "hw_interrupt_triggered" => Ok(Value::Bool(matches!(
                vars.get(&format!("__hw_irq_{key}_flag")),
                Some(Value::Bool(true))))),
            "hw_interrupt_clear" => {
                vars.insert(format!("__hw_irq_{key}_flag"),
                            Value::Bool(false));
                Ok(Value::None)
            }
            "hw_timer_start" => {
                vars.insert(format!("__hw_timer_{key}_period"),
                            args[1].clone());
                vars.insert(format!("__hw_timer_{key}_start"),
                            Value::Num(now_ms()));
                Ok(Value::None)
            }
            "hw_timer_stop" => {
                vars.remove(&format!("__hw_timer_{key}_start"));
                Ok(Value::None)
            }
            "hw_timer_read" => Ok(Value::Num(
                vars.get(&format!("__hw_timer_{key}_start"))
                    .and_then(|v| v.as_num())
                    .map(|start| (now_ms() - start).max(0.0))
                    .unwrap_or(0.0))),
            "hw_millis" | "hw_micros" => {
                let start = vars.entry("__hw_trial_start_ms".into())
                    .or_insert_with(|| Value::Num(now_ms()))
                    .as_num().unwrap_or_else(now_ms);
                let elapsed = (now_ms() - start).max(0.0);
                Ok(Value::Num(if self.kind == "hw_micros" {
                    elapsed * 1000.0
                } else { elapsed }))
            }
            _ => Err(format!("未知硬件积木 {}", self.kind)),
        }
    }
    /// 参数求值：嵌入表达式优先，否则解析 value 文本（数字/变量/字符串/布尔）
    pub(crate) fn eval_param(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                  modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        match &self.input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(&self.value, vars),
        }
    }
    pub(crate) fn eval_param_num(&self, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize) -> Result<f64, String> {
        self.eval_param(vars, out, modules, depth)?
            .as_num().ok_or_else(|| "空值：参数不是数值".to_string())
    }
    /// 双槽左/右操作数求值
    pub(crate) fn eval_side(&self, left: bool, vars: &mut HashMap<String, Value>,
                 out: &mut Vec<String>, modules: &HashMap<String, Block>,
                 depth: usize) -> Result<Value, String> {
        let (input, text) = if left {
            (&self.input, &self.left_text)
        } else {
            (&self.input2, &self.right_text)
        };
        match input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(text, vars),
        }
    }
    pub(crate) fn eval_expr(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                 modules: &HashMap<String, Block>, depth: usize)
        -> Result<Value, String> {
        if self.kind == "hw_pin" {
            // 引脚块：D13 -> 13，A0 -> 14（与数字口同一状态键）；
            // 自定义引脚（GPIO21/PA5/38 等其它主板命名）按归一标识
            return match Self::hw_pin_number(&self.value) {
                Some(n) => Ok(Value::Num(n as f64)),
                None => match Self::hw_custom_pin(&self.value) {
                    Some(pin) => Ok(Value::Str(pin)),
                    None => Err(format!(
                        "引脚编号不合法：{}（可下拉选或自定义如 GPIO21/PA5/38）",
                        self.value)),
                },
            };
        }
        if self.hw_spec().is_some() {
            return self.hw_eval(vars, out, modules, depth);
        }
        if let Some(def) = ext_block_def(&self.kind) {
            // 摇杆引脚真校验（模拟值明说，非真机数据）：
            // 槽内嵌表达式时求值后校验引脚标识
            if ext_default_pin(&self.kind).is_some() {
                if let Some(e) = &self.input {
                    let v = e.eval_expr(vars, out, modules, depth)?;
                    let ok = match &v {
                        Value::Num(n) => *n >= 0.0
                            && n.fract() == 0.0,
                        Value::Str(t) =>
                            Self::hw_pin_key(t).is_some(),
                        _ => false,
                    };
                    if !ok {
                        return Err(format!(
                            "引脚「{}」不合法，可填数字/D13/A0/GPIO21 等",
                            v.display()));
                    }
                } else {
                    self.validate_ext_pin()?;
                }
            }
            return match def.sim {
                Some(v) if def.bool_expr => Ok(Value::Bool(v != 0.0)),
                Some(v) => Ok(Value::Num(v)),
                None => Err(format!(
                    "扩展积木「{}」没有模拟值，试运行无法求值", def.label)),
            };
        }
        if self.kind.starts_with("ext_") {
            return Err(format!(
                "未知积木「{}」（{}），已删除或未导入，无法试运行",
                self.label, self.kind));
        }
        match self.kind.as_str() {
            "math_number" => py_number_value(&self.value)
                .map(Value::Num)
                .ok_or_else(|| "空值：数字未填写".to_string()),
            "var_get" => vars.get(self.var()).cloned()
                .ok_or_else(|| format!("空值：变量 {} 未赋值", self.var())),
            "logic_true" => Ok(Value::Bool(true)),
            "logic_false" => Ok(Value::Bool(false)),
            "logic_bool" => Ok(Value::Bool(self.value.trim() != "假")),
            "compare" => self.eval_compare(vars, out, modules, depth).map(Value::Bool),
            "logic_and" | "logic_or" | "logic_op" => {
                // 短路求值：与的左假/或的左真时不求右（右空也不报错）
                let is_and = self.kind == "logic_and"
                    || (self.kind == "logic_op" && self.value.trim() != "或");
                let l = self.eval_bool_side(true, vars, out, modules, depth)?;
                if is_and && !l { return Ok(Value::Bool(false)); }
                if !is_and && l { return Ok(Value::Bool(true)); }
                self.eval_bool_side(false, vars, out, modules, depth).map(Value::Bool)
            }
            "logic_not" => Ok(Value::Bool(
                !self.eval_bool_operand(vars, out, modules, depth)?)),
            "math_add" | "math_sub" | "math_mul" | "math_div" | "math_mod"
            | "math_arith" => {
                let l = self.eval_side(true, vars, out, modules, depth)?;
                let r = self.eval_side(false, vars, out, modules, depth)?;
                if self.op_display() == "+" {
                    match (&l, &r) {
                        (Value::Str(a), Value::Str(b)) =>
                            return Ok(Value::Str(format!("{a}{b}"))),
                        (Value::List(a), Value::List(b)) => {
                            let mut v = a.clone(); v.extend(b.clone());
                            return Ok(Value::List(v));
                        }
                        _ => {}
                    }
                }
                if self.op_display() == "*" {
                    // 列表/文本重复：[True] * (n+1)、"ab" * 3
                    let rep = |items: &Vec<Value>, n: f64| {
                        let mut v = Vec::new();
                        for _ in 0..(n as i64).max(0) { v.extend(items.clone()); }
                        Value::List(v)
                    };
                    match (&l, &r) {
                        (Value::List(a), Value::Num(n)) => return Ok(rep(a, *n)),
                        (Value::Num(n), Value::List(a)) => return Ok(rep(a, *n)),
                        (Value::Str(a), Value::Num(n)) => return Ok(
                            Value::Str(a.repeat((*n as i64).max(0) as usize))),
                        (Value::Num(n), Value::Str(a)) => return Ok(
                            Value::Str(a.repeat((*n as i64).max(0) as usize))),
                        _ => {}
                    }
                }
                // 元组拼接/重复、集合运算、字符串 % 格式化
                match (self.op_display(), &l, &r) {
                    ("+", Value::Tuple(a), Value::Tuple(b)) => {
                        let mut v = a.clone(); v.extend(b.clone());
                        return Ok(Value::Tuple(v));
                    }
                    ("*", Value::Tuple(a), Value::Num(n))
                    | ("*", Value::Num(n), Value::Tuple(a)) => {
                        let mut v = Vec::new();
                        for _ in 0..(*n as i64).max(0) { v.extend(a.clone()); }
                        return Ok(Value::Tuple(v));
                    }
                    ("|", Value::Set(a), Value::Set(b)) => {
                        let mut v = a.clone();
                        for x in b { if !v.contains(x) { v.push(x.clone()); } }
                        return Ok(Value::Set(v));
                    }
                    ("&", Value::Set(a), Value::Set(b)) =>
                        return Ok(Value::Set(a.iter()
                            .filter(|x| b.contains(x)).cloned().collect())),
                    ("-", Value::Set(a), Value::Set(b)) =>
                        return Ok(Value::Set(a.iter()
                            .filter(|x| !b.contains(x)).cloned().collect())),
                    ("^", Value::Set(a), Value::Set(b)) => {
                        let mut v: Vec<Value> = a.iter()
                            .filter(|x| !b.contains(x)).cloned().collect();
                        v.extend(b.iter().filter(|x| !a.contains(x)).cloned());
                        return Ok(Value::Set(v));
                    }
                    ("%", Value::Str(fmt), _) =>
                        return py_percent_format(fmt, &r),
                    _ => {}
                }
                let (a, b) = (l.as_num(), r.as_num());
                let (a, b) = match (a, b) {
                    (Some(a), Some(b)) => (a, b),
                    _ => return Err("空值：四则运算操作数不是数值".into()),
                };
                match self.op_display() {
                    "+" => Ok(Value::Num(a + b)),
                    "-" => Ok(Value::Num(a - b)),
                    "*" => Ok(Value::Num(a * b)),
                    "/" if b == 0.0 => Err("除零错误：除数不能为 0".into()),
                    "/" => Ok(Value::Num(a / b)),
                    "%" if b == 0.0 => Err("除零错误：取余的除数不能为 0".into()),
                    "%" => Ok(Value::Num(a - (a / b).floor() * b)),
                    "**" => Ok(Value::Num(a.powf(b))),
                    "//" if b == 0.0 => Err("除零错误：整除的除数不能为 0".into()),
                    "//" => Ok(Value::Num((a / b).floor())),
                    "&" => Ok(Value::Num(((a as i64) & (b as i64)) as f64)),
                    "|" => Ok(Value::Num(((a as i64) | (b as i64)) as f64)),
                    "^" => Ok(Value::Num(((a as i64) ^ (b as i64)) as f64)),
                    "<<" => Ok(Value::Num(((a as i64) << (b as i64).clamp(0, 62)) as f64)),
                    ">>" => Ok(Value::Num(((a as i64) >> (b as i64).clamp(0, 62)) as f64)),
                    _ => Ok(Value::Num(a.rem_euclid(b))),
                }
            }
            "math_abs" | "math_floor" | "math_func" | "math_round" => {
                let v = self.eval_operand(vars, out, modules, depth)?;
                let n = v.as_num()
                    .ok_or_else(|| "空值：操作数不是数值".to_string())?;
                let name = match self.kind.as_str() {
                    "math_abs" => "绝对值",
                    "math_floor" => "向下取整",
                    "math_round" => "四舍五入",
                    _ => self.value.trim(),
                };
                math_func_eval(name, n).map(Value::Num)
            }
            "text_join" => {
                let l = self.eval_side(true, vars, out, modules, depth)?;
                let r = self.eval_side(false, vars, out, modules, depth)?;
                Ok(Value::Str(format!("{}{}", l.display(), r.display())))
            }
            "text_char" => {
                let text = self.eval_side(true, vars, out, modules, depth)?
                    .display();
                let idx = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：字符位置不是数值".to_string())?
                    as i64;
                let chars: Vec<char> = text.chars().collect();
                if idx < 1 || idx as usize > chars.len() {
                    Err(format!("下标越界：第 {idx} 个字符不存在（共 {} 个）",
                                chars.len()))
                } else {
                    Ok(Value::Str(chars[idx as usize - 1].to_string()))
                }
            }
            "text_contains" => {
                let text = self.eval_side(true, vars, out, modules, depth)?
                    .display();
                let part = self.eval_side(false, vars, out, modules, depth)?
                    .display();
                Ok(Value::Bool(text.contains(&part)))
            }
            "text_len" => {
                match self.eval_operand(vars, out, modules, depth)? {
                    Value::Str(t) => Ok(Value::Num(t.chars().count() as f64)),
                    Value::List(items) | Value::Tuple(items)
                    | Value::Set(items) =>
                        Ok(Value::Num(items.len() as f64)),
                    v => Ok(Value::Num(v.display().chars().count() as f64)),
                }
            }
            "random" => {
                let l = self.eval_side(true, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：随机下限不是数值".to_string())? as i64;
                let r = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：随机上限不是数值".to_string())? as i64;
                if r < l { return Err("随机数范围错误：上限小于下限".into()); }
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64).unwrap_or(0);
                let span = (r - l + 1) as u64;
                Ok(Value::Num((l + (seed % span) as i64) as f64))
            }
            "range" => {
                let l = self.eval_side(true, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：范围起点不是数值".to_string())? as i64;
                let r = self.eval_side(false, vars, out, modules, depth)?
                    .as_num().ok_or_else(|| "空值：范围终点不是数值".to_string())? as i64;
                if (r - l).abs() > 10000 {
                    return Err("范围过大：最多 10000 个数".into());
                }
                // 与生成代码 range(l, r+1) 一致：起点大于终点为空
                let items: Vec<Value> = if l <= r {
                    (l..=r).map(|n| Value::Num(n as f64)).collect()
                } else { Vec::new() };
                Ok(Value::List(items))
            }
            "list_create" | "tuple_create" => {
                let mut items = Vec::new();
                for part in split_args(&self.value) {
                    if let Some(star) = part.trim().strip_prefix('*') {
                        let v = py_expr(star.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)?;
                        items.extend(py_iter_items(v)?);
                        continue;
                    }
                    // 元素可为任意表达式（嵌套列表/运算/调用），简单值走原路
                    let v = match py_expr(&part, 0) {
                        Ok(b) => b.eval_expr(vars, out, modules, depth)?,
                        Err(_) => parse_value_text(&part, vars)?,
                    };
                    items.push(v);
                }
                if self.kind == "tuple_create" {
                    Ok(Value::Tuple(items))
                } else { Ok(Value::List(items)) }
            }
            "list_get" => {
                let list = self.eval_side(true, vars, out, modules, depth)?;
                let key = self.eval_side(false, vars, out, modules, depth)?;
                if let Value::Dict(pairs) = &list {
                    return pairs.iter().find(|(k, _)| *k == key)
                        .map(|(_, v)| if v.is_cycle_ref() {
                            list.clone()
                        } else { v.clone() })
                        .ok_or_else(|| format!("键不存在：{}", key.display()));
                }
                let idx = key.as_num()
                    .ok_or_else(|| "空值：下标不是数值".to_string())? as i64;
                let py = self.value.trim() == "py";
                match list {
                    Value::List(items) | Value::Tuple(items) => {
                        let i = if py {
                            if idx < 0 { idx + items.len() as i64 } else { idx }
                        } else { idx - 1 };
                        if i < 0 || i as usize >= items.len() {
                            Err(format!("下标越界：下标 {idx} 不存在（共 {} 项）",
                                        items.len()))
                        } else if items[i as usize].is_cycle_ref() {
                            Ok(Value::List(items.clone()))
                        } else {
                            Ok(items[i as usize].clone())
                        }
                    }
                    Value::Str(t) => {
                        let chars: Vec<char> = t.chars().collect();
                        let i = if py {
                            if idx < 0 { idx + chars.len() as i64 } else { idx }
                        } else { idx - 1 };
                        if i < 0 || i as usize >= chars.len() {
                            Err(format!("下标越界：下标 {idx} 不存在"))
                        } else {
                            Ok(Value::Str(chars[i as usize].to_string()))
                        }
                    }
                    _ => Err("空值：取项对象不是列表".into()),
                }
            }
            "list_len" => {
                let operand = self.eval_operand(vars, out, modules, depth)?;
                if let Value::Object(class, _) = &operand {
                    if find_method(class, "__len__", modules, 0).is_some() {
                        let (ret, _) = call_method(
                            operand.clone(), class, "__len__",
                            Vec::new(), vars, out, modules, depth)?;
                        return Ok(ret);
                    }
                }
                match operand {
                    Value::List(items) | Value::Tuple(items)
                    | Value::Set(items) =>
                        Ok(Value::Num(items.len() as f64)),
                    Value::Dict(pairs) => Ok(Value::Num(pairs.len() as f64)),
                    Value::Str(t) => Ok(Value::Num(t.chars().count() as f64)),
                    _ => Err("空值：长度对象不是列表或文本".into()),
                }
            }
            "py_open" => {
                let args = split_args(&self.value);
                if args.is_empty() || args.len() > 2 {
                    return Err("open 需要文件名和可选模式".into());
                }
                let path = py_expr(&args[0], 0)?
                    .eval_expr(vars, out, modules, depth)?.display();
                let mode = if args.len() == 2 {
                    py_expr(&args[1], 0)?
                        .eval_expr(vars, out, modules, depth)?.display()
                } else { "r".to_string() };
                py_open_virtual(&path, &mode)
            }
            "py_none" => Ok(Value::None),
            "py_walrus" => {
                let v = match &self.input {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.value, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                vars.insert(self.var().to_string(), v.clone());
                Ok(v)
            }
            "dict_create" => {
                let mut pairs: Vec<(Value, Value)> = Vec::new();
                for part in split_args(&self.value) {
                    if let Some(star) = part.trim().strip_prefix("**") {
                        let other = py_expr(star.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)?;
                        if let Value::Dict(more) = other {
                            for (k, v) in more {
                                if let Some(slot) = pairs.iter_mut()
                                    .find(|(ek, _)| *ek == k) {
                                    slot.1 = v;
                                } else { pairs.push((k, v)); }
                            }
                        } else {
                            return Err("字典展开对象不是字典".into());
                        }
                        continue;
                    }
                    let colon = py_find_top_char(&part, ':')
                        .ok_or("字典项缺少冒号")?;
                    let k = py_expr(part[..colon].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    let v = py_expr(part[colon + 1..].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    if let Some(slot) = pairs.iter_mut().find(|(ek, _)| *ek == k) {
                        slot.1 = v;
                    } else {
                        pairs.push((k, v));
                    }
                }
                Ok(Value::Dict(pairs))
            }
            "dict_comp" => {
                let iter = match &self.input2 {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let names: Vec<String> = split_args(&self.left_text);
                let saved: Vec<(String, Option<Value>)> = names.iter()
                    .map(|n| (n.clone(), vars.get(n).cloned())).collect();
                let colon = py_find_top_char(&self.value, ':')
                    .ok_or("字典推导缺少冒号")?;
                let (k_text, v_text) = (self.value[..colon].trim().to_string(),
                                        self.value[colon + 1..].trim().to_string());
                let mut pairs: Vec<(Value, Value)> = Vec::new();
                let mut comp_err: Option<String> = None;
                for item in py_iter_items(iter)? {
                    if let Err(e) = py_unpack_into(&names, item, vars) {
                        comp_err = Some(e); break;
                    }
                    if let Some(cond) = &self.body {
                        match cond.eval_as_bool(vars, out, modules, depth) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(e) => { comp_err = Some(e); break; }
                        }
                    }
                    let kv = py_expr(&k_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    let vv = py_expr(&v_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    match (kv, vv) {
                        (Ok(k), Ok(v)) => {
                            if let Some(slot) = pairs.iter_mut()
                                .find(|(ek, _)| *ek == k) {
                                slot.1 = v;
                            } else { pairs.push((k, v)); }
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            comp_err = Some(e); break;
                        }
                    }
                }
                for (n, old) in saved {
                    match old {
                        Some(v) => { vars.insert(n, v); }
                        None => { vars.remove(&n); }
                    }
                }
                match comp_err {
                    Some(e) => Err(e),
                    None => Ok(Value::Dict(pairs)),
                }
            }
            "py_map" => {
                let iter = match &self.input {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let mut result = Vec::new();
                for item in py_iter_items(iter)? {
                    // filter(None, xs)：按真值过滤，不找名为 None 的模块
                    if self.label == "filter"
                        && self.value.trim() == "None" {
                        if py_truthy(&item) { result.push(item); }
                        continue;
                    }
                    let v = call_module(self.value.trim(), vec![(None, item.clone())],
                                        vars, out, modules, depth)?;
                    if self.label == "filter" {
                        if py_truthy(&v) { result.push(item); }
                    } else {
                        result.push(v);
                    }
                }
                Ok(Value::List(result))
            }
            "list_slice" => {
                let base = self.eval_operand(vars, out, modules, depth)?;
                let (start, stop, step) = py_slice_spec(&self.value,
                    vars, out, modules, depth)?;
                py_slice_value(base, start, stop, step)
            }
            "enumerate" => {
                let base = self.eval_operand(vars, out, modules, depth)?;
                let start = if self.value.trim().is_empty() { 0 } else {
                    py_expr(self.value.trim(), 0)?
                        .eval_expr(vars, out, modules, depth)?
                        .as_num().ok_or("空值：enumerate 起点不是数值")? as i64
                };
                let items = py_iter_items(base)?;
                Ok(Value::List(items.into_iter().enumerate().map(|(i, v)|
                    Value::List(vec![Value::Num((start + i as i64) as f64), v])
                ).collect()))
            }
            "py_zip" => {
                let mut cols: Vec<Vec<Value>> = Vec::new();
                for part in split_args(&self.value) {
                    let v = py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?;
                    cols.push(py_iter_items(v)?);
                }
                let n = cols.iter().map(|c| c.len()).min().unwrap_or(0);
                Ok(Value::List((0..n).map(|i| Value::List(
                    cols.iter().map(|c| c[i].clone()).collect())).collect()))
            }
            "py_range" => {
                let mut nums = Vec::new();
                for part in split_args(&self.value) {
                    nums.push(py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?
                        .as_num().ok_or("空值：range 参数不是数值")? as i64);
                }
                let (start, stop, step) = match nums.len() {
                    1 => (0, nums[0], 1),
                    2 => (nums[0], nums[1], 1),
                    3 => (nums[0], nums[1], nums[2]),
                    _ => return Err("range 参数个数不对".into()),
                };
                if step == 0 { return Err("range 步长不能为 0".into()); }
                let mut items = Vec::new();
                let mut i = start;
                while (step > 0 && i < stop) || (step < 0 && i > stop) {
                    items.push(Value::Num(i as f64));
                    i += step;
                    if items.len() > 10000 {
                        return Err("范围过大：最多 10000 个数".into());
                    }
                }
                Ok(Value::List(items))
            }
            "list_comp" => {
                let iter = match &self.input2 {
                    Some(e) => e.eval_expr(vars, out, modules, depth)?,
                    None => py_expr(&self.right_text, 0)?
                        .eval_expr(vars, out, modules, depth)?,
                };
                let names: Vec<String> = split_args(&self.left_text);
                // 保存同名旧变量，推导结束恢复（Python3 推导变量不外泄）
                let saved: Vec<(String, Option<Value>)> = names.iter()
                    .map(|n| (n.clone(), vars.get(n).cloned())).collect();
                let mut result = Vec::new();
                let mut comp_err: Option<String> = None;
                for item in py_iter_items(iter)? {
                    if let Err(e) = py_unpack_into(&names, item, vars) {
                        comp_err = Some(e); break;
                    }
                    if let Some(cond) = &self.body {
                        match cond.eval_as_bool(vars, out, modules, depth) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(e) => { comp_err = Some(e); break; }
                        }
                    }
                    let v = match &self.input {
                        Some(e) => e.eval_expr(vars, out, modules, depth),
                        None => py_expr(&self.value, 0)
                            .and_then(|b| b.eval_expr(vars, out, modules, depth)),
                    };
                    match v {
                        Ok(v) => result.push(v),
                        Err(e) => { comp_err = Some(e); break; }
                    }
                    if result.len() > 10000 {
                        comp_err = Some("列表推导结果过大".into()); break;
                    }
                }
                for (n, old) in saved {
                    match old {
                        Some(v) => { vars.insert(n, v); }
                        None => { vars.remove(&n); }
                    }
                }
                match comp_err {
                    Some(e) => Err(e),
                    None => Ok(Value::List(result)),
                }
            }
            "py_ternary" => {
                let cond = match &self.body {
                    Some(c) => c.eval_as_bool(vars, out, modules, depth)?,
                    None => return Err("空值：三元条件缺失".into()),
                };
                let pick = if cond { &self.input } else { &self.input2 };
                match pick {
                    Some(e) => e.eval_expr(vars, out, modules, depth),
                    None => Err("空值：三元分支缺失".into()),
                }
            }
            "py_convert" => {
                let v = if self.input.is_none() {
                    Value::None
                } else {
                    self.eval_operand(vars, out, modules, depth)?
                };
                match self.value.trim() {
                    "int" => match &v {
                        Value::Str(t) => t.trim().parse::<f64>()
                            .map(|n| Value::Num(n.trunc()))
                            .map_err(|_| format!("无法把文本「{t}」转成整数")),
                        _ => v.as_num().map(|n| Value::Num(n.trunc()))
                            .ok_or_else(|| "空值：int 操作数不是数值".to_string()),
                    },
                    "float" => match &v {
                        Value::Str(t) => t.trim().parse::<f64>().map(Value::Num)
                            .map_err(|_| format!("无法把文本「{t}」转成小数")),
                        _ => v.as_num().map(Value::Num)
                            .ok_or_else(|| "空值：float 操作数不是数值".to_string()),
                    },
                    "str" => Ok(Value::Str(v.display())),
                    "bool" => Ok(Value::Bool(py_truthy(&v))),
                    "list" => Ok(Value::List(py_iter_items(v)?)),
                    "tuple" => Ok(Value::Tuple(py_iter_items(v)?)),
                    "set" => {
                        let mut uniq: Vec<Value> = Vec::new();
                        for it in py_iter_items(v)? {
                            if !uniq.contains(&it) { uniq.push(it); }
                        }
                        Ok(Value::Set(uniq))
                    }
                    "dict" => match &v {
                        Value::Dict(pairs) => Ok(Value::Dict(pairs.clone())),
                        _ => {
                            let mut pairs: Vec<(Value, Value)> = Vec::new();
                            for item in py_iter_items(v.clone())? {
                                let kv = py_iter_items(item)?;
                                if kv.len() != 2 {
                                    return Err("dict 键值对须为二元组".into());
                                }
                                pairs.push((kv[0].clone(), kv[1].clone()));
                            }
                            Ok(Value::Dict(pairs))
                        }
                    },
                    "chr" => {
                        let n = v.as_num()
                            .ok_or("空值：chr 操作数不是数值")? as u32;
                        char::from_u32(n).map(|c| Value::Str(c.to_string()))
                            .ok_or_else(|| "chr 编码不合法".to_string())
                    }
                    "ord" => match &v {
                        Value::Str(t) if t.chars().count() == 1 =>
                            Ok(Value::Num(t.chars().next().unwrap() as u32 as f64)),
                        _ => Err("ord 需要单个字符".into()),
                    },
                    "bin" | "hex" | "oct" => {
                        let n = v.as_num()
                            .ok_or("空值：进制转换操作数不是数值")? as i64;
                        Ok(Value::Str(match self.value.trim() {
                            "bin" => format!("{n:#b}"),
                            "hex" => format!("{n:#x}"),
                            _ => format!("{n:#o}"),
                        }))
                    }
                    "type" => Ok(Value::Str(format!("<class '{}'>",
                        match &v {
                            Value::Num(n) if n.fract() == 0.0 => "int",
                            Value::Num(_) => "float",
                            Value::Bool(_) => "bool",
                            Value::Str(_) => "str",
                            Value::List(_) => "list",
                            Value::Tuple(_) => "tuple",
                            Value::Set(_) => "set",
                            Value::Dict(_) => "dict",
                            Value::Object(class, _) => class.as_str(),
                            Value::None => "NoneType",
                        }))),
                    "repr" => Ok(Value::Str(match &v {
                        Value::Str(t) => format!("'{t}'"),
                        other => other.display(),
                    })),
                    "format" => {
                        let spec = self.right_text.trim()
                            .trim_matches(|c| c == '"' || c == '\'');
                        py_format_value(&v, spec).map(Value::Str)
                    }
                    other if other.starts_with("isinstance:") => {
                        let ty = other["isinstance:".len()..].trim()
                            .trim_matches(|c| c == '(' || c == ')');
                        let hit = ty.split(',').any(|t| match t.trim() {
                            "int" => matches!(&v, Value::Num(n)
                                if n.fract() == 0.0) || matches!(&v, Value::Bool(_)),
                            "float" => matches!(&v, Value::Num(_)),
                            "str" => matches!(&v, Value::Str(_)),
                            "bool" => matches!(&v, Value::Bool(_)),
                            "list" => matches!(&v, Value::List(_)),
                            "tuple" => matches!(&v, Value::Tuple(_)),
                            "set" => matches!(&v, Value::Set(_)),
                            "dict" => matches!(&v, Value::Dict(_)),
                            "object" => true,
                            other => match &v {
                                Value::Object(class, _) =>
                                    is_instance_of(class, other,
                                                   modules, 0),
                                _ => false,
                            },
                        });
                        Ok(Value::Bool(hit))
                    }
                    "json_dumps" => Ok(Value::Str(py_json_dumps(&v))),
                    "json_loads" => {
                        let t = v.display();
                        let py = t.replace("true", "True")
                            .replace("false", "False")
                            .replace("null", "None");
                        py_expr(&py, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth))
                            .map_err(|e| format!("json 解析失败：{e}"))
                    }
                    "os_exists" => Ok(Value::Bool(VIRTUAL_FILES.with(|fs|
                        fs.borrow().contains_key(&v.display())))),
                    "os_listdir" => Ok(Value::List(VIRTUAL_FILES.with(|fs|
                        fs.borrow().keys()
                            .map(|k| Value::Str(k.clone())).collect()))),
                    "os_getcwd" => Ok(Value::Str(".".into())),
                    "random_choice" => {
                        let items = py_iter_items(v)?;
                        if items.is_empty() {
                            return Err("random.choice 空序列".into());
                        }
                        let seed = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos() as usize).unwrap_or(0);
                        Ok(items[seed % items.len()].clone())
                    }
                    // 常见库调用模拟：返回首参，无参为 None
                    other if other.starts_with("sim:") => Ok(v),
                    "counter" => {
                        let mut pairs: Vec<(Value, Value)> = Vec::new();
                        for item in py_iter_items(v)? {
                            if let Some(slot) = pairs.iter_mut()
                                .find(|(k, _)| *k == item) {
                                if let Value::Num(n) = &mut slot.1 {
                                    *n += 1.0;
                                }
                            } else {
                                pairs.push((item, Value::Num(1.0)));
                            }
                        }
                        Ok(Value::Dict(pairs))
                    }
                    _ => Err(format!("转换 {} 暂不支持", self.value)),
                }
            }
            "py_builtin" => {
                let v = self.eval_operand(vars, out, modules, depth)?;
                let items = py_iter_items(v)?;
                // value 编码：名[:rev][:key=函数名]（sorted/min/max）
                let raw = self.value.trim().to_string();
                let mut parts = raw.split(':');
                let base = parts.next().unwrap_or("").to_string();
                let mut rev = false;
                let mut key_fn: Option<String> = None;
                for p in parts {
                    if p == "rev" { rev = true; }
                    else if let Some(k) = p.strip_prefix("key=") {
                        key_fn = Some(k.to_string());
                    }
                }
                // key 函数逐项求比较键（内置 str/len 或用户模块）
                let mut keyed: Vec<(Value, Value)> = Vec::new();
                for it in &items {
                    let k = match &key_fn {
                        Some(f) => call_module(f,
                            vec![(None, it.clone())],
                            vars, out, modules, depth)?,
                        None => it.clone(),
                    };
                    keyed.push((k, it.clone()));
                }
                match base.as_str() {
                    "sum" => {
                        let mut total = if self.right_text.trim().is_empty() {
                            0.0
                        } else {
                            py_expr(self.right_text.trim(), 0)?
                                .eval_expr(vars, out, modules, depth)?
                                .as_num().ok_or("空值：sum 起点不是数值")?
                        };
                        for it in &items {
                            total += it.as_num()
                                .ok_or("空值：sum 元素不是数值")?;
                        }
                        Ok(Value::Num(total))
                    }
                    "min" | "max" => {
                        let mut best: Option<(Value, Value)> = None;
                        for (k, it) in keyed {
                            best = Some(match best {
                                None => (k, it),
                                Some((bk, b)) => {
                                    let less = match (k.as_num(),
                                                      bk.as_num()) {
                                        (Some(x), Some(y)) => x < y,
                                        _ => k.display() < bk.display(),
                                    };
                                    if (base == "min") == less {
                                        (k, it)
                                    } else { (bk, b) }
                                }
                            });
                        }
                        best.map(|(_, v)| v).ok_or_else(||
                            "空序列没有最小/最大值".to_string())
                    }
                    "sorted" => {
                        let mut v = keyed;
                        v.sort_by(|a, b| {
                            match (a.0.as_num(), b.0.as_num()) {
                                (Some(x), Some(y)) => x.partial_cmp(&y)
                                    .unwrap_or(std::cmp::Ordering::Equal),
                                _ => a.0.display().cmp(&b.0.display()),
                            }
                        });
                        if rev { v.reverse(); }
                        Ok(Value::List(
                            v.into_iter().map(|(_, it)| it).collect()))
                    }
                    "reversed" => {
                        let mut v = items; v.reverse();
                        Ok(Value::List(v))
                    }
                    "any" => Ok(Value::Bool(items.iter().any(py_truthy))),
                    "all" => Ok(Value::Bool(items.iter().all(py_truthy))),
                    _ => Err(format!("内置函数 {} 暂不支持", self.value)),
                }
            }
            // 通用内置函数：id/deepcopy/getattr/divmod/pow/iter/next/
            // eval/exec/dir/vars/globals/callable/hash/ascii/bytearray/
            // bytes/complex/frozenset/slice/memoryview/issubclass 等
            "py_call" => {
                let fname = self.value.trim().to_string();
                let arg_texts = split_args(&self.left_text);
                // 用户定义优先于内置：def deep_copy(obj, memo=None) 后
                // deep_copy(v, memo) 走用户模块，不被内置别名截胡
                if modules.contains_key(&fname)
                    || modules.contains_key(&format!("class:{fname}")) {
                    let mut call_args: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in &arg_texts {
                        let (kw, text) = match py_find_assign(part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        call_args.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    return call_module(&fname, call_args, vars, out,
                                       modules, depth);
                }
                let eval_arg = |i: usize,
                                    vars: &mut HashMap<String, Value>,
                                    out: &mut Vec<String>|
                    -> Result<Value, String> {
                    py_expr(arg_texts[i].trim(), 0)?
                        .eval_expr(vars, out, modules, depth)
                };
                let need = |lo: usize, hi: usize|
                    -> Result<(), String> {
                    if arg_texts.len() >= lo && arg_texts.len() <= hi {
                        Ok(())
                    } else {
                        Err(format!("{fname} 需要 {lo}~{hi} 个参数，实际 {} 个",
                                    arg_texts.len()))
                    }
                };
                match fname.as_str() {
                    "id" => {
                        need(1, 1)?;
                        // 变量/路径按名字稳定编号（同一变量多次 id 相同），
                        // 字面量按内容编号
                        let key = arg_texts[0].trim().to_string();
                        // 身份键 + 内容：同一变量多次 id 相同，
                        // 递归参数 obj 换了值 id 不同（memo 才能区分），
                        // c['self'] 与 c 身份键相同 id 相同，
                        // 深拷贝副本与原值变量不同 id 不同
                        let val = eval_arg(0, vars, out)?;
                        let ident = py_expr(&key, 0).ok()
                            .and_then(|b| b.identity_key(
                                vars, out, modules, depth))
                            .unwrap_or_else(|| format!("expr:{key}"));
                        let seed = format!("{ident}|{}", val.display());
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::
                            DefaultHasher::new();
                        seed.hash(&mut h);
                        Ok(Value::Num((h.finish() % 1_000_000_000)
                                      as f64))
                    }
                    "hash" => {
                        need(1, 1)?;
                        let v = eval_arg(0, vars, out)?;
                        if matches!(v, Value::List(_) | Value::Dict(_)
                                    | Value::Set(_)) {
                            return Err("unhashable type：列表/字典/集合不能 hash".into());
                        }
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::
                            DefaultHasher::new();
                        v.display().hash(&mut h);
                        Ok(Value::Num((h.finish() % 1_000_000_000)
                                      as f64))
                    }
                    // deepcopy/copy：Value 本身深克隆，改副本不影响原值
                    "deepcopy" | "deep_copy" | "copy"
                    | "copy.deepcopy" | "copy.copy" => {
                        // deepcopy(x, memo) 双参形式也接受（memo 忽略，
                        // Value 深克隆本身不共享子结构）
                        need(1, 2)?;
                        Ok(eval_arg(0, vars, out)?.clone())
                    }
                    "getattr" => {
                        need(2, 3)?;
                        let obj = eval_arg(0, vars, out)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        match obj.field(&attr) {
                            Some(v) => Ok(v),
                            None => {
                                if let Value::Object(class, _) = &obj {
                                    if let Some(v) = class_attr_value(
                                        class, &attr, vars, out,
                                        modules, depth) {
                                        return Ok(v);
                                    }
                                }
                                if arg_texts.len() == 3 {
                                    eval_arg(2, vars, out)
                                } else {
                                    Err(format!("对象没有属性 {attr}"))
                                }
                            }
                        }
                    }
                    "hasattr" => {
                        need(2, 2)?;
                        let obj = eval_arg(0, vars, out)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let hit = obj.field(&attr).is_some()
                            || match &obj {
                                Value::Object(class, _) =>
                                    class_attr_value(class, &attr, vars,
                                        out, modules, depth).is_some()
                                    || find_method(class, &attr,
                                        modules, 0).is_some(),
                                _ => false,
                            };
                        Ok(Value::Bool(hit))
                    }
                    "setattr" => {
                        need(3, 3)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let v = eval_arg(2, vars, out)?;
                        py_assign_path(
                            &format!("{}.{attr}",
                                     arg_texts[0].trim()),
                            v, vars, out, modules, depth)?;
                        Ok(Value::None)
                    }
                    "delattr" => {
                        need(2, 2)?;
                        let attr = eval_arg(1, vars, out)?.display();
                        let (root, segs) = py_path_segments(
                            arg_texts[0].trim(), vars, out, modules,
                            depth)?;
                        match py_container_mut(vars, &root, &segs)? {
                            Value::Object(_, fields) => {
                                fields.retain(|(k, _)| k != &attr);
                                Ok(Value::None)
                            }
                            _ => Err("delattr 需要对象".into()),
                        }
                    }
                    "callable" => {
                        need(1, 1)?;
                        let name = arg_texts[0].trim();
                        if py_is_ident(name) {
                            return Ok(Value::Bool(
                                modules.contains_key(name)
                                || modules.contains_key(
                                    &format!("class:{name}"))
                                || is_builtin_name(name)
                                || matches!(vars.get(name),
                                    Some(Value::Object(c, _))
                                    if find_method(c, "__call__",
                                        modules, 0).is_some())));
                        }
                        let v = eval_arg(0, vars, out)?;
                        Ok(Value::Bool(match &v {
                            Value::Object(c, _) => find_method(
                                c, "__call__", modules, 0).is_some(),
                            _ => false,
                        }))
                    }
                    "dir" => {
                        need(0, 1)?;
                        if arg_texts.is_empty() {
                            let mut names: Vec<Value> = vars.keys()
                                .filter(|k| !k.starts_with("__"))
                                .map(|k| Value::Str(k.clone()))
                                .collect();
                            names.sort_by(|a, b|
                                a.display().cmp(&b.display()));
                            return Ok(Value::List(names));
                        }
                        let obj = eval_arg(0, vars, out)?;
                        let mut names: Vec<String> = Vec::new();
                        if let Value::Object(class, fields) = &obj {
                            names.extend(fields.iter()
                                .map(|(k, _)| k.clone()));
                            let mut cls = vec![class.clone()];
                            cls.extend(class_bases(class, modules));
                            for c in cls {
                                for key in modules.keys() {
                                    if let Some(m) = key.strip_prefix(
                                        &format!("{c}.")) {
                                        names.push(m.to_string());
                                    }
                                }
                            }
                        }
                        names.sort();
                        names.dedup();
                        Ok(Value::List(names.into_iter()
                            .map(Value::Str).collect()))
                    }
                    "vars" | "globals" | "locals" => {
                        need(0, 1)?;
                        if fname == "vars" && arg_texts.len() == 1 {
                            let obj = eval_arg(0, vars, out)?;
                            return match obj {
                                Value::Object(_, fields) => Ok(
                                    Value::Dict(fields.into_iter()
                                        .map(|(k, v)|
                                            (Value::Str(k), v))
                                        .collect())),
                                _ => Err("vars 需要对象".into()),
                            };
                        }
                        let mut pairs: Vec<(Value, Value)> = vars.iter()
                            .filter(|(k, _)| !k.starts_with("__"))
                            .map(|(k, v)|
                                (Value::Str(k.clone()), v.clone()))
                            .collect();
                        pairs.sort_by(|a, b|
                            a.0.display().cmp(&b.0.display()));
                        Ok(Value::Dict(pairs))
                    }
                    "divmod" => {
                        need(2, 2)?;
                        let a = eval_arg(0, vars, out)?.as_num()
                            .ok_or("divmod 操作数不是数值")?;
                        let b = eval_arg(1, vars, out)?.as_num()
                            .ok_or("divmod 操作数不是数值")?;
                        if b == 0.0 {
                            return Err("divmod 除数不能为 0".into());
                        }
                        Ok(Value::Tuple(vec![
                            Value::Num((a / b).floor()),
                            Value::Num(a - (a / b).floor() * b)]))
                    }
                    "pow" => {
                        need(2, 3)?;
                        let a = eval_arg(0, vars, out)?.as_num()
                            .ok_or("pow 操作数不是数值")?;
                        let b = eval_arg(1, vars, out)?.as_num()
                            .ok_or("pow 操作数不是数值")?;
                        let r = a.powf(b);
                        if arg_texts.len() == 3 {
                            let m = eval_arg(2, vars, out)?.as_num()
                                .ok_or("pow 模数不是数值")?;
                            if m == 0.0 {
                                return Err("pow 模数不能为 0".into());
                            }
                            Ok(Value::Num(r % m))
                        } else {
                            Ok(Value::Num(r))
                        }
                    }
                    "ascii" => {
                        need(1, 1)?;
                        let v = eval_arg(0, vars, out)?;
                        let text = match &v {
                            Value::Str(t) => format!("'{t}'"),
                            _ => v.display(),
                        };
                        Ok(Value::Str(text.chars().map(|c|
                            if c.is_ascii() { c.to_string() }
                            else { format!("\\u{:04x}", c as u32) })
                            .collect()))
                    }
                    "bytearray" | "bytes" | "memoryview" => {
                        need(0, 2)?;
                        if arg_texts.is_empty() {
                            return Ok(Value::List(Vec::new()));
                        }
                        match eval_arg(0, vars, out)? {
                            Value::Str(t) => Ok(Value::List(
                                t.bytes().map(|b|
                                    Value::Num(b as f64)).collect())),
                            Value::Num(n) => Ok(Value::List(
                                vec![Value::Num(0.0);
                                     (n as usize).min(10000)])),
                            v => Ok(Value::List(py_iter_items(v)?)),
                        }
                    }
                    "complex" => {
                        need(0, 2)?;
                        let (re, im) = if arg_texts.is_empty() {
                            (0.0, 0.0)
                        } else if arg_texts.len() == 1 {
                            match eval_arg(0, vars, out)? {
                                Value::Num(n) => (n, 0.0),
                                Value::Str(t) => {
                                    let t = t.trim().trim_end_matches('j');
                                    match t.split_once('+') {
                                        Some((a, b)) => (
                                            a.trim().parse().unwrap_or(0.0),
                                            b.trim().parse().unwrap_or(0.0)),
                                        None => (t.parse().unwrap_or(0.0),
                                                 0.0),
                                    }
                                }
                                _ => return Err(
                                    "complex 参数不合法".into()),
                            }
                        } else {
                            (eval_arg(0, vars, out)?.as_num()
                                .ok_or("complex 实部不是数值")?,
                             eval_arg(1, vars, out)?.as_num()
                                .ok_or("complex 虚部不是数值")?)
                        };
                        Ok(Value::Object("complex".into(), vec![
                            ("real".into(), Value::Num(re)),
                            ("imag".into(), Value::Num(im))]))
                    }
                    "frozenset" => {
                        need(0, 1)?;
                        if arg_texts.is_empty() {
                            return Ok(Value::Set(Vec::new()));
                        }
                        let mut uniq: Vec<Value> = Vec::new();
                        for it in py_iter_items(
                            eval_arg(0, vars, out)?)? {
                            if !uniq.contains(&it) { uniq.push(it); }
                        }
                        Ok(Value::Set(uniq))
                    }
                    "slice" => {
                        need(1, 3)?;
                        let mut parts = Vec::new();
                        for i in 0..arg_texts.len() {
                            parts.push(eval_arg(i, vars, out)?);
                        }
                        Ok(Value::Tuple(parts))
                    }
                    "iter" => {
                        need(1, 1)?;
                        let items = py_iter_items(
                            eval_arg(0, vars, out)?)?;
                        Ok(Value::Object("__iterator".into(), vec![
                            ("items".into(), Value::List(items)),
                            ("index".into(), Value::Num(0.0))]))
                    }
                    "next" => {
                        need(1, 2)?;
                        let it = eval_arg(0, vars, out)?;
                        let (items, index) = match &it {
                            Value::Object(c, _) if c == "__iterator" => (
                                it.field("items").unwrap_or(
                                    Value::List(Vec::new())),
                                it.field("index")
                                    .and_then(|v| v.as_num())
                                    .unwrap_or(0.0) as usize),
                            _ => return Err(
                                "next 需要 iter() 得到的迭代器".into()),
                        };
                        let list = py_iter_items(items)?;
                        if index >= list.len() {
                            if arg_texts.len() == 2 {
                                return eval_arg(1, vars, out);
                            }
                            return Err("StopIteration：迭代器已取完"
                                .into());
                        }
                        let value = list[index].clone();
                        // 写回推进后的迭代器（变量路径时）
                        let mut new_it = it.clone();
                        let _ = new_it.set_field("index",
                            Value::Num((index + 1) as f64));
                        let _ = py_assign_path(
                            arg_texts[0].trim(), new_it, vars, out,
                            modules, depth);
                        Ok(value)
                    }
                    "eval" => {
                        need(1, 1)?;
                        let code = eval_arg(0, vars, out)?.display();
                        py_expr(code.trim(), 0)?
                            .eval_expr(vars, out, modules, depth)
                    }
                    "exec" => {
                        need(1, 1)?;
                        let code = eval_arg(0, vars, out)?.display();
                        let (chain, _, _) =
                            parse_python_to_blocks(&code)?;
                        let mut merged = modules.clone();
                        collect_modules(&chain, &mut merged);
                        chain.run(vars, out, &merged, depth, 0, 0);
                        Ok(Value::None)
                    }
                    "compile" => {
                        need(1, 3)?;
                        eval_arg(0, vars, out)
                    }
                    "help" => {
                        need(0, 1)?;
                        Ok(Value::Str(
                            "积木试运行内置函数：print/len/range/abs/round/\
                             int/float/str/list/dict/set/tuple/sum/min/max/\
                             sorted/reversed/enumerate/zip/map/filter/id/\
                             deepcopy/getattr/setattr/hasattr/divmod/pow/\
                             iter/next/eval/exec/dir/vars/callable/hash/\
                             ascii/bytearray/bytes/complex/frozenset/\
                             slice/isinstance/type/repr/format/chr/ord/\
                             bin/hex/oct/input/open".into()))
                    }
                    "breakpoint" => Ok(Value::None),
                    "issubclass" => {
                        need(2, 2)?;
                        let a = arg_texts[0].trim();
                        let b = arg_texts[1].trim()
                            .trim_matches(|c| c == '(' || c == ')');
                        Ok(Value::Bool(b.split(',').any(|t|
                            is_instance_of(a, t.trim(), modules, 0))))
                    }
                    "staticmethod" | "classmethod" | "property" => {
                        need(1, 1)?;
                        let name = arg_texts[0].trim();
                        if py_is_ident(name) {
                            Ok(Value::Str(name.to_string()))
                        } else {
                            eval_arg(0, vars, out)
                        }
                    }
                    "print" => {
                        let mut parts = Vec::new();
                        for i in 0..arg_texts.len() {
                            parts.push(eval_arg(i, vars, out)?
                                .display());
                        }
                        out.push(parts.join(" "));
                        Ok(Value::None)
                    }
                    "object" => {
                        need(0, 0)?;
                        Ok(Value::Object("object".into(), Vec::new()))
                    }
                    "__import__" => {
                        need(1, 1)?;
                        let name = eval_arg(0, vars, out)?.display();
                        if py_is_common_module(
                            name.split('.').next().unwrap_or("")) {
                            Ok(Value::Object(
                                format!("module:{name}"), Vec::new()))
                        } else {
                            Err(format!("模块 {name} 暂不支持导入"))
                        }
                    }
                    "aiter" | "anext" => Err(format!(
                        "{fname} 是异步内置，试运行暂不支持")),
                    _ => Err(format!("内置函数 {fname} 暂不支持")),
                }
            }
            "attr_get" => {
                let attr = self.value.trim().to_string();
                // 类名.属性：类属性（实例不存在时）
                let base_text = self.left_text.trim().to_string();
                if py_is_ident(&base_text)
                    && modules.contains_key(&format!("class:{base_text}"))
                    && !vars.contains_key(&base_text) {
                    return class_attr_value(&base_text, &attr, vars, out,
                                            modules, depth)
                        .ok_or_else(|| format!(
                            "类 {base_text} 没有属性 {attr}"));
                }
                let base = self.eval_operand(vars, out, modules, depth)?;
                match &base {
                    Value::Object(class, _) => {
                        if let Some(v) = base.field(&attr) {
                            if v.is_cycle_ref() { Ok(base.clone()) }
                            else { Ok(v) }
                        } else if let Some(v) = class_attr_value(
                            class, &attr, vars, out, modules, depth) {
                            Ok(v)
                        } else {
                            Err(format!("对象 {class} 没有属性 {attr}"))
                        }
                    }
                    Value::Dict(pairs) => pairs.iter()
                        .find(|(k, _)| k.display() == attr)
                        .map(|(_, v)| v.clone())
                        .ok_or_else(|| format!("字典没有键 {attr}")),
                    _ => Err(format!("{} 没有属性 {attr}",
                                     base.display())),
                }
            }
            "py_method" => {
                // super().方法(args)：调父类方法，self 写回当前 self 变量
                if self.left_text.trim() == "super()" {
                    let cur_class = vars.get("__current_class")
                        .map(|v| v.display()).unwrap_or_default();
                    let self_name = vars.get("__current_self")
                        .map(|v| v.display())
                        .unwrap_or_else(|| "self".into());
                    let obj = vars.get(&self_name).cloned()
                        .ok_or_else(|| "super() 只能在方法里用"
                            .to_string())?;
                    let parent = class_bases(&cur_class, modules)
                        .into_iter().next()
                        .ok_or_else(|| format!(
                            "类 {cur_class} 没有父类，不能用 super()"))?;
                    let mut margs: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in split_args(&self.right_text) {
                        let (kw, text) = match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        margs.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    let (ret, new_obj) = call_method(
                        obj, &parent, self.value.trim(), margs,
                        vars, out, modules, depth)?;
                    vars.insert(self_name, new_obj);
                    return Ok(ret);
                }
                // 类名.方法(args)：静态/类方法，或显式传 self
                let base_text = self.left_text.trim().to_string();
                if py_is_ident(&base_text)
                    && modules.contains_key(&format!("class:{base_text}"))
                    && !vars.contains_key(&base_text)
                    && find_method(&base_text, self.value.trim(),
                                   modules, 0).is_some() {
                    let mut margs: Vec<(Option<String>, Value)> =
                        Vec::new();
                    for part in split_args(&self.right_text) {
                        let (kw, text) = match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) =>
                                (Some(part[..i].trim().to_string()),
                                 part[i + 1..].trim().to_string()),
                            _ => (None, part.clone()),
                        };
                        margs.push((kw, py_expr(&text, 0)?
                            .eval_expr(vars, out, modules, depth)?));
                    }
                    // 首参是实例则按实例方法调，否则静态方法
                    if let Some((None, Value::Object(class, _))) =
                        margs.first().cloned() {
                        let obj = margs.remove(0).1;
                        let (ret, new_obj) = call_method(
                            obj, &class, self.value.trim(), margs,
                            vars, out, modules, depth)?;
                        let _ = new_obj;
                        return Ok(ret);
                    }
                    let dummy = Value::Object(base_text.clone(),
                                              Vec::new());
                    // 静态方法首参非 self 不绑实例；类方法 cls 绑占位对象
                    let (ret, _) = call_method(
                        dummy, &base_text, self.value.trim(), margs,
                        vars, out, modules, depth)?;
                    return Ok(ret);
                }
                let base = self.eval_operand(vars, out, modules, depth)?;
                // 对象方法：obj.方法(args)，修改后的 self 写回原路径
                if let Value::Object(class, _) = &base {
                    let class = class.clone();
                    if find_method(&class, self.value.trim(),
                                   modules, 0).is_some() {
                        let mut margs: Vec<(Option<String>, Value)> =
                            Vec::new();
                        for part in split_args(&self.right_text) {
                            let (kw, text) =
                                match py_find_assign(&part, "=") {
                                    Some(i) if py_is_ident(
                                        part[..i].trim()) =>
                                        (Some(part[..i].trim()
                                            .to_string()),
                                         part[i + 1..].trim()
                                            .to_string()),
                                    _ => (None, part.clone()),
                                };
                            margs.push((kw, py_expr(&text, 0)?
                                .eval_expr(vars, out, modules, depth)?));
                        }
                        let (ret, new_obj) = call_method(
                            base, &class, self.value.trim(), margs,
                            vars, out, modules, depth)?;
                        // 写回：base 是变量/属性/下标路径时真更新原对象
                        let _ = py_assign_path(&base_text, new_obj, vars,
                                               out, modules, depth);
                        return Ok(ret);
                    }
                }
                if self.value.trim() == "format" {
                    let mut positional = Vec::new();
                    let mut named: Vec<(String, Value)> = Vec::new();
                    for part in split_args(&self.right_text) {
                        match py_find_assign(&part, "=") {
                            Some(i) if py_is_ident(part[..i].trim()) => {
                                let v = py_expr(part[i + 1..].trim(), 0)?
                                    .eval_expr(vars, out, modules, depth)?;
                                named.push((part[..i].trim().to_string(), v));
                            }
                            _ => positional.push(py_expr(&part, 0)?
                                .eval_expr(vars, out, modules, depth)?),
                        }
                    }
                    return py_str_format(&base.display(), &positional, &named)
                        .map(Value::Str);
                }
                let mut args = Vec::new();
                for part in split_args(&self.right_text) {
                    // sort(reverse=True) 表达式形式
                    if self.value.trim() == "sort"
                        && part.trim().starts_with("reverse=") {
                        args.push(Value::Bool(
                            part.trim().ends_with("True")));
                        continue;
                    }
                    args.push(py_expr(&part, 0)?
                        .eval_expr(vars, out, modules, depth)?);
                }
                // 修改型方法表达式形式：x.append(v)/self.items.append((1,2))/
                // a[0].append(v)/嵌套 append， 按路径真改原容器，返回 None
                // （pop/setdefault 返回取出的值，与 Python 一致）
                if matches!(self.value.trim(), "append" | "extend"
                    | "insert" | "remove" | "pop" | "clear" | "sort"
                    | "reverse" | "add" | "discard" | "update"
                    | "setdefault") {
                    // a.append(a) 表达式形式：循环引用标记占位
                    let mut args = args.clone();
                    if self.value.trim() == "append"
                        && self.right_text.trim() == base_text
                        && args.len() == 1
                        && matches!(args[0], Value::List(_)
                            | Value::Dict(_) | Value::Object(_, _)) {
                        args[0] = Value::cycle_marker_for(&args[0].clone());
                    }
                    if let Ok((root, segs)) = py_path_segments(
                        &base_text, vars, out, modules, depth) {
                        let container =
                            py_container_mut(vars, &root, &segs)?;
                        return py_container_method(
                            self.value.trim(), container, args);
                    }
                }
                py_method_eval(&self.value, base, args)
            }
            "text" => Ok(Value::Str(self.value.clone())),
            "input" => {
                let prompt = self.value.clone();
                let reply = TRIAL_IO.with(|io| {
                    let mut io = io.borrow_mut();
                    let (tx, rx) = io.as_mut()?;
                    tx.send(TrialEvent::Input {
                        prompt: prompt.clone(), output: out.clone(),
                    }).ok()?;
                    rx.recv().ok()
                });
                match reply {
                    Some(Some(text)) => {
                        out.push(format!("{prompt}{text}"));
                        Ok(Value::Str(text))
                    }
                    Some(None) => Err("试运行已取消输入".into()),
                    None => Err("试运行输入通道已关闭".into()),
                }
            }
            "module_call_expr" => {
                let args = self.eval_call_args(vars, out, modules, depth)?;
                call_module(self.var(), args, vars, out, modules, depth)
            }
            // 传感器模拟值（感知分类暂无积木，旧块保留）
            "ultrasonic" => Ok(Value::Num(30.0)),
            "line_sensor" => Ok(Value::Num(0.0)),
            "light_sensor" => Ok(Value::Num(500.0)),
            "button_sensor" => Ok(Value::Bool(false)),
            _ => parse_value_text(&self.value, vars),
        }
    }
    /// 单槽操作数求值（left_text/input）
    pub(crate) fn eval_operand(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<Value, String> {
        match &self.input {
            Some(e) => e.eval_expr(vars, out, modules, depth),
            None => parse_value_text(&self.left_text, vars),
        }
    }
    /// 布尔操作数：只接受比较/逻辑/真假/布尔变量，纯数字报错
    pub(crate) fn eval_bool_operand(&self, vars: &mut HashMap<String, Value>,
                         out: &mut Vec<String>, modules: &HashMap<String, Block>,
                         depth: usize) -> Result<bool, String> {
        match &self.input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(&self.left_text, vars),
        }
    }
    pub(crate) fn eval_bool_side(&self, left: bool, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize) -> Result<bool, String> {
        let (input, text) = if left {
            (&self.input, &self.left_text)
        } else {
            (&self.input2, &self.right_text)
        };
        match input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(text, vars),
        }
    }
    /// 把表达式当条件求值：数值类表达式报错，须用比较/逻辑
    pub(crate) fn eval_as_bool(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<bool, String> {
        if self.kind == "math_number" {
            return Err("条件不能是纯数字，须用比较或逻辑表达式".into());
        }
        // Python 真值：变量/列表/文本/字典按空与零判定
        Ok(py_truthy(&self.eval_expr(vars, out, modules, depth)?))
    }
    /// 身份键：变量（别名归一）/属性/下标路径的规范标识；
    /// 循环引用标记解析回父容器（c['self'] 的身份就是 c）
    pub(crate) fn identity_key(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>,
                    modules: &HashMap<String, Block>, depth: usize)
        -> Option<String> {
        match self.kind.as_str() {
            "var_get" => Some(format!("var:{}",
                canonical_var(self.var(), vars))),
            "py_none" => Some("none".into()),
            "attr_get" => {
                let base = self.input.as_deref()?;
                if !matches!(base.kind.as_str(),
                             "var_get" | "attr_get" | "list_get") {
                    return None;
                }
                let base_val = base.eval_expr(vars, out, modules, depth)
                    .ok()?;
                if let Some(v) = base_val.field(self.value.trim()) {
                    if v.is_cycle_ref() {
                        return base.identity_key(vars, out, modules, depth);
                    }
                }
                Some(format!("{}.{}",
                    base.identity_key(vars, out, modules, depth)?,
                    self.value.trim()))
            }
            "list_get" => {
                let base = self.input.as_deref()?;
                let key_expr = self.input2.as_deref()?;
                if !matches!(base.kind.as_str(),
                             "var_get" | "attr_get" | "list_get") {
                    return None;
                }
                let base_val = base.eval_expr(vars, out, modules, depth)
                    .ok()?;
                let key = key_expr.eval_expr(vars, out, modules, depth)
                    .ok()?;
                let raw = match &base_val {
                    Value::Dict(pairs) => pairs.iter()
                        .find(|(k, _)| *k == key).map(|(_, v)| v.clone()),
                    Value::List(items) | Value::Tuple(items) => {
                        let idx = key.as_num()? as i64;
                        let i = if idx < 0 {
                            idx + items.len() as i64
                        } else { idx };
                        if i < 0 || i as usize >= items.len() {
                            None
                        } else {
                            Some(items[i as usize].clone())
                        }
                    }
                    _ => None,
                };
                if raw.map(|v| v.is_cycle_ref()).unwrap_or(false) {
                    return base.identity_key(vars, out, modules, depth);
                }
                Some(format!("{}[{}]",
                    base.identity_key(vars, out, modules, depth)?,
                    key.display()))
            }
            _ => None,
        }
    }
    /// 比较求值：左右任一空值报错；文本只支持 ==/!= 与字典序
    pub(crate) fn eval_compare(&self, vars: &mut HashMap<String, Value>,
                    out: &mut Vec<String>, modules: &HashMap<String, Block>,
                    depth: usize) -> Result<bool, String> {
        let lv = self.eval_side(true, vars, out, modules, depth)?;
        let rv = self.eval_side(false, vars, out, modules, depth)?;
        if matches!(self.cmp_op(), "is" | "is not") {
            // 身份比较：同变量/别名/同路径/循环引用回父容器为同一对象；
            // 内容相等但不同变量的容器不是同一对象（c is not d）
            let left_owned;
            let left_expr: &Block = match &self.input {
                Some(e) => e,
                None => {
                    left_owned = py_expr(&self.left_text, 0)?;
                    &left_owned
                }
            };
            let right_owned;
            let right_expr: &Block = match &self.input2 {
                Some(e) => e,
                None => {
                    right_owned = py_expr(&self.right_text, 0)?;
                    &right_owned
                }
            };
            let lk = left_expr.identity_key(vars, out, modules, depth);
            let rk = right_expr.identity_key(vars, out, modules, depth);
            let same = match (&lk, &rk) {
                (Some(a), Some(b)) if a.starts_with("var:")
                    && b.starts_with("var:") => a == b,
                _ => match (&lv, &rv) {
                    (Value::None, Value::None) => true,
                    (Value::Bool(a), Value::Bool(b)) => a == b,
                    (Value::Num(a), Value::Num(b)) => a == b,
                    (Value::Str(a), Value::Str(b)) => a == b,
                    _ => false,
                },
            };
            return Ok(if self.cmp_op() == "is" { same } else { !same });
        }
        if matches!(self.cmp_op(), "in" | "not in") {
            let found = match &rv {
                Value::List(items) | Value::Tuple(items)
                | Value::Set(items) => items.contains(&lv),
                Value::Str(t) => t.contains(&lv.display()),
                Value::Dict(pairs) => pairs.iter().any(|(k, _)| *k == lv),
                _ => return Err("空值：in 右侧不是列表或文本".into()),
            };
            return Ok(if self.cmp_op() == "in" { found } else { !found });
        }
        if matches!(&lv, Value::None) || matches!(&rv, Value::None) {
            return Ok(match self.cmp_op() {
                "==" => lv == rv, "!=" => lv != rv,
                _ => return Err("None 只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::Dict(a), Value::Dict(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("字典只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::Set(a), Value::Set(b)) = (&lv, &rv) {
            let sub = a.iter().all(|x| b.contains(x));
            let sup = b.iter().all(|x| a.contains(x));
            return Ok(match self.cmp_op() {
                "==" => sub && sup, "!=" => !(sub && sup),
                "<=" => sub, ">=" => sup,
                "<" => sub && !sup, ">" => sup && !sub,
                _ => return Err("集合只支持 ==/!=/子集比较".into()),
            });
        }
        if let (Value::Tuple(a), Value::Tuple(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("元组只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::List(a), Value::List(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                _ => return Err("列表只支持 ==/!= 比较".into()),
            });
        }
        if let (Value::Str(a), Value::Str(b)) = (&lv, &rv) {
            return Ok(match self.cmp_op() {
                "==" => a == b, "!=" => a != b,
                "<=" => a <= b, ">=" => a >= b,
                ">" => a > b, _ => a < b,
            });
        }
        let (a, b) = match (lv.as_num(), rv.as_num()) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err("空值：比较操作数不是数值".into()),
        };
        Ok(match self.cmp_op() {
            "==" => a == b, "!=" => a != b,
            "<=" => a <= b, ">=" => a >= b,
            ">" => a > b, _ => a < b,
        })
    }
    /// 条件求值：空/纯数字/不完整都报错说明，不当假处理
    pub(crate) fn cond_result(&self, vars: &mut HashMap<String, Value>,
                   out: &mut Vec<String>, modules: &HashMap<String, Block>,
                   depth: usize) -> Result<bool, String> {
        match &self.input {
            Some(e) => e.eval_as_bool(vars, out, modules, depth),
            None => eval_cond_text(&self.value, vars),
        }
    }
    /// 调用参数求值：嵌入表达式为单个参数，否则 value 按逗号拆
    pub(crate) fn eval_call_args(&self, vars: &mut HashMap<String, Value>,
                      out: &mut Vec<String>, modules: &HashMap<String, Block>,
                      depth: usize)
        -> Result<Vec<(Option<String>, Value)>, String> {
        // module_call 语句槽在 value/input；module_call_expr 槽在 left_text/input
        if let Some(e) = &self.input {
            return Ok(vec![(None, e.eval_expr(vars, out, modules, depth)?)]);
        }
        let text = if self.kind == "module_call_expr" {
            &self.left_text
        } else {
            &self.value
        };
        let mut args = Vec::new();
        for part in split_args(text) {
            // 关键字参数 name=expr
            let (kw, expr_text) = match py_find_assign(&part, "=") {
                Some(i) if py_is_ident(part[..i].trim()) =>
                    (Some(part[..i].trim().to_string()),
                     part[i + 1..].trim().to_string()),
                _ => (None, part.clone()),
            };
            let v = match py_expr(&expr_text, 0) {
                Ok(b) => b.eval_expr(vars, out, modules, depth)?,
                Err(_) => parse_value_text(&expr_text, vars)?,
            };
            args.push((kw, v));
        }
        Ok(args)
    }
    /// 试运行真执行。loop_depth/fn_depth 用于 break/continue/return 合法性校验，
    /// 信号穿透嵌套传到最近循环/模块调用处。
    pub(crate) fn run(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
           modules: &HashMap<String, Block>, depth: usize,
           loop_depth: usize, fn_depth: usize) -> Flow {
        // 全局步数预算：嵌套循环/递归再深也不会卡死界面
        let steps = RUN_STEPS.fetch_add(1,
            std::sync::atomic::Ordering::Relaxed);
        if steps > 200_000 {
            if steps == 200_001 {
                out.push("错误：试运行步数超过 200000，已停止（可能死循环）".into());
            }
            return Flow::Error;
        }
        let out_before = out.len();
        let flow = match self.kind.as_str() {
            // 重复次数不设上限：只校验非负整数，填多少跑多少
            // （真死循环由全局步数预算兜底，见 run 开头）
            "repeat" => match self.eval_param_num(vars, out, modules, depth) {
                Ok(v) if !v.is_finite() || v.fract() != 0.0
                    || v < 0.0 => {
                    out.push(format!(
                        "错误：重复次数须为非负整数，实际 {v}"));
                    Flow::Error
                }
                Ok(v) => {
                    let mut flow = Flow::Normal;
                    // 腔里没积木时重复多少次都无效果，直接跳过，
                    // 免得天文数字次数空转
                    if let Some(b) = &self.body {
                        for _ in 0..(v as i64).max(0) {
                            match b.run(vars, out, modules, depth,
                                        loop_depth + 1, fn_depth) {
                                Flow::Break => break,
                                Flow::Continue | Flow::Normal => {}
                                ret @ (Flow::Return(_) | Flow::Error) => { flow = ret; break; }
                            }
                        }
                    }
                    flow
                }
                Err(e) => {
                    out.push(format!("错误：{e}（重复次数）"));
                    Flow::Normal
                }
            },
            "while" | "repeat_until" => {
                // 重复执行直到【条件】：条件为真停止、为假执行 body，
                // 次数不设上限。每轮计一步进全局步数预算：条件永远
                // 不变真且腔里没积木时也不会空转挂死后台线程，
                // 真死循环仍由步数预算停下报错
                let mut flow = Flow::Normal;
                loop {
                    let steps = RUN_STEPS.fetch_add(1,
                        std::sync::atomic::Ordering::Relaxed);
                    if steps > 200_000 {
                        if steps == 200_001 {
                            out.push("错误：试运行步数超过 200000，已停止（可能死循环）".into());
                        }
                        flow = Flow::Error;
                        break;
                    }
                    match self.cond_result(vars, out, modules, depth) {
                        Ok(true) => break,
                        Ok(false) => {
                            if let Some(b) = &self.body {
                                match b.run(vars, out, modules, depth,
                                            loop_depth + 1, fn_depth) {
                                    Flow::Break => break,
                                    Flow::Continue | Flow::Normal => {}
                                    ret @ (Flow::Return(_) | Flow::Error) => { flow = ret; break; }
                                }
                            }
                        }
                        Err(e) => {
                            out.push(format!("错误：{e}（重复执行直到条件）"));
                            break;
                        }
                    }
                }
                flow
            }
            "for_each" => {
                let var = self.left_text.trim().to_string();
                if var.is_empty() {
                    out.push("错误：空值：遍历变量名未填写".into());
                    Flow::Normal
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(Value::List(items) | Value::Tuple(items)
                        | Value::Set(items)) => {
                            let mut flow = Flow::Normal;
                            for item in items {
                                let names: Vec<String> = split_args(&var);
                                if let Err(e) = py_unpack_into(&names, item, vars) {
                                    out.push(format!("错误：{e}（遍历解包）"));
                                    flow = Flow::Error;
                                    break;
                                }
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_) | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(Value::Str(t)) => {
                            let mut flow = Flow::Normal;
                            for ch in t.chars() {
                                vars.insert(var.clone(),
                                            Value::Str(ch.to_string()));
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_) | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(v) if py_file_path(&v).is_some() => {
                            let content = py_file_content(
                                &py_file_path(&v).unwrap());
                            let mut flow = Flow::Normal;
                            for line in content.lines() {
                                vars.insert(var.clone(), Value::Str(
                                    format!("{line}\n")));
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_)
                                        | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(Value::Dict(pairs)) => {
                            let mut flow = Flow::Normal;
                            for (k, _) in pairs {
                                let names: Vec<String> = split_args(&var);
                                if let Err(e) = py_unpack_into(&names, k, vars) {
                                    out.push(format!("错误：{e}（遍历解包）"));
                                    flow = Flow::Error;
                                    break;
                                }
                                if let Some(b) = &self.body {
                                    match b.run(vars, out, modules, depth,
                                                loop_depth + 1, fn_depth) {
                                        Flow::Break => break,
                                        Flow::Continue | Flow::Normal => {}
                                        ret @ (Flow::Return(_) | Flow::Error) => {
                                            flow = ret; break;
                                        }
                                    }
                                }
                            }
                            flow
                        }
                        Ok(_) => {
                            out.push("错误：遍历对象不是列表/范围/文本/字典".into());
                            Flow::Normal
                        }
                        Err(e) => {
                            out.push(format!("错误：{e}（遍历对象）"));
                            Flow::Normal
                        }
                    }
                }
            }
            "if" => match self.cond_result(vars, out, modules, depth) {
                Ok(true) => self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth, loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal),
                Ok(false) => Flow::Normal,
                Err(e) => {
                    out.push(format!("错误：{e}（如果条件）"));
                    Flow::Normal
                }
            },
            "if_else" => match self.cond_result(vars, out, modules, depth) {
                Ok(true) => self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth, loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal),
                Ok(false) => self.run_else(vars, out, modules, depth,
                                            loop_depth, fn_depth),
                Err(e) => {
                    out.push(format!("错误：{e}（如果条件）"));
                    Flow::Normal
                }
            },
            "elif" => {
                out.push("错误：否则如果必须放在如果否则的否则分支里".into());
                Flow::Normal
            }
            "break" => {
                if loop_depth == 0 {
                    out.push("错误：跳出循环只能用在循环里面".into());
                    Flow::Normal
                } else { Flow::Break }
            }
            "continue" => {
                if loop_depth == 0 {
                    out.push("错误：继续只能用在循环里面".into());
                    Flow::Normal
                } else { Flow::Continue }
            }
            "return" => {
                if fn_depth == 0 {
                    out.push("错误：返回只能用在模块定义里面".into());
                    Flow::Normal
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(v) => Flow::Return(v),
                        Err(e) => {
                            out.push(format!("错误：{e}（返回值）"));
                            Flow::Normal
                        }
                    }
                }
            }
            "py_call" => {
                // 内置函数作语句：真求值，返回值丢弃
                if let Err(e) = self.eval_expr(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
            "module_def" | "method_def" => Flow::Normal,
            // 类定义：类属性求值存档（实例化时作初始字段），方法不执行
            "class_def" => {
                let mut cur = self.body.as_deref();
                while let Some(b) = cur {
                    if b.kind == "var_set" {
                        match b.eval_param(vars, out, modules, depth) {
                            Ok(v) => {
                                vars.insert(format!(
                                    "__classattr_{}_{}",
                                    self.var(), b.var()), v);
                            }
                            Err(e) => out.push(format!(
                                "错误：{e}（类 {} 属性 {}）",
                                self.var(), b.var())),
                        }
                    } else if !matches!(b.kind.as_str(),
                        "method_def" | "comment" | "class_def") {
                        let mut single = b.clone();
                        single.next = None;
                        single.run(vars, out, modules, depth,
                                   loop_depth, fn_depth);
                    }
                    cur = b.next.as_deref();
                }
                Flow::Normal
            }
            // 属性赋值 obj.x = v / self.x = v / Class.x = v
            "attr_set" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        let base = self.left_text.trim().to_string();
                        // node.next = node / self.next = self：循环引用
                        let v = if matches!(&self.input,
                                Some(e) if e.kind == "var_get"
                                    && e.var() == base)
                            && matches!(v, Value::Object(_, _)
                                | Value::Dict(_) | Value::List(_)) {
                            Value::cycle_marker_for(&v)
                        } else { v };
                        if py_is_ident(&base)
                            && modules.contains_key(
                                &format!("class:{base}"))
                            && !vars.contains_key(&base) {
                            vars.insert(format!(
                                "__classattr_{base}_{}", self.var()), v);
                        } else if let Err(e) = py_assign_path(
                            &format!("{base}.{}", self.var()), v,
                            vars, out, modules, depth) {
                            out.push(format!("错误：{e}（属性赋值）"));
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（属性赋值）")),
                }
                Flow::Normal
            }
            // 方法调用语句 obj.方法(args) / super().方法(args)：
            // 走表达式求值（含 self 写回），返回值丢弃
            "method_call" => {
                let mut expr = Block::new("py_method", self.var(),
                                          self.colour, self.var());
                expr.left_text = self.left_text.clone();
                expr.right_text = match &self.input {
                    Some(e) => e.expr_code(),
                    None => self.value.clone(),
                };
                expr.input = py_expr(self.left_text.trim(), 0).ok()
                    .map(Box::new);
                if let Err(e) = expr.eval_expr(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
            "module_call" => {
                match self.eval_call_args(vars, out, modules, depth) {
                    Ok(args) => {
                        match call_module(self.var(), args, vars, out, modules, depth) {
                            Ok(_) => Flow::Normal,
                            Err(e) => {
                                out.push(format!("错误：{e}"));
                                Flow::Normal
                            }
                        }
                    }
                    Err(e) => {
                        out.push(format!("错误：{e}（调用参数）"));
                        Flow::Normal
                    }
                }
            }
            "list_append" => {
                // 向【列表】添加【元素】：列表可为变量/self.items/
                // a[0]/obj.tags 等路径，元素可为元组/嵌套列表/调用结果
                let name = self.left_text.trim().to_string();
                if name.is_empty() {
                    out.push("错误：空值：列表名未填写".into());
                } else {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(item) => {
                            // a.append(a)：循环引用标记占位
                            let item = if matches!(&self.input,
                                    Some(e) if e.kind == "var_get"
                                        && e.var() == name)
                                && matches!(item, Value::List(_)
                                    | Value::Dict(_)
                                    | Value::Object(_, _)) {
                                Value::cycle_marker_for(&item)
                            } else { item };
                            let path = py_path_segments(
                                &name, vars, out, modules, depth);
                            match path {
                                Ok((root, segs)) =>
                                    match py_container_mut(
                                        vars, &root, &segs) {
                                        Ok(Value::List(items)) =>
                                            items.push(item),
                                        Ok(_) => out.push(format!(
                                            "错误：{name} 不是列表，不能添加")),
                                        Err(e) => out.push(format!(
                                            "错误：{e}（添加元素）")),
                                    },
                                Err(e) => out.push(format!(
                                    "错误：{e}（添加元素）")),
                            }
                        }
                        Err(e) => out.push(format!("错误：{e}（添加元素）")),
                    }
                }
                Flow::Normal
            }
            "motor_forward" | "motor_backward" | "motor_turn_left"
            | "motor_turn_right" | "servo_angle" | "time_wait" => {
                if let Err(e) = self.eval_param_num(vars, out, modules, depth) {
                    out.push(format!("错误：{e}（{}参数）", self.label));
                }
                Flow::Normal
            }
            "motor_stop" | "comment" | "program_start" => Flow::Normal,
            _ if self.hw_spec().is_some() => {
                // 通用硬件语句试运行为模拟状态执行：真校验参数并维护
                // 模拟引脚/串口/I2C 状态，不装样子输出动作（提示见试运行头）
                if let Err(e) = self.hw_eval(vars, out, modules, depth) {
                    out.push(format!("错误：{e}"));
                }
                Flow::Normal
            }
            _ if ext_block_def(&self.kind).is_some() => {
                // 通用模块语句试运行为模拟执行：引脚/范围/
                // 文本真校验报错，不装样子输出动作
                let def = ext_block_def(&self.kind).unwrap();
                // 显示屏设置/接线真校验：协议/分辨率/地址/
                // SPI 引脚非法真报错，不模拟蒙混
                if self.kind == "ext_display_config" {
                    if let Err(e) = parse_display_config(
                        &self.left_text, &self.value) {
                        out.push(format!("错误：{e}"));
                        return Flow::Normal;
                    }
                }
                if self.kind == "ext_display_wiring"
                    && self.input.is_none() {
                    let ok = parse_display_wiring(
                        &self.value, false).is_ok()
                        || parse_display_wiring(
                            &self.value, true).is_ok();
                    if !ok {
                        out.push(format!(
                            "错误：屏幕接线「{}」不合法，I2C 填地址 0x3C/0x3D，SPI 填引脚如 DC9 CS10 RES8",
                            self.value.trim()));
                        return Flow::Normal;
                    }
                }
                // 引脚真校验：单槽引脚块嵌表达式时求值校验，
                // 其余按槽文本校验（旧程序空引脚回退默认值）
                if ext_default_pin(&self.kind).is_some() {
                    let pin_check = if self.is_ext_pin_only()
                        && self.input.is_some() {
                        match self.eval_param(
                            vars, out, modules, depth) {
                            Ok(Value::Num(n)) if n >= 0.0
                                && n.fract() == 0.0 => Ok(()),
                            Ok(Value::Str(t))
                                if Self::hw_pin_key(&t)
                                    .is_some() => Ok(()),
                            Ok(v) => Err(format!(
                                "引脚「{}」不合法，可填数字/D13/A0/GPIO21 等",
                                v.display())),
                            Err(e) => Err(e),
                        }
                    } else {
                        self.validate_ext_pin()
                    };
                    if let Err(e) = pin_check {
                        out.push(format!("错误：{e}"));
                        return Flow::Normal;
                    }
                }
                if self.has_param() && !self.is_ext_pin_only()
                    && !def.expr {
                    // 文本参数（显示文本/WiFi 密码）按文本
                    // 校验；WiFi 名称非空、密码可空（开放网络）
                    let check = if self.kind == "ext_wifi_connect" {
                        let (name, _) = self.wifi_name_password();
                        if name.trim().is_empty() {
                            Err("空值：WiFi 名称未填写".to_string())
                        } else if self.input.is_some() {
                            self.eval_param(
                                vars, out, modules, depth)
                                .map(|_| 0.0)
                        } else { Ok(0.0) }
                    } else if self.kind == "ext_led_color"
                        && self.input.is_none() {
                        // 色值真解析，旧值/非法回退默认色不报错
                        let _ = parse_led_color(&self.value);
                        Ok(0.0)
                    } else if def.param_text {
                        if self.input.is_none()
                            && self.value.trim().is_empty() {
                            Err("空值：文本参数未填写".to_string())
                        } else {
                            self.eval_param(
                                vars, out, modules, depth)
                                .map(|_| 0.0)
                        }
                    } else {
                        self.eval_param_num(
                            vars, out, modules, depth)
                    };
                    // 范围槽（舵机角度/速度、电机速度、蜂鸣
                    // 频率、亮度）嵌入变量算出超范围值时
                    // 同样真报错，不静默钳制
                    let check = match (check, self.slot_range(
                        EditField::Value)) {
                        (Ok(v), Some((lo, hi)))
                            if v < lo as f64 || v > hi as f64 =>
                            Err(format!(
                                "参数须为 {lo} 到 {hi}，实际 {v}")),
                        (other, _) => other,
                    };
                    if let Err(e) = check {
                        out.push(format!(
                            "错误：{e}（{}参数）", self.label));
                    }
                }
                Flow::Normal
            }
            "py_with" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(handle) => {
                        if !self.left_text.trim().is_empty() {
                            vars.insert(self.left_text.trim().to_string(),
                                        handle);
                        }
                        self.body.as_ref()
                            .map(|b| b.run(vars, out, modules, depth,
                                           loop_depth, fn_depth))
                            .unwrap_or(Flow::Normal)
                    }
                    Err(e) => {
                        out.push(format!("错误：{e}（打开文件）"));
                        Flow::Normal
                    }
                }
            }
            "py_try" => {
                let before = out.len();
                let flow = self.body.as_ref()
                    .map(|b| b.run(vars, out, modules, depth,
                                   loop_depth, fn_depth))
                    .unwrap_or(Flow::Normal);
                let flow = if flow == Flow::Error && self.body2.is_some() {
                    // 吞掉 try 内的错误行，执行 except 分支
                    out.truncate(before);
                    if !self.left_text.trim().is_empty() {
                        vars.insert(self.left_text.trim().to_string(),
                                    Value::Str("错误".into()));
                    }
                    self.body2.as_ref()
                        .map(|b| b.run(vars, out, modules, depth,
                                       loop_depth, fn_depth))
                        .unwrap_or(Flow::Normal)
                } else if flow == Flow::Normal {
                    // try-else：无异常才执行
                    match &self.input2 {
                        Some(els) => els.run(vars, out, modules, depth,
                                             loop_depth, fn_depth),
                        None => flow,
                    }
                } else { flow };
                if let Some(fin) = &self.input {
                    let fin_flow = fin.run(vars, out, modules, depth,
                                           loop_depth, fn_depth);
                    if fin_flow != Flow::Normal { fin_flow } else { flow }
                } else { flow }
            }
            "py_assert" => {
                match self.cond_result(vars, out, modules, depth) {
                    Ok(true) => {}
                    Ok(false) => out.push(if self.right_text.trim().is_empty() {
                        "错误：断言失败".into()
                    } else {
                        format!("错误：断言失败：{}",
                            self.right_text.trim()
                                .trim_matches(|c| c == '"' || c == '\''))
                    }),
                    Err(e) => out.push(format!("错误：{e}（断言）")),
                }
                Flow::Normal
            }
            "py_raise" => {
                let msg = self.eval_param(vars, out, modules, depth)
                    .map(|v| v.display())
                    .unwrap_or_else(|_| self.value.clone());
                out.push(format!("错误：{msg}"));
                Flow::Error
            }
            "py_del" => {
                let target = self.left_text.trim();
                if py_is_ident(target) {
                    if vars.remove(target).is_none() {
                        out.push(format!("错误：变量 {target} 不存在，无法删除"));
                    }
                } else if target.contains('.')
                    && !target.contains('[') {
                    // del obj.attr：按路径删对象字段
                    let (base, attr) = target.rsplit_once('.').unwrap();
                    let path = py_path_segments(
                        base.trim(), vars, out, modules, depth);
                    match path {
                        Ok((root, segs)) => match py_container_mut(
                            vars, &root, &segs) {
                            Ok(Value::Object(_, fields)) => {
                                let before = fields.len();
                                fields.retain(|(k, _)| k != attr.trim());
                                if fields.len() == before {
                                    out.push(format!(
                                        "错误：属性 {} 不存在，无法删除",
                                        attr.trim()));
                                }
                            }
                            _ => out.push(format!(
                                "错误：无法删除 {target}")),
                        },
                        Err(e) => out.push(format!("错误：{e}")),
                    }
                } else if let Some((base, inside)) = py_bracket_parts(target) {
                    let key = py_expr(inside, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth));
                    match (key, vars.get_mut(base)) {
                        (Ok(key), Some(Value::Dict(pairs))) => {
                            pairs.retain(|(k, _)| *k != key);
                        }
                        (Ok(key), Some(Value::List(items))) => {
                            if let Some(idx) = key.as_num() {
                                let i = if idx < 0.0 {
                                    idx as i64 + items.len() as i64
                                } else { idx as i64 };
                                if i >= 0 && (i as usize) < items.len() {
                                    items.remove(i as usize);
                                } else {
                                    out.push("错误：下标越界，无法删除".into());
                                }
                            }
                        }
                        _ => out.push(format!(
                            "错误：无法删除 {target}")),
                    }
                }
                Flow::Normal
            }
            "list_method" => {
                let name = self.left_text.trim().to_string();
                let arg = if self.input.is_some() {
                    match self.eval_param(vars, out, modules, depth) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            out.push(format!("错误：{e}（列表方法参数）"));
                            None
                        }
                    }
                } else { None };
                let insert_idx = if self.value.trim() == "insert" {
                    py_expr(&self.right_text, 0)
                        .and_then(|b| b.eval_expr(vars, out, modules, depth))
                        .and_then(|n| n.as_num()
                            .ok_or_else(|| "空值：insert 下标不是数值".to_string()))
                        .map(|n| n as i64)
                } else { Ok(0) };
                // 容器路径：变量/self.items/a[0].tags 都按路径改原容器
                let (root, segs) = py_path_segments(
                    &name, vars, out, modules, depth)
                    .unwrap_or_else(|_| (name.clone(), Vec::new()));
                let mut handled = false;
                // 文件 write/writelines/close、集合 add/discard/*_update、
                // 字典 setdefault（变量类型分发）
                match self.value.trim() {
                    "write" | "writelines" => {
                        let path = py_expr(&name, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth))
                            .ok().and_then(|v| py_file_path(&v));
                        match (path, arg.clone()) {
                            (Some(path), Some(v)) => {
                                let text = if self.value.trim() == "write" {
                                    v.display()
                                } else {
                                    py_iter_items(v).map(|items| items
                                        .iter().map(|x| x.display())
                                        .collect::<String>())
                                        .unwrap_or_default()
                                };
                                VIRTUAL_FILES.with(|fs| {
                                    fs.borrow_mut().entry(path)
                                        .or_default().push_str(&text);
                                });
                            }
                            _ => out.push(format!(
                                "错误：{name} 不是打开的文件，无法 write")),
                        }
                        handled = true;
                    }
                    "close" => { handled = true; }
                    "add" | "discard" => {
                        match (arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                            (Some(v), Some(Value::Set(items))) => {
                                if self.value.trim() == "add" {
                                    if !items.contains(&v) { items.push(v); }
                                } else {
                                    items.retain(|x| *x != v);
                                }
                            }
                            _ => out.push(format!(
                                "错误：{name} 不是集合，无法 {}",
                                self.value.trim())),
                        }
                        handled = true;
                    }
                    "intersection_update" | "difference_update"
                    | "symmetric_difference_update" => {
                        let other = arg.clone().and_then(|v|
                            py_iter_items(v).ok()).unwrap_or_default();
                        if let Some(Value::Set(items)) = py_container_mut(vars, &root, &segs).ok() {
                            match self.value.trim() {
                                "intersection_update" =>
                                    items.retain(|x| other.contains(x)),
                                "difference_update" =>
                                    items.retain(|x| !other.contains(x)),
                                _ => {
                                    let old = items.clone();
                                    items.retain(|x| !other.contains(x));
                                    for x in other {
                                        if !old.contains(&x) {
                                            items.push(x);
                                        }
                                    }
                                }
                            }
                        } else {
                            out.push(format!("错误：{name} 不是集合"));
                        }
                        handled = true;
                    }
                    "setdefault" => {
                        let key = py_expr(&self.right_text, 0)
                            .and_then(|b| b.eval_expr(
                                vars, out, modules, depth));
                        match (key, arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                            (Ok(k), Some(v), Some(Value::Dict(pairs))) => {
                                if !pairs.iter().any(|(ek, _)| *ek == k) {
                                    pairs.push((k, v));
                                }
                            }
                            _ => out.push(format!(
                                "错误：setdefault 需要字典 {name}")),
                        }
                        handled = true;
                    }
                    _ => {}
                }
                if !handled && self.value.trim() == "update" {
                    match (arg.clone(), py_container_mut(vars, &root, &segs).ok()) {
                        (Some(v), Some(Value::Dict(pairs)))
                            if py_dict_pairs(&v).is_some() => {
                            for (k, val) in py_dict_pairs(&v).unwrap() {
                                if let Some(slot) = pairs.iter_mut()
                                    .find(|(ek, _)| *ek == k) {
                                    slot.1 = val;
                                } else { pairs.push((k, val)); }
                            }
                        }
                        (Some(v), Some(Value::Set(items))) => {
                            if let Ok(more) = py_iter_items(v) {
                                for x in more {
                                    if !items.contains(&x) {
                                        items.push(x);
                                    }
                                }
                            }
                        }
                        _ => out.push(format!(
                            "错误：update 需要字典/集合且 {name} 类型匹配")),
                    }
                    handled = true;
                }
                if !handled { match py_container_mut(vars, &root, &segs).ok() {
                    Some(Value::Set(items))
                        if matches!(self.value.trim(),
                            "clear" | "remove" | "pop") => {
                        match self.value.trim() {
                            "clear" => items.clear(),
                            "pop" => { items.pop(); }
                            _ => match arg {
                                Some(v) => {
                                    if items.contains(&v) {
                                        items.retain(|x| *x != v);
                                    } else {
                                        out.push("错误：集合里没有这个元素，无法 remove".into());
                                    }
                                }
                                None => out.push(
                                    "错误：remove 需要参数".into()),
                            },
                        }
                    }
                    Some(Value::Dict(pairs))
                        if self.value.trim() == "clear" => pairs.clear(),
                    Some(Value::List(items)) => match self.value.trim() {
                        "sort" => {
                            items.sort_by(|a, b|
                                match (a.as_num(), b.as_num()) {
                                    (Some(x), Some(y)) => x.partial_cmp(&y)
                                        .unwrap_or(
                                            std::cmp::Ordering::Equal),
                                    _ => a.display().cmp(&b.display()),
                                });
                            if self.right_text.contains("True") {
                                items.reverse();
                            }
                        }
                        "reverse" => items.reverse(),
                        "clear" => items.clear(),
                        "pop" => { items.pop(); }
                        "extend" => match arg {
                            Some(v) => match py_iter_items(v) {
                                Ok(more) => items.extend(more),
                                Err(e) => out.push(format!("错误：{e}（extend）")),
                            },
                            None => out.push("错误：extend 需要参数".into()),
                        },
                        "insert" => match arg {
                            Some(v) => {
                                match insert_idx {
                                    Ok(idx) => {
                                        let i = if idx < 0 {
                                            (idx + items.len() as i64)
                                                .max(0) as usize
                                        } else {
                                            (idx as usize).min(items.len())
                                        };
                                        items.insert(i, v);
                                    }
                                    Err(e) => out.push(format!("错误：{e}")),
                                }
                            }
                            None => out.push("错误：insert 需要参数".into()),
                        },
                        "remove" => match arg {
                            Some(v) => match items.iter().position(|x| *x == v) {
                                Some(i) => { items.remove(i); }
                                None => out.push(
                                    "错误：列表里没有这个元素，无法 remove".into()),
                            },
                            None => out.push("错误：remove 需要参数".into()),
                        },
                        _ => out.push(format!(
                            "错误：列表方法 .{}() 暂不支持", self.value)),
                    },
                    _ => out.push(format!(
                        "错误：空值：列表 {name} 未创建或不是列表")),
                } }
                Flow::Normal
            }
            "py_unpack" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        let names: Vec<String> = split_args(&self.left_text);
                        if let Err(e) = py_unpack_into(&names, v, vars) {
                            out.push(format!("错误：{e}（解包赋值）"));
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（解包赋值）")),
                }
                Flow::Normal
            }
            "list_set" => {
                let name = self.left_text.trim().to_string();
                match self.eval_param(vars, out, modules, depth) {
                    Ok(rhs) => {
                        // d['self'] = d / a[0] = a：循环引用标记占位
                        let rhs = if !self.value.contains(':')
                            && matches!(&self.input,
                                Some(e) if e.kind == "var_get"
                                    && e.var() == name)
                            && matches!(vars.get(&name),
                                Some(Value::Dict(_)) | Some(Value::List(_))
                                | Some(Value::Object(_, _))) {
                            Value::cycle_marker_for(
                                vars.get(&name).unwrap())
                        } else { rhs };
                        if self.value.contains(':') {
                            // 切片赋值：步长 1 可改变长度，扩展切片须等长
                            match py_slice_spec(&self.value, vars, out, modules, depth) {
                                Ok((start, stop, step)) => {
                                    let new_items = match py_iter_items(rhs) {
                                        Ok(v) => v,
                                        Err(e) => {
                                            out.push(format!("错误：{e}（切片赋值）"));
                                            Vec::new()
                                        }
                                    };
                                    match vars.get_mut(&name) {
                                        Some(Value::List(items)) => {
                                            if step == 1 {
                                                let idx = py_slice_indices(
                                                    items.len(), start, stop, 1);
                                                let (a, b) = match (idx.first(), idx.last()) {
                                                    (Some(&a), Some(&b)) => (a, b + 1),
                                                    _ => {
                                                        let a = start.map(|v| {
                                                            let v = if v < 0 {
                                                                v + items.len() as i64
                                                            } else { v };
                                                            v.clamp(0, items.len() as i64)
                                                                as usize
                                                        }).unwrap_or(0);
                                                        (a, a)
                                                    }
                                                };
                                                items.splice(a..b, new_items);
                                            } else {
                                                let idx = py_slice_indices(
                                                    items.len(), start, stop, step);
                                                if idx.len() != new_items.len() {
                                                    out.push(format!(
                                                        "错误：扩展切片赋值个数不对：{} 个位置、{} 个值",
                                                        idx.len(), new_items.len()));
                                                } else {
                                                    for (i, v) in idx.into_iter()
                                                        .zip(new_items) {
                                                        items[i] = v;
                                                    }
                                                }
                                            }
                                        }
                                        _ => out.push(format!(
                                            "错误：空值：列表 {name} 未创建或不是列表")),
                                    }
                                }
                                Err(e) => out.push(format!("错误：{e}（切片赋值）")),
                            }
                        } else if matches!(vars.get(&name), Some(Value::Dict(_))) {
                            // 字典赋值 d[key] = value
                            let key = py_expr(self.value.trim(), 0)
                                .and_then(|b| b.eval_expr(vars, out, modules, depth));
                            match key {
                                Ok(key) => {
                                    if let Some(Value::Dict(pairs)) =
                                        vars.get_mut(&name) {
                                        if let Some(slot) = pairs.iter_mut()
                                            .find(|(k, _)| *k == key) {
                                            slot.1 = rhs;
                                        } else {
                                            pairs.push((key, rhs));
                                        }
                                    }
                                }
                                Err(e) => out.push(format!("错误：{e}（字典赋值）")),
                            }
                        } else {
                            // 单下标赋值（负下标从尾数）
                            let idx = py_expr(self.value.trim(), 0)
                                .and_then(|b| b.eval_expr(vars, out, modules, depth))
                                .and_then(|v| v.as_num()
                                    .ok_or_else(|| "空值：下标不是数值".to_string()))
                                .map(|n| n as i64);
                            match idx {
                                Ok(idx) => match vars.get_mut(&name) {
                                    Some(Value::List(items)) => {
                                        let i = if idx < 0 {
                                            idx + items.len() as i64
                                        } else { idx };
                                        if i < 0 || i as usize >= items.len() {
                                            out.push(format!(
                                                "错误：下标越界：下标 {idx} 不存在（共 {} 项）",
                                                items.len()));
                                        } else {
                                            items[i as usize] = rhs;
                                        }
                                    }
                                    _ => out.push(format!(
                                        "错误：空值：列表 {name} 未创建或不是列表")),
                                },
                                Err(e) => out.push(format!("错误：{e}（下标赋值）")),
                            }
                        }
                    }
                    Err(e) => out.push(format!("错误：{e}（下标/切片赋值）")),
                }
                Flow::Normal
            }
            "text_print" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        // print(obj) 走 __str__，没有再走 __repr__
                        let shown = if let Value::Object(class, _) = &v {
                            let m = ["__str__", "__repr__"].iter()
                                .find(|m| find_method(
                                    class, m, modules, 0).is_some());
                            match m {
                                Some(m) => call_method(
                                    v.clone(), class, m, Vec::new(),
                                    vars, out, modules, depth)
                                    .map(|(r, _)| r.display())
                                    .unwrap_or_else(|_| v.display()),
                                None => v.display(),
                            }
                        } else { v.display() };
                        out.push(shown);
                    }
                    Err(e) => out.push(format!("错误：{e}（输出内容）")),
                }
                Flow::Normal
            }
            "var_set" => {
                match self.eval_param(vars, out, modules, depth) {
                    Ok(v) => {
                        // 别名记录：b = a 时 b 与 a 同一对象（is/id 用）
                        let alias_key = format!("__alias_{}", self.var());
                        match &self.input {
                            Some(e) if e.kind == "var_get"
                                && matches!(v, Value::List(_)
                                    | Value::Dict(_) | Value::Set(_)
                                    | Value::Tuple(_)
                                    | Value::Object(_, _)) => {
                                let src = canonical_var(e.var(), vars);
                                if src != self.var() {
                                    vars.insert(alias_key,
                                                Value::Str(src));
                                } else {
                                    vars.remove(&alias_key);
                                }
                            }
                            _ => { vars.remove(&alias_key); }
                        }
                        vars.insert(self.var().to_string(), v);
                    }
                    Err(e) => out.push(format!("错误：{e}（赋值）")),
                }
                Flow::Normal
            }
            "var_change" => {
                let cur = vars.get(self.var()).and_then(|v| v.as_num());
                match (cur, self.eval_param_num(vars, out, modules, depth)) {
                    (Some(cur), Ok(delta)) => {
                        // 原地改已有槽位：循环里每轮 insert 都要
                        // 新分配键字符串，十万轮就是十万次分配。
                        // 增量求值若把变量删了则按原语义重新插入
                        match vars.get_mut(self.var()) {
                            Some(slot) => *slot = Value::Num(cur + delta),
                            None => {
                                vars.insert(self.var().to_string(),
                                            Value::Num(cur + delta));
                            }
                        }
                    }
                    (None, _) => out.push(format!(
                        "错误：空值：变量 {} 未赋值或不是数值", self.var())),
                    (_, Err(e)) => out.push(format!("错误：{e}（增加量）")),
                }
                Flow::Normal
            }
            _ => {
                out.push(format!("错误：未知积木「{}」（{}），无法试运行",
                                 self.label, self.kind));
                Flow::Error
            }
        };
        // 出错即停：本块新增错误行则不再执行后续积木，循环内不刷屏
        let flow = if flow == Flow::Normal
            && out[out_before..].iter().any(|l| l.starts_with("错误")) {
            Flow::Error
        } else { flow };
        // break/continue/return/错误信号穿透：不再执行下方拼接的语句
        if flow != Flow::Normal {
            return flow;
        }
        match &self.next {
            Some(next) => next.run(vars, out, modules, depth, loop_depth, fn_depth),
            None => Flow::Normal,
        }
    }
    /// 否则分支执行：头部是否则如果时按 elif 链判定
    pub(crate) fn run_else(&self, vars: &mut HashMap<String, Value>, out: &mut Vec<String>,
                modules: &HashMap<String, Block>, depth: usize,
                loop_depth: usize, fn_depth: usize) -> Flow {
        match &self.body2 {
            Some(b) if b.kind == "elif" => {
                let flow = match b.cond_result(vars, out, modules, depth) {
                    Ok(true) => b.body.as_ref()
                        .map(|body| body.run(vars, out, modules, depth,
                                             loop_depth, fn_depth))
                        .unwrap_or(Flow::Normal),
                    Ok(false) => b.run_else(vars, out, modules, depth,
                                            loop_depth, fn_depth),
                    Err(e) => {
                        out.push(format!("错误：{e}（否则如果条件）"));
                        Flow::Normal
                    }
                };
                if flow != Flow::Normal {
                    return flow;
                }
                match &b.next {
                    Some(next) => next.run(vars, out, modules, depth,
                                           loop_depth, fn_depth),
                    None => Flow::Normal,
                }
            }
            Some(b) => b.run(vars, out, modules, depth, loop_depth, fn_depth),
            None => Flow::Normal,
        }
    }
}

/// 试运行初始变量：预置 Python 内置变量。程序直接运行时
/// __name__ 就是 "__main__"（代码反生成/手写条件常用
/// `if __name__ == "__main__":`），不预置会误报未赋值。
/// 用户程序里给同名变量赋值会正常覆盖。
pub(crate) fn trial_initial_vars() -> HashMap<String, Value> {
    let mut vars = HashMap::new();
    vars.insert("__name__".into(), Value::Str("__main__".into()));
    vars.insert("__doc__".into(), Value::None);
    vars.insert("__package__".into(), Value::None);
    vars
}

impl App {
    pub(crate) fn trial_run(&mut self) {
        if self.trial_rx.is_some() { return; } // 已在试运行（含等输入）
        if self.canvas.is_empty() {
            self.output.push("提示：画布上还没有积木，先拖一块进来再试运行".to_string().into());
            return;
        }
        let blocks = self.canvas.clone();
        // 扩展残留检查：停用扩展的积木在画布上，报错说明不装样子跑
        let ext_kinds = ext_kinds_in_canvas(&blocks);
        let disabled: Vec<String> = ext_kinds.iter()
            .filter_map(|k| ext_block_def(k))
            .filter(|d| !self.enabled_extensions.contains(&d.extension_id))
            .map(|d| format!("「{}」的{}", extension_name(&d.extension_id),
                             d.label))
            .collect();
        if !disabled.is_empty() {
            self.output.push(format!(
                "错误：扩展已停用，画布上残留积木 {}，请在扩展管理里启用或删除积木",
                disabled.join("、")).into());
            return;
        }
        let mut initial: Vec<String> = Vec::new();
        if !ext_kinds.is_empty() {
            let sims: Vec<String> = ext_kinds.iter()
                .filter_map(|k| ext_block_def(k))
                .filter_map(|d| d.sim.map(|v| format!("{}={}",
                    d.label, if d.bool_expr {
                        if v != 0.0 { "True".into() } else { "False".into() }
                    } else { fmt_num(Some(v)) })))
                .collect();
            if !sims.is_empty() {
                initial.push(format!(
                    "提示：扩展积木试运行使用模拟值（非真机数据）：{}",
                    sims.join("、")));
            }
        }
        let has_hat = blocks.iter().any(|b| b.is_hat());
        if !has_hat {
            initial.push(
                "提示：没有「程序开始」帽子块，本次执行所有积木链".into());
        }
        // 后台线程真执行：input 积木暂停等弹窗填写，界面不卡死。
        // 只记旧输出行数不克隆整表：旧输出十万行时克隆本身就卡
        self.trial_output_base_len = self.output.len();
        for line in &initial {
            append_output_text(&mut self.output, line.clone());
        }
        let (tx, rx) = std::sync::mpsc::channel::<TrialEvent>();
        let (reply_tx, reply_rx) =
            std::sync::mpsc::channel::<Option<String>>();
        self.trial_rx = Some(rx);
        self.trial_reply_tx = Some(reply_tx);
        std::thread::spawn(move || {
            TRIAL_IO.with(|io| *io.borrow_mut() = Some((tx.clone(), reply_rx)));
            RUN_STEPS.store(0, std::sync::atomic::Ordering::Relaxed);
            let mut out = initial;
            // 循环里大量输出时少几次扩容搬运（字符串逐个搬）
            out.reserve(4096);
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    let mut vars = trial_initial_vars();
                    let mut modules = HashMap::new();
                    for b in &blocks { collect_modules(b, &mut modules); }
                    for b in &blocks {
                        // 有帽子只从帽子链执行；无帽子执行所有链
                        if b.shape() != Shape::Expr
                            && (!has_hat || b.is_hat()) {
                            b.run(&mut vars, &mut out, &modules, 0, 0, 0);
                        }
                    }
                }));
            if result.is_err() {
                out.push("错误：试运行内部异常，已停止".into());
            }
            let _ = tx.send(TrialEvent::Done(out));
        });
    }
    /// 试运行事件轮询：input 请求弹窗、完成拼回输出
    pub(crate) fn poll_trial(&mut self, ctx: &egui::Context) {
        if self.trial_rx.is_none() { return; }
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.trial_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true; break;
                    }
                }
            }
        }
        for ev in events {
            match ev {
                TrialEvent::Input { prompt, output } => {
                    replace_trial_output(&mut self.output,
                                         self.trial_output_base_len,
                                         output);
                    self.trial_prompt = Some(prompt);
                    self.trial_input_text.clear();
                    self.trial_input_focus = true;
                }
                TrialEvent::Done(output) => {
                    replace_trial_output(&mut self.output,
                                         self.trial_output_base_len,
                                         output);
                    self.trial_rx = None;
                    self.trial_reply_tx = None;
                    self.trial_prompt = None;
                }
            }
        }
        if disconnected && self.trial_rx.is_some() {
            self.trial_rx = None;
            self.trial_reply_tx = None;
            self.trial_prompt = None;
            self.output.push("错误：试运行已中断".to_string().into());
        }
        if self.trial_rx.is_some() {
            ctx.request_repaint_after(
                std::time::Duration::from_millis(100));
        }
    }
    pub(crate) fn trial_input_reply(&mut self, text: Option<String>) {
        if let Some(tx) = &self.trial_reply_tx {
            let _ = tx.send(text);
        }
        self.trial_prompt = None;
        self.trial_input_text.clear();
    }
}
