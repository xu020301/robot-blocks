//! RobotBlocks 核心库
//!
//! 职责：把积木编辑器传来的积木数据（JSON）生成 MicroPython 代码。
//! 后续模块：串口通信、硬件下载、模块扩展机制，都加在这个 crate 里。
//!
//! 学习提示：这个文件用到的 Rust 知识点，正好对应学习清单：
//! 结构体 struct / 枚举 enum / Vec / 字符串处理 / Result 错误处理。

use serde::Deserialize;

/// 一块积木。编辑器里拖的每个积木，到这里就是一个 Block。
#[derive(Debug, Deserialize)]
pub struct Block {
    /// 积木类型，如 "motor_move"、"controls_repeat_ext"
    #[serde(rename = "type")]
    pub block_type: String,
    /// 积木上的固定选项，如方向 forward/backward
    #[serde(default)]
    pub fields: std::collections::HashMap<String, String>,
    /// 积木里嵌的输入，如速度数值、判断条件
    #[serde(default)]
    pub inputs: std::collections::HashMap<String, Block>,
    /// 积木肚子里装的语句，如循环体、如果成立时执行的积木
    #[serde(default)]
    pub statements: std::collections::HashMap<String, Vec<Block>>,
}

/// 生成代码时可能出的错。先只有一种：不认识的积木类型。
#[derive(Debug)]
pub enum CodegenError {
    UnknownBlock(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::UnknownBlock(t) => write!(f, "不认识的积木类型: {t}"),
        }
    }
}
impl std::error::Error for CodegenError {}

const HEADER: &str = "# RobotBlocks 生成 · MicroPython\n\
                      import time\n\
                      from robot import car, servo, ultrasonic, line_sensor\n\n";

/// 入口：给一串顶层积木，返回完整的 MicroPython 程序。
pub fn generate(blocks: &[Block]) -> Result<String, CodegenError> {
    let mut out = String::from(HEADER);
    for block in blocks {
        out.push_str(&gen_statement(block, 0)?);
    }
    Ok(out)
}

/// 生成一条语句积木。indent 是缩进层级（循环/如果里面要缩进）。
fn gen_statement(block: &Block, indent: usize) -> Result<String, CodegenError> {
    let pad = "    ".repeat(indent);
    let line = match block.block_type.as_str() {
        "motor_move" => {
            let dir = field(block, "DIR", "forward");
            let speed = input_expr(block, "SPEED", "50")?;
            format!("{pad}car.{dir}({speed})\n")
        }
        "motor_stop" => format!("{pad}car.stop()\n"),
        "servo_angle" => {
            let ch = field(block, "CH", "0");
            let angle = input_expr(block, "ANGLE", "90")?;
            format!("{pad}servo[{ch}].angle({angle})\n")
        }
        "time_sleep" => {
            let sec = input_expr(block, "SEC", "1")?;
            format!("{pad}time.sleep({sec})\n")
        }
        "controls_repeat_ext" => {
            let times = input_expr(block, "TIMES", "10")?;
            let body = gen_body(block, "DO", indent + 1)?;
            format!("{pad}for _ in range(int({times})):\n{body}")
        }
        "controls_if" => {
            let cond = input_expr(block, "IF0", "False")?;
            let body = gen_body(block, "DO0", indent + 1)?;
            let mut s = format!("{pad}if {cond}:\n{body}");
            if block.statements.contains_key("ELSE") {
                s.push_str(&format!("{pad}else:\n{}", gen_body(block, "ELSE", indent + 1)?));
            }
            s
        }
        other => return Err(CodegenError::UnknownBlock(other.to_string())),
    };
    Ok(line)
}

/// 生成积木肚子里的语句；空肚子生成 pass，避免 Python 语法错误。
fn gen_body(block: &Block, name: &str, indent: usize) -> Result<String, CodegenError> {
    match block.statements.get(name) {
        Some(blocks) if !blocks.is_empty() => {
            let mut out = String::new();
            for b in blocks {
                out.push_str(&gen_statement(b, indent)?);
            }
            Ok(out)
        }
        _ => Ok(format!("{}pass\n", "    ".repeat(indent))),
    }
}

/// 生成表达式积木（能嵌进别的积木里的：数字、传感器读数、比较等）。
fn gen_expr(block: &Block) -> Result<String, CodegenError> {
    let expr = match block.block_type.as_str() {
        "math_number" => field(block, "NUM", "0").to_string(),
        "ultrasonic" => "ultrasonic.distance_cm()".to_string(),
        "line_sensor" => format!("line_sensor.{}_on_black()", field(block, "SIDE", "left")),
        "logic_boolean" => {
            if field(block, "BOOL", "TRUE") == "TRUE" { "True" } else { "False" }.to_string()
        }
        "logic_compare" => {
            let op = match field(block, "OP", "EQ") {
                "EQ" => "==", "NEQ" => "!=", "LT" => "<",
                "LTE" => "<=", "GT" => ">", "GTE" => ">=",
                _ => "==",
            };
            format!("({} {} {})", input_expr(block, "A", "0")?, op, input_expr(block, "B", "0")?)
        }
        "math_arithmetic" => {
            let op = match field(block, "OP", "ADD") {
                "ADD" => "+", "MINUS" => "-", "MULTIPLY" => "*",
                "DIVIDE" => "/", "POWER" => "**",
                _ => "+",
            };
            format!("({} {} {})", input_expr(block, "A", "0")?, op, input_expr(block, "B", "0")?)
        }
        other => return Err(CodegenError::UnknownBlock(other.to_string())),
    };
    Ok(expr)
}

fn field<'a>(block: &'a Block, name: &str, default: &'a str) -> &'a str {
    block.fields.get(name).map(|s| s.as_str()).unwrap_or(default)
}

fn input_expr(block: &Block, name: &str, default: &str) -> Result<String, CodegenError> {
    match block.inputs.get(name) {
        Some(inner) => gen_expr(inner),
        None => Ok(default.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motor_forward() {
        let blocks: Vec<Block> = serde_json::from_str(
            r#"[{"type":"motor_move","fields":{"DIR":"forward"},
                 "inputs":{"SPEED":{"type":"math_number","fields":{"NUM":"80"}}}}]"#,
        )
        .unwrap();
        let code = generate(&blocks).unwrap();
        assert!(code.contains("car.forward(80)"));
    }

    #[test]
    fn repeat_with_body() {
        let blocks: Vec<Block> = serde_json::from_str(
            r#"[{"type":"controls_repeat_ext",
                 "inputs":{"TIMES":{"type":"math_number","fields":{"NUM":"3"}}},
                 "statements":{"DO":[{"type":"motor_stop"}]}}]"#,
        )
        .unwrap();
        let code = generate(&blocks).unwrap();
        assert!(code.contains("for _ in range(int(3)):"));
        assert!(code.contains("    car.stop()"));
    }
}
