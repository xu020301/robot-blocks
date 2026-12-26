//! 回归测试（原 main.rs 内 mod tests 整体迁出）。
    use crate::*;

    fn cblock(kind: &str, label: &str, body: Block) -> Block {
        let mut b = Block::new(kind, label, [255, 159, 10], "");
        b.body = Some(Box::new(body));
        b
    }

    #[test]
    fn file_status_light_green_saved_yellow_dirty() {
        // 文件菜单状态灯：已保存绿灯（与模块绿灯同色）、
        // 有未保存修改黄灯，两色必须可区分
        assert_eq!(file_status_light_color(false), module_light_color());
        assert_eq!(file_status_light_color(true),
            egui::Color32::from_rgb(255, 204, 0));
        assert_ne!(file_status_light_color(false),
            file_status_light_color(true));
        // 灯后样式文字：已保存/未保存，中英同步，
        // 颜色与灯共用 file_status_light_color 判定
        assert_eq!(file_status_text(false, false), "已保存");
        assert_eq!(file_status_text(true, false), "未保存");
        assert_eq!(file_status_text(false, true), "Saved");
        assert_eq!(file_status_text(true, true), "Unsaved");
    }


    #[test]
    fn trash_pointer_small_radius_triangle_hysteresis() {
        // 垃圾桶 54x54，中心 (927,627)
        let trash = egui::Rect::from_min_size(
            egui::pos2(900.0, 600.0), egui::vec2(54.0, 54.0));
        let slow = egui::vec2(300.0, 200.0);
        let at = |x: f32| egui::pos2(x, 627.0);
        // 只看指针小半径：指针远离不删（长积木尾巴扫过也不删，
        // 判定接口根本不收积木包围盒）；指针进进入半径才触发
        assert!(!trash_delete_armed(false, at(700.0), trash, slow));
        assert!(!trash_delete_armed(false, at(880.0), trash, slow)); // 距中心 47>39
        assert!(trash_delete_armed(false, at(900.0), trash, slow));  // 距中心 27
        assert!(trash_delete_armed(false, trash.center(), trash, slow));
        // 滞回：已触发退到 47 仍保持，退过退出半径 53 取消；
        // 取消后回到 47 不重新触发，必须重新进进入半径
        assert!(trash_delete_armed(true, at(880.0), trash, slow));
        assert!(!trash_delete_armed(true, at(870.0), trash, slow)); // 距中心 57>53
        assert!(!trash_delete_armed(false, at(880.0), trash, slow));
        assert!(trash_delete_armed(false, at(895.0), trash, slow));
        // 快速欠冲：指针还没进进入半径，轨迹对准且在三角区内触发；
        // 同位置慢速/停住不触发（扫过停住不误删）
        let fast = egui::vec2(1600.0, 0.0);
        assert!(trash_triangle(at(875.0), trash, fast).is_some());
        assert!(trash_delete_armed(false, at(875.0), trash, fast));
        assert!(!trash_delete_armed(false, at(875.0), trash, slow));
        // 快速但还离得远 / 横向不对准 / 远离方向：无三角、不触发
        assert!(!trash_delete_armed(false, at(760.0), trash, fast));
        assert!(trash_triangle(egui::pos2(875.0, 560.0), trash, fast).is_none());
        assert!(!trash_delete_armed(false, egui::pos2(875.0, 560.0), trash, fast));
        assert!(trash_triangle(at(875.0), trash,
                               egui::vec2(-1600.0, 0.0)).is_none());
        assert!(!trash_delete_armed(false, at(875.0), trash,
                                    egui::vec2(-1600.0, 0.0)));
        // 快速过冲：已触发靠滞回退出半径维持，未触发不靠三角新吸
        assert!(trash_delete_armed(true, at(975.0), trash, fast));  // 距中心 48<=53
        assert!(!trash_delete_armed(false, at(975.0), trash, fast));
        assert!(!trash_delete_armed(true, at(990.0), trash, fast)); // 距中心 63>53
        // 属性框嵌入显示名
        let var = Block::var_block("var_get", "变量 A".into(),
                                   [255, 55, 95], "", "A");
        assert_eq!(var.embedded_name(), "变量 A");
        let num = Block::new("math_number", "数字", [48, 209, 88], "50");
        assert_eq!(num.embedded_name(), "50");
    }

    #[test]
    fn empty_slots_uniform() {
        for (kind, label) in [("if", "如果"), ("while", "重复执行直到"),
                              ("time_wait", "等待"), ("text_print", "输出"),
                              ("repeat", "重复")] {
            assert_eq!(Block::new(kind, label, [0, 0, 0], "").slot_w(), SLOT_W);
        }
        let cmp = Block::new("compare", "比较", [48, 209, 88], "<");
        assert_eq!(cmp.cmp_left_w(), SLOT_W);
        assert_eq!(cmp.cmp_right_w(), SLOT_W);
        // 数字空值与默认 50 同宽
        assert_eq!(Block::new("math_number", "数字", [48, 209, 88], "").width(),
                   Block::new("math_number", "数字", [48, 209, 88], "50").width());
    }

    #[test]
    fn three_level_nesting_layout() {
        let out = Block::new("text_print", "输出", [255, 159, 10], "");
        let l3 = cblock("if", "如果", out);
        let l2 = cblock("repeat", "重复", l3.clone());
        let l1 = cblock("if", "如果", l2.clone());
        // 每层父框宽 >= 缩进 + 子链宽 + 右内边距 10，不溢出
        assert!(l3.width() >= INDENT + out.width() + 10.0);
        assert!(l2.width() >= INDENT + l3.width() + 10.0);
        assert!(l1.width() >= INDENT + l2.width() + 10.0);
        assert!(l1.width() > l2.width() && l2.width() > l3.width());
        // 高度逐层累加：头部 + 内层 + 底栏
        assert_eq!(l1.height(), BLOCK_H + l2.height() + BOTTOM_BAR);
        assert_eq!(l2.height(), BLOCK_H + l3.height() + BOTTOM_BAR);
    }

    #[test]
    fn depth_shading_steps() {
        assert!(depth_factor(0) > depth_factor(1));
        assert!(depth_factor(1) > depth_factor(2));
        assert!(depth_factor(2) > depth_factor(3));
        assert_eq!(depth_factor(20), 0.62);
    }
    fn run_block(b: &Block) -> (HashMap<String, Value>, Vec<String>) {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        b.run(&mut vars, &mut out, &modules, 0, 0, 0);
        (vars, out)
    }

    #[test]
    fn if_else_elif_code_and_run() {
        let mut elif = Block::new("elif", "否则如果", [255,159,10], "A < 5");
        elif.body = Some(Box::new(Block::new("text_print", "输出", [255,159,10], "2")));
        let mut b = Block::new("if_else", "如果否则", [255,159,10], "A < 0");
        b.body = Some(Box::new(Block::new("text_print", "输出", [255,159,10], "1")));
        b.body2 = Some(Box::new(elif));
        let code = b.code(0);
        assert!(code.contains("if A < 0:"));
        assert!(code.contains("elif A < 5:"));
        // A 未赋值：条件报错不当假
        let (_, out) = run_block(&b);
        assert!(out.iter().any(|l| l.contains("错误")));
        // 纯数字条件报错
        let bad = Block::new("if", "如果", [255,159,10], "5");
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("纯数字")));
    }

    #[test]
    fn trial_name_main_builtin() {
        // 试运行预置 __name__="__main__"：文本条件写法不报未赋值，
        // 条件为真执行 body
        let mut b = Block::new("if", "如果", [255,159,10],
                               "__name__ == \"__main__\"");
        b.body = Some(Box::new(Block::new(
            "text_print", "输出", [255,159,10], "\"ok\"")));
        let mut vars = trial_initial_vars();
        let mut out = Vec::new();
        b.run(&mut vars, &mut out, &HashMap::new(), 0, 0, 0);
        assert!(out.iter().any(|l| l.contains("ok")), "{out:?}");
        assert!(!out.iter().any(|l| l.contains("未赋值")), "{out:?}");
        // 字符串不等/大小比较与不同类型 == 按 Python 语义
        assert_eq!(eval_cond_text("__name__ != \"x\"", &vars), Ok(true));
        assert_eq!(eval_cond_text("\"a\" < \"b\"", &vars), Ok(true));
        assert_eq!(eval_cond_text("__name__ == 1", &vars), Ok(false));
        assert!(eval_cond_text("__name__ < 1", &vars).is_err());
        // 未赋值变量仍真报错，不蒙混
        assert!(eval_cond_text("nope == 1", &vars).is_err());
    }

    #[test]
    fn logic_short_circuit_and_arith() {
        // 与：左假短路，右空不报错
        let mut and = Block::new("logic_and", "与", [255,159,10], "");
        and.left_text = "假".into();
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        assert_eq!(and.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(false)));
        // 除零报错
        let mut div = Block::new("math_div", "除", [48,209,88], "");
        div.left_text = "1".into();
        div.right_text = "0".into();
        assert!(div.eval_expr(&mut vars, &mut out, &modules, 0).is_err());
    }

    #[test]
    fn break_continue_and_for_each() {
        // 遍历范围 1到5，跳过 3（continue），到 4 跳出
        let mut print = Block::new("text_print", "输出", [255,159,10], "i");
        let mut cont = Block::new("continue", "继续", [94,92,230], "");
        cont.next = Some(Box::new(print.clone()));
        let mut if3 = Block::new("if", "如果", [255,159,10], "i == 3");
        if3.body = Some(Box::new(cont));
        let mut brk = Block::new("break", "跳出循环", [94,92,230], "");
        brk.next = Some(Box::new(print));
        let mut if4 = Block::new("if", "如果", [255,159,10], "i == 4");
        if4.body = Some(Box::new(brk));
        if3.next = Some(Box::new(if4));
        let mut range = Block::new("range", "范围", [94,92,230], "");
        range.left_text = "1".into();
        range.right_text = "5".into();
        let mut fe = Block::new("for_each", "遍历", [94,92,230], "");
        fe.left_text = "i".into();
        fe.input = Some(Box::new(range));
        fe.body = Some(Box::new(if3));
        let (_, out) = run_block(&fe);
        assert_eq!(out, vec!["1".to_string(), "2".to_string()]);
        // 循环外 break 报错
        let (_, out) = run_block(&Block::new("break", "跳出循环", [94,92,230], ""));
        assert!(out.iter().any(|l| l.contains("只能用在循环")));
    }

    #[test]
    fn module_params_and_return() {
        // 定义 double(x): 返回 x+x（用变量块拼四则）
        let mut add = Block::new("math_add", "加", [48,209,88], "");
        add.left_text = "x".into();
        add.right_text = "x".into();
        let mut ret = Block::new("return", "返回", [255,159,10], "");
        ret.input = Some(Box::new(add));
        let mut def = Block::var_block("module_def", "定义 double".into(),
                                       [0,168,150], "x", "double");
        def.body = Some(Box::new(ret));
        let mut modules = HashMap::new();
        collect_modules(&def, &mut modules);
        let mut call = Block::var_block("module_call_expr", "调用 double".into(),
                                        [0,168,150], "", "double");
        call.left_text = "21".into();
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        assert_eq!(call.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(42.0)));
        assert!(def.code(0).contains("def double(x):"));
    }

    #[test]
    fn merged_dropdown_blocks() {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        // 运算块下拉切运算符：7 % 3 = 1，代码同步
        let mut arith = Block::new("math_arith", "运算", [48,209,88], "%");
        arith.left_text = "7".into();
        arith.right_text = "3".into();
        assert_eq!(arith.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(1.0)));
        assert_eq!(arith.expr_code(), "(7 % 3)");
        arith.value = "/".into();
        arith.right_text = "0".into();
        assert!(arith.eval_expr(&mut vars, &mut out, &modules, 0).is_err());
        // 数学函数下拉：取整
        let mut func = Block::new("math_func", "数学函数", [48,209,88], "取整");
        func.left_text = "3.9".into();
        assert_eq!(func.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(3.0)));
        assert_eq!(func.expr_code(), "math.floor(3.9)");
        // 逻辑与或/真假下拉
        let mut op = Block::new("logic_op", "与或", [255,159,10], "或");
        op.left_text = "假".into();
        op.right_text = "真".into();
        assert_eq!(op.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(true)));
        let bool_b = Block::new("logic_bool", "真假", [255,159,10], "假");
        assert_eq!(bool_b.expr_code(), "False");
        // 分类里同类只剩合并块
        let cats = categories();
        let math = cats.iter().find(|c| c.name == "数学").unwrap();
        let kinds: Vec<&str> = math.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.as_str()))
            .collect();
        assert!(kinds.contains(&"math_arith") && !kinds.contains(&"math_add"));
        assert!(kinds.contains(&"math_func") && !kinds.contains(&"math_abs"));
    }

    #[test]
    fn version_compare_and_cblock_proportions() {
        assert!(version_newer("v0.36", "0.33"));
        assert!(version_newer("v1.0", "0.32"));
        assert!(!version_newer("v0.32", "0.32"));
        assert!(!version_newer("v0.31", "0.32"));
        // C形空块自适应紧凑：空腔/底栏收缩，宽度只跟头部走
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.height(), BLOCK_H + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_b.width() <= 160.0, "空如果宽 {}", if_b.width());
        assert_eq!(if_b.slot_w(), 52.0); // 条件六边形槽
        let if_else = Block::new("if_else", "如果否则", [255,159,10], "");
        assert_eq!(if_else.height(),
                   BLOCK_H + EMPTY_BODY_H + ELSE_BAR + EMPTY_BODY_H + BOTTOM_BAR);
        assert!(if_else.width() <= 160.0);
        // 放入积木才撑开：腔高/宽随内容增长
        let mut filled = if_b.clone();
        filled.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "")));
        assert!(filled.height() > if_b.height());
        assert!(filled.width() >= if_b.width());
        // 遍历双槽不过宽；无参语句贴合标签
        let fe = Block::new("for_each", "遍历", [94,92,230], "");
        assert!(fe.width() <= 200.0, "遍历宽 {}", fe.width());
        let cont = Block::new("continue", "继续", [94,92,230], "");
        assert!(cont.width() <= 90.0, "继续宽 {}", cont.width());
        let repeat = Block::new("repeat", "重复", [94,92,230], "");
        assert!(repeat.width() <= 180.0, "重复宽 {}", repeat.width());
    }

    #[test]
    fn scratch_labels_bool_and_hat() {
        // 学生化标签：如果【】那么 / 重复执行【】次 / 重复执行直到【】
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert_eq!(if_b.prefix_label(), "如果");
        assert_eq!(if_b.suffix(), "那么");
        let repeat = Block::new("repeat", "重复执行", [94,92,230], "");
        assert_eq!(repeat.prefix_label(), "重复执行");
        assert_eq!(repeat.suffix(), "次");
        let wh = Block::new("while", "重复执行直到", [94,92,230], "");
        assert_eq!(wh.prefix_label(), "重复执行直到");
        assert_eq!(wh.suffix(), "");
        // 重复执行直到【条件】（kind=while 兼容旧存档）：C形、条件六边形槽、while not 代码、真停止
        let mut ru = Block::new("while", "重复执行直到", [94,92,230], "A >= 3");
        assert_eq!(ru.prefix_label(), "重复执行直到");
        assert!(matches!(ru.shape(), Shape::CBlock) && ru.is_condition_slot());
        ru.body = Some(Box::new(
            Block::new("var_change", "A 增加", [255,55,95], "1")));
        assert!(ru.code(0).starts_with("while not (A >= 3):"));
        let mut set_a = Block::new("var_set", "设 A 为", [255,55,95], "0");
        set_a.next = Some(Box::new(ru));
        let (vars, out) = run_block(&set_a);
        assert!(out.is_empty(), "直到条件真应停止: {out:?}");
        assert_eq!(vars.get("A"), Some(&Value::Num(3.0)));
        let empty_ru = Block::new("while", "重复执行直到", [94,92,230], "");
        let (_, out) = run_block(&empty_ru);
        assert!(out.iter().any(|l| l.contains("重复执行直到条件")), "{out:?}");
        assert_eq!(Block::new("time_wait", "等待", [255,159,10], "").suffix(), "毫秒");
        // 布尔六边形 vs 数值胶囊形状互斥
        assert!(Block::new("compare", "比较", [48,209,88], "<").is_bool_expr());
        assert!(Block::new("logic_op", "与或", [255,159,10], "与").is_bool_expr());
        assert!(Block::new("logic_not", "非", [255,159,10], "").is_bool_expr());
        assert!(Block::new("logic_bool", "真假", [255,159,10], "真").is_bool_expr());
        assert!(!Block::new("math_number", "数字", [48,209,88], "50").is_bool_expr());
        assert!(if_b.is_condition_slot() && wh.is_condition_slot());
        // 帽子入口：无参数、代码只生成下方链
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        assert!(hat.is_hat() && !hat.has_param());
        hat.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        assert_eq!(hat.code(0), "print(1)\n");
        let (_, out) = run_block(&hat);
        assert_eq!(out, vec!["1".to_string()]);
    }

    #[test]
    fn operators_text_and_math_funcs() {
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        let mut eval = |b: &Block, vars: &mut HashMap<String, Value>| {
            b.eval_expr(vars, &mut out, &modules, 0)
        };
        // 连接文本
        let mut join = Block::new("text_join", "连接", [48,209,88], "");
        join.left_text = "\"你好\"".into();
        join.right_text = "\"世界\"".into();
        assert_eq!(eval(&join, &mut vars), Ok(Value::Str("你好世界".into())));
        assert!(join.expr_code().contains("str("));
        // 文本第 N 个字符（中文按字符数）+ 越界报错
        let mut ch = Block::new("text_char", "文本字符", [48,209,88], "");
        ch.left_text = "\"机器人\"".into();
        ch.right_text = "2".into();
        assert_eq!(eval(&ch, &mut vars), Ok(Value::Str("器".into())));
        ch.right_text = "9".into();
        assert!(eval(&ch, &mut vars).is_err());
        // 文本长度 / 包含（布尔六边形）
        let mut len = Block::new("text_len", "文本长度", [48,209,88], "");
        len.left_text = "\"机器人\"".into();
        assert_eq!(eval(&len, &mut vars), Ok(Value::Num(3.0)));
        let mut has = Block::new("text_contains", "包含", [48,209,88], "");
        has.left_text = "\"机器人编程\"".into();
        has.right_text = "\"编程\"".into();
        assert!(has.is_bool_expr());
        assert_eq!(eval(&has, &mut vars), Ok(Value::Bool(true)));
        // 空值报错
        let empty = Block::new("text_join", "连接", [48,209,88], "");
        assert!(eval(&empty, &mut vars).is_err());
        // 四舍五入 + 数学函数下拉扩展（角度制三角/平方根定义域）
        let mut round = Block::new("math_round", "四舍五入", [48,209,88], "");
        round.left_text = "3.6".into();
        assert_eq!(eval(&round, &mut vars), Ok(Value::Num(4.0)));
        let mut func = Block::new("math_func", "数学函数", [48,209,88], "平方根");
        func.left_text = "16".into();
        assert_eq!(eval(&func, &mut vars), Ok(Value::Num(4.0)));
        assert_eq!(func.expr_code(), "math.sqrt(16)");
        func.value = "正弦".into();
        func.left_text = "90".into();
        match eval(&func, &mut vars) {
            Ok(Value::Num(n)) => assert!((n - 1.0).abs() < 1e-9),
            other => panic!("正弦90应为1，实际 {other:?}"),
        }
        func.value = "平方根".into();
        func.left_text = "-1".into();
        assert!(eval(&func, &mut vars).is_err());
        // 变量/模块独立分类，逻辑里不再有变量/模块节
        let cats = categories();
        let names: Vec<&str> = cats.iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["硬件", "感知", "逻辑", "循环", "数学",
                                "数据", "变量", "模块"]);
        // 嵌入比较块父槽宽随缩放后块宽自适应（左右框完整绘制）
        let cmp = Block::new("compare", "比较", [48,209,88], ">=");
        let mut if_b = Block::new("if", "如果", [255,159,10], "");
        if_b.input = Some(Box::new(cmp.clone()));
        assert!((if_b.slot_w() - cmp.width() * EMBED_SCALE).abs() < 0.01);
        assert!(if_b.width() > Block::new("if", "如果", [255,159,10], "").width());
    }

    #[test]
    fn block_search_matching() {
        let if_b = Block::new("if", "如果", [255,159,10], "");
        assert!(block_matches_search("如果", "逻辑", "条件判断", &if_b));
        assert!(block_matches_search("条件", "逻辑", "条件判断", &if_b));
        assert!(block_matches_search("逻辑 如果", "逻辑", "条件判断", &if_b));
        assert!(!block_matches_search("循环", "逻辑", "条件判断", &if_b));
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        assert!(block_matches_search("大于", "数学", "数值与比较", &cmp));
        let var_b = variable_blocks("speed")[0].clone();
        assert!(block_matches_search("speed", "变量", "变量", &var_b));
        assert!(block_matches_search("变量", "变量", "变量", &var_b));
    }

    #[test]
    fn flyout_long_block_truncation() {
        assert!(flyout_truncated(300.0, 212.0));
        assert!(!flyout_truncated(212.0, 212.0));
        assert!(!flyout_truncated(120.0, 212.0));
        // 截断块悬停必须弹出顶层预览（曾因条件写反永不触发）
        assert!(flyout_hover_preview(true, true, false));
        assert!(!flyout_hover_preview(true, false, false));
        assert!(!flyout_hover_preview(true, true, true));
        assert!(!flyout_hover_preview(false, true, false));
        // 积木栏占位侧栏：默认 232 不自动扩宽，拖右边缘改宽并钳制
        assert_eq!(FLYOUT_DEFAULT_WIDTH, 232.0);
        assert_eq!(flyout_width_clamp(232.0, 1400.0, 100.0, 350.0), 232.0);
        assert_eq!(flyout_width_clamp(100.0, 1400.0, 100.0, 350.0), 200.0);
        assert_eq!(flyout_width_clamp(900.0, 1400.0, 100.0, 350.0), 640.0);
        // 小窗口上限收窄保画布：1200-100-350-240=510
        assert_eq!(flyout_width_clamp(900.0, 1200.0, 100.0, 350.0), 510.0);
        assert_eq!(flyout_width_clamp(f32::NAN, 1400.0, 100.0, 350.0), 232.0);
        // 拖宽：起始宽 + 位移；拖过头钳到上下限
        assert_eq!(flyout_resized_width(232.0, 148.0, 1400.0, 100.0, 350.0),
                   380.0);
        assert_eq!(flyout_resized_width(232.0, -100.0, 1400.0, 100.0, 350.0),
                   200.0);
        assert_eq!(flyout_resized_width(232.0, 900.0, 1400.0, 100.0, 350.0),
                   640.0);
        // 拖宽到 380 后长积木（如串口初始化约 340）不再截断
        assert!(!flyout_truncated(340.0, 380.0 - 32.0));
        // 拖宽判定以积木栏/画布分割线（画布网格左缘）为中心跨线，
        // 不再整条压在积木栏内侧偏左、压住滚动条
        let fly = egui::Rect::from_min_max(
            egui::pos2(100.0, 40.0), egui::pos2(332.0, 800.0));
        let handle = flyout_resize_handle_rect(fly, Some(340.0));
        assert_eq!(handle.center().x, 340.0);
        assert_eq!(handle.width(), 12.0);
        assert!(handle.left() > fly.right() - 10.0);
        // 首帧无画布左缘/异常值退回积木栏右缘为中心
        assert_eq!(flyout_resize_handle_rect(fly, None).center().x, 332.0);
        assert_eq!(flyout_resize_handle_rect(fly, Some(900.0))
            .center().x, 332.0);
    }

    #[test]
    fn extension_system() {
        // 通用功能模块七个，id 唯一；智能小车/传感器与
        // 开发板 app 已去掉
        let exts = builtin_extensions();
        assert_eq!(exts.len(), 7);
        let ids: Vec<&str> = exts.iter().map(|e| e.id.as_str()).collect();
        for id in ["servo", "led", "buzzer", "motor",
                   "display", "joystick", "wifi"] {
            assert!(ids.contains(&id), "缺扩展 {id}");
        }
        for id in ["smart_car", "sensors"] {
            assert!(!ids.contains(&id), "模块 {id} 应已删除");
        }
        for id in ["board_openmv", "board_k230", "board_esp32",
                   "board_arduino", "board_pico", "board_smart_car"] {
            assert!(!ids.contains(&id), "开发板 app {id} 应已去掉");
        }
        for ext in &exts {
            assert!(ext.available, "模块 {} 应已开通", ext.id);
        }
        for ext in &exts {
            assert!(!ext.category.is_empty() && !ext.icon.is_empty(),
                    "扩展 {} 缺分类/图标", ext.id);
        }
        // GitHub 导入链接换算：仓库主页读根目录模块文件，
        // blob/raw 直达 .json，非 GitHub/非 json 拒绝
        assert_eq!(github_module_urls("https://github.com/xu020301/my-mod")
            .unwrap(),
            vec!["https://api.github.com/repos/xu020301/my-mod/contents/robotblocks-extension.json".to_string(),
                 "https://api.github.com/repos/xu020301/my-mod/contents/extension.json".to_string()]);
        assert_eq!(github_module_urls(
            "https://github.com/xu020301/my-mod.git/").unwrap().len(), 2);
        assert_eq!(github_module_urls(
            "github.com/xu020301/my-mod/blob/main/mod.json").unwrap(),
            vec!["https://raw.githubusercontent.com/xu020301/my-mod/main/mod.json".to_string()]);
        assert_eq!(github_module_urls(
            "git@github.com:xu020301/my-mod.git").unwrap().len(), 2);
        assert!(github_module_urls("https://example.com/a/b").is_err());
        assert!(github_module_urls("http://github.com/a/b").is_err());
        assert!(github_module_urls(
            "https://github.com/a/b/blob/main/readme.md").is_err());
        assert!(github_module_urls("https://github.com/onlyowner").is_err());
        // 本地加号格导入：.json 文件走与 GitHub 同一校验，
        // 非 json/坏 JSON/超限拒绝，空分类回填本地导入
        let local_json = r#"{"id":"local_mod","name":"本地模块",
            "description":"","category":"","icon":"","tags":"",
            "available":true,"colour":[0,122,255],"sections":[
            {"title":"示例","blocks":[{"kind":"ext_local_run",
            "label":"本地运行","default_value":"","has_param":false,
            "expr":false,"bool_expr":false,"code":"local.run()",
            "sim":null,"param_text":false}]}]}"#;
        let local_path = std::env::temp_dir().join(format!(
            "robotblocks-local-module-{}.json", std::process::id()));
        std::fs::write(&local_path, local_json).unwrap();
        let local_ext = load_local_module(&local_path, &exts).unwrap();
        assert_eq!(local_ext.id, "local_mod");
        assert_eq!(local_ext.category, "本地导入");
        assert_eq!(local_ext.icon, "本");
        let _ = std::fs::remove_file(&local_path);
        assert!(load_local_module(
            std::path::Path::new("module.txt"), &exts).is_err());
        assert!(parse_module_json("{bad", &exts, "本地导入",
            "本地 自定义", "").is_err());
        assert!(parse_module_json(&" ".repeat(512 * 1024 + 1),
            &exts, "本地导入", "本地 自定义", "").is_err());
        let mut recent = vec!["servo".to_string()];
        push_recent(&mut recent, "led");
        push_recent(&mut recent, "servo");
        assert_eq!(recent, vec!["servo".to_string(), "led".to_string()]);
        // 文本参数代码自动加引号；新扩展模拟值/布尔形状
        let show = Block::new("ext_display_text", "屏幕显示文本",
                              [0,150,136], "你好");
        assert_eq!(show.code(0), "display.show_text(\"你好\")\n");
        let wifi = Block::new("ext_wifi_connected", "WiFi已连接",
                              [33,150,243], "");
        assert!(wifi.is_bool_expr());
        let joy_x = Block::new("ext_joy_x", "摇杆X轴", [255,87,34], "");
        let mut vars0 = HashMap::new();
        let mut out0 = Vec::new();
        assert_eq!(joy_x.eval_expr(&mut vars0, &mut out0,
                                   &HashMap::new(), 0),
                   Ok(Value::Num(512.0)));
        let mut kinds = Vec::new();
        for ext in exts.iter().filter(|e| e.available) {
            assert!(ext.block_count() > 0);
            let cat = ext.to_category();
            assert_eq!(cat.name, ext.name);
            assert_eq!(cat.colour, ext.colour);
            for sec in &ext.sections {
                for b in &sec.blocks {
                    assert!(!kinds.contains(&b.kind), "kind 重复 {}", b.kind);
                    kinds.push(b.kind.clone());
                    // 注册表可查且回填所属扩展
                    let def = ext_block_def(&b.kind).unwrap();
                    assert_eq!(def.extension_id, ext.id);
                }
            }
        }
        // 语句块：形状/参数/代码模板（双槽引脚+角度）
        let mut fwd = Block::new("ext_servo_angle",
                                 "舵机转到 引脚 角度", [63,81,181], "90");
        fwd.left_text = "9".into();
        assert_eq!(fwd.shape(), Shape::Statement);
        assert!(fwd.has_param());
        assert!(fwd.is_two_slot());
        assert_eq!(fwd.code(0), "servo.angle(\"9\", 90)\n");
        let stop = Block::new("ext_servo_stop", "舵机停止 引脚",
                              [63,81,181], "9");
        assert!(stop.has_param());
        assert_eq!(stop.code(0), "servo.stop(\"9\")\n");
        // 摇杆表达式：引脚槽 + 模拟值 + 代码生成；
        // 按下为布尔六边形
        let mut joy = Block::new("ext_joy_x", "摇杆X轴 引脚",
                                 [255,87,34], "");
        joy.left_text = "A0".into();
        assert_eq!(joy.shape(), Shape::Expr);
        assert!(joy.is_unary_expr());
        assert_eq!(joy.expr_code(), "joystick.x(\"A0\")");
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        assert_eq!(joy.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(512.0)));
        let mut btn = Block::new("ext_joy_pressed", "摇杆按下 引脚",
                                 [255,87,34], "");
        btn.left_text = "2".into();
        assert!(btn.is_bool_expr());
        assert_eq!(btn.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Bool(false)));
        // 画布残留收集（停用报错依据）
        let mut chain = fwd.clone();
        chain.next = Some(Box::new(stop.clone()));
        assert_eq!(ext_kinds_in_canvas(&[chain]),
                   vec!["ext_servo_angle".to_string(),
                        "ext_servo_stop".to_string()]);
        // 扩展定义可 JSON 往返（外部扩展接口）
        let json = serde_json::to_string(&exts[0]).unwrap();
        let back: Extension = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "servo");
        assert!(back.available);
        assert_eq!(back.block_count(), exts[0].block_count());
        // 旧 JSON 无 available 字段默认已开通（兼容）
        let old: Extension = serde_json::from_str(
            r#"{"id":"x","name":"旧","colour":[1,2,3],"sections":[]}"#).unwrap();
        assert!(old.available);
    }


    #[test]
    fn output_error_lines_marked_red() {
        // 内部报错自动识别标红
        assert!(OutputLine::new("错误：空值：输出框没有填".into()).error);
        assert!(OutputLine::new("执行失败：找不到命令".into()).error);
        assert!(OutputLine::new("Error: boom".into()).error);
        // 正常输出/提示不标，渲染保持默认色
        assert!(!OutputLine::new("42".into()).error);
        assert!(!OutputLine::new("提示：没有程序开始帽子块".into()).error);
        assert!(!OutputLine::new("> dir".into()).error);
        assert!(!OutputLine::new("已保存：a.rblocks".into()).error);
        // 终端 stderr 不看文本长相，强制标红
        assert!(OutputLine::error("'foo' 不是内部或外部命令".into()).error);
        assert!(OutputLine::error("Traceback (most recent call last):".into())
            .error);
    }

    #[test]
    fn serial_disconnect_detection() {
        // 已连接端口还在枚举里 = 未断开；拔掉后枚举消失 = 断开
        let ports = vec!["COM3".to_string(), "COM5".to_string()];
        assert!(serial_port_present(&ports, "COM3"));
        assert!(!serial_port_present(&ports, "COM4"));
        assert!(!serial_port_present(&[], "COM3"));
        assert!(!serial_port_present(&ports, ""));
        // 读超时/无数据不算断开，设备移除类错误才算
        assert!(serial_read_is_timeout(std::io::ErrorKind::TimedOut));
        assert!(serial_read_is_timeout(std::io::ErrorKind::WouldBlock));
        assert!(!serial_read_is_timeout(std::io::ErrorKind::BrokenPipe));
        assert!(!serial_read_is_timeout(std::io::ErrorKind::NotFound));
    }

    #[test]
    fn terminal_serial_monitor_shortcut_toggle() {
        // 终端快捷「串口监视」：关->开置 just_opened，
        // 防按钮在窗口外、同帧点外判定误关刚打开的窗口
        assert_eq!(serial_monitor_toggle(false), (true, true));
        // 开->关不置 just_opened
        assert_eq!(serial_monitor_toggle(true), (false, false));
    }

    #[test]
    fn serial_monitor_copy_and_wrapping() {
        // 一行拆两包不提前断行；半行显示在整段文本末尾可复制
        let (mut log, mut partial, mut pending, mut skip) =
            (Vec::new(), String::new(), Vec::new(), false);
        let (mut resync, mut ansi) = (0u16, 0u8);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, b"temp=2");
        assert!(log.is_empty());
        assert_eq!(serial_log_text(&log, &partial), "temp=2");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, b"5.5\r\n\r\nnext\n");
        // \r\n 只换一次行，中间空行保留
        assert_eq!(log, vec!["temp=25.5", "", "next"]);
        assert_eq!(serial_log_text(&log, &partial),
                   "temp=25.5\n\nnext");
        // \r 与 \n 分属两包也不多空行；单独 \r 也换行
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, b"a\r");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, b"\nb\rc\n");
        assert_eq!(&log[3..], ["a", "b", "c"]);
        // 多字节中文跨包截断不乱码
        let zh = "温度".as_bytes();
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, &zh[..2]);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, &zh[2..]);
        assert_eq!(partial, "温度");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi, b"\n");
        assert_eq!(log.last().unwrap(), "温度");
    }


    #[test]
    fn serial_monitor_boot_garble_resync() {
        // 连接/重连后启动乱码（非法/控制字节夹可打印碎片）
        // 紧贴第一行正常日志：整段丢弃，日志直接显示
        let (mut log, mut partial, mut pending, mut skip) =
            (Vec::new(), String::new(), Vec::new(), false);
        let (mut resync, mut ansi) = (2048u16, 0u8);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b"\xff\xfe}}\x01\x80\"#=\x02?.-\xffBn#\xff\xfe\
                              I (5369) wifi: Wait");
        assert_eq!(resync, 0);
        assert!(log.is_empty());
        assert_eq!(partial, "I (5369) wifi: Wait");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b" for next scan\r\n\
                              I (7779) wifi: Wait for next scan\r\n");
        assert_eq!(log, vec![
            "I (5369) wifi: Wait for next scan",
            "I (7779) wifi: Wait for next scan"]);
        // 干净短行分两包到达不被当乱码丢掉
        let (mut log, mut partial, mut pending, mut skip) =
            (Vec::new(), String::new(), Vec::new(), false);
        let (mut resync, mut ansi) = (2048u16, 0u8);
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b"temp=2");
        assert!(log.is_empty() && partial.is_empty());
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b"5.5\r\n");
        assert_eq!(log, vec!["temp=25.5"]);
        // 同步后 ANSI 颜色码/控制/非法字节不进日志，中文保留；
        // ANSI 序列拆在两包之间也不漏出参数碎片
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            "\x1b[32m温度=25\x1b[0m\x00\xff\r\n".as_bytes());
        assert_eq!(log.last().unwrap(), "温度=25");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b"\x1b[3");
        serial_append_chunk(&mut log, &mut partial, &mut pending,
                            &mut skip, &mut resync, &mut ansi,
                            b"1mOK\r\n");
        assert_eq!(log.last().unwrap(), "OK");
        // 同步判定：干净行首/日志行/提示符可定位，纯乱码不可
        assert_eq!(serial_sync_start(b"hello board\r\n"), Some(0));
        assert_eq!(serial_sync_start(b"\xff\xfeI (1) a: b\r\n"),
                   Some(2));
        assert_eq!(serial_sync_start(b"\xff\xfe\x01\x02"), None);
    }

    #[test]
    fn serial_monitor_panel_resize_like_module_panel() {
        // 与模块面板同一套：八向缩放、边框跟鼠标、最小尺寸钳制
        // （串口监视最小 340x280，默认外框 420x380）
        let rect = egui::Rect::from_min_size(
            egui::pos2(100.0, 100.0), egui::vec2(420.0, 380.0));
        let min = egui::vec2(340.0, 280.0);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(516.0, 300.0), rect), 2);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(300.0, 476.0), rect), 8);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(516.0, 476.0), rect), 10);
        // 右/下放大：边框 = 起始边 + 位移，左上不动
        let r = panel_resized_rect(rect, 10, egui::vec2(120.0, 90.0), min);
        assert_eq!(r, egui::Rect::from_min_size(
            rect.min, egui::vec2(540.0, 470.0)));
        // 左/上缩小同步移左上，右下不动
        let r = panel_resized_rect(rect, 5, egui::vec2(40.0, 30.0), min);
        assert_eq!((r.min, r.max),
                   (egui::pos2(140.0, 130.0), rect.max));
        // 缩过头钳到最小尺寸，不反转不消失
        let r = panel_resized_rect(rect, 10,
            egui::vec2(-5000.0, -5000.0), min);
        assert_eq!(r.size(), min);
        let r = panel_resized_rect(rect, 5,
            egui::vec2(5000.0, 5000.0), min);
        assert_eq!(r.size(), min);
        assert_eq!(r.max, rect.max);
        // 外框/fixed_size 口径校准同模块面板：实际外框 = 目标外框，
        // 内容填满后日志区与常显滑动条贴右缘随外框缩放
        let chrome = ext_panel_measure_chrome(
            egui::vec2(436.0, 408.0), egui::vec2(420.0, 380.0));
        assert_eq!(ext_panel_fixed_size(rect.size(), chrome) + chrome,
                   rect.size());
        // 标题栏/状态行可拖，日志文本区不抢拖动（拖选复制优先），
        // 右缘缩放带不抢拖动
        let blank = vec![egui::Rect::from_min_size(
            egui::pos2(110.0, 140.0), egui::vec2(200.0, 18.0))];
        assert!(ext_panel_drag_zone(egui::pos2(200.0, 115.0), rect, &blank));
        assert!(ext_panel_drag_zone(egui::pos2(200.0, 149.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(300.0, 300.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(516.0, 115.0), rect, &blank));
    }

    #[test]
    fn hardware_generic_blocks() {
        // 硬件分类：通用基础齐全（引脚/串口/I2C/SPI/延时/中断/定时器），
        // 默认值填好（拖出来即可用），引脚下拉按 ATmega328P 编号
        let cats = categories();
        let hw = &cats[0];
        assert_eq!(hw.name, "硬件");
        let kinds: Vec<&str> = hw.sections.iter()
            .flat_map(|sec| sec.blocks.iter().map(|b| b.kind.as_str()))
            .collect();
        for kind in ["hw_pin", "hw_pin_mode", "hw_digital_write", "hw_pin_toggle",
                     "hw_digital_read", "hw_analog_read", "hw_pwm_write",
                     "hw_pwm_frequency", "hw_serial_init", "hw_serial_write",
                     "hw_serial_available", "hw_serial_read", "hw_i2c_init",
                     "hw_i2c_write", "hw_i2c_read", "hw_i2c_scan",
                     "hw_spi_init", "hw_spi_write", "hw_spi_transfer",
                     "hw_delay_ms", "hw_delay_us", "hw_millis", "hw_micros",
                     "hw_timer_start", "hw_timer_stop", "hw_timer_read",
                     "hw_interrupt_enable", "hw_interrupt_disable",
                     "hw_interrupt_triggered", "hw_interrupt_clear"] {
            assert!(kinds.contains(&kind), "硬件分类缺 {kind}");
        }
        for sec in &hw.sections {
            for b in &sec.blocks {
                if b.kind == "hw_pin" {
                    assert_eq!(b.value, "D13");
                    assert_eq!(b.dropdown_options(EditField::Value),
                               Some(MEGA328P_DIGITAL_PINS));
                    continue;
                }
                assert!(b.hw_spec().is_some(), "{}", b.kind);
                // 有参数的硬件块默认值不留空（运行时间除外）
                if b.has_param() {
                    assert!(!b.value.trim().is_empty()
                            || !b.left_text.trim().is_empty(),
                            "{} 默认值不应为空", b.kind);
                }
            }
        }
        // 引脚下拉按功能过滤：模拟只 A 口、PWM 只 PWM 脚、中断只 D2/D3
        let find = |kind: &str| hw.sections.iter()
            .flat_map(|sec| sec.blocks.iter())
            .find(|b| b.kind == kind).unwrap().clone();
        assert_eq!(find("hw_analog_read")
                       .dropdown_options(EditField::Left),
                   Some(MEGA328P_ANALOG_PINS));
        assert_eq!(find("hw_pwm_write")
                       .dropdown_options(EditField::Left),
                   Some(MEGA328P_PWM_PINS));
        assert_eq!(find("hw_interrupt_enable")
                       .dropdown_options(EditField::Left),
                   Some(MEGA328P_INTERRUPT_PINS));
        assert_eq!(find("hw_pin_mode")
                       .dropdown_options(EditField::Value),
                   Some(HW_PIN_MODES));
        assert_eq!(find("hw_serial_init")
                       .dropdown_options(EditField::Value),
                   Some(HW_BAUD_RATES));
        // 句式排版：一句话读顺
        assert_eq!(find("hw_pin_mode").prefix_label(), "将引脚");
        assert_eq!(find("hw_pin_mode").two_slot_mid(), "设为");
        assert_eq!(find("hw_digital_write").two_slot_mid(), "输出");
        // 文字间距：标签/中间词与槽之间留足空隙，右端不贴边
        let pwm = find("hw_pwm_write");
        assert!(pwm.slot_x() - Block::text_w(&pwm.prefix_label())
                >= BLOCK_LABEL_X + LABEL_SLOT_GAP);
        assert!(pwm.second_slot_x() - (pwm.slot_x() + pwm.first_slot_w())
                >= MID_LABEL_GAP + Block::text_w(pwm.two_slot_mid())
                   + MID_LABEL_GAP);
        assert!(pwm.width() - (pwm.second_slot_x() + pwm.slot_w())
                >= BLOCK_TRAILING_PAD);
        // 双槽后缀（初始化/Hz/毫秒）必须计入宽度，文字不出框
        for kind in ["hw_serial_init", "hw_pwm_frequency",
                     "hw_i2c_init", "hw_spi_init", "hw_timer_start"] {
            let b = find(kind);
            assert!(!b.suffix().is_empty(), "{kind} 应有后缀");
            assert!(b.width() >= b.second_slot_x() + b.slot_w()
                    + SUFFIX_GAP + Block::text_w(b.suffix())
                    + BLOCK_TRAILING_PAD,
                    "{kind} 后缀「{}」出框", b.suffix());
        }
        // 形状：读数为表达式（数字读/中断为布尔六边形），其余为语句
        let mut read = Block::hw("hw_digital_read", "引脚",
                                 [10,132,255], "D13", "");
        assert_eq!(read.shape(), Shape::Expr);
        assert!(read.is_bool_expr() && read.is_unary_expr());
        assert_eq!(read.expr_code(), "hw.digital_read(13)");
        // SPI 传输是双槽表达式 SPI【0】传输【255】，形状必须登记为 Expr，
        // 否则按语句绘制只剩 SPI【255】+ 长空白尾巴
        let spi = find("hw_spi_transfer");
        assert_eq!(spi.shape(), Shape::Expr);
        assert!(spi.is_binary_expr() && !spi.is_unary_expr());
        assert_eq!(spi.op_display(), "传输");
        assert!(spi.width() >= spi.cmp_right_rect(egui::Pos2::ZERO).right()
                + spi.expr_pad());
        // 代码生成：hw.* 通用接口占位，模式/电平归一化
        let mode = Block::hw("hw_pin_mode", "将引脚",
                             [10,132,255], "D13", "输出");
        assert_eq!(mode.code(0), "hw.pin_mode(13, \"output\")\n");
        let write = Block::hw("hw_digital_write", "引脚",
                              [10,132,255], "D13", "高电平");
        assert_eq!(write.code(0), "hw.digital_write(13, 1)\n");
        let serial = Block::hw("hw_serial_write", "串口",
                               [10,132,255], "0", "hello");
        assert_eq!(serial.code(0), "hw.serial_write(0, \"hello\")\n");
        let i2c = Block::hw("hw_i2c_write", "I2C",
                            [10,132,255], "0", "0x3C, 0, 255");
        assert_eq!(i2c.code(0), "hw.i2c_write(0, 0x3C, 0, 255)\n");
        // 试运行模拟状态：写高电平后数字读为真；串口队列/I2C 寄存器回读
        let mut chain = mode.clone();
        let mut print = Block::new("text_print", "输出", [255,159,10], "");
        print.input = Some(Box::new(read.clone()));
        let mut w = write.clone();
        w.next = Some(Box::new(print));
        chain.next = Some(Box::new(w));
        let (_, out) = run_block(&chain);
        assert_eq!(out, vec!["True".to_string()], "{out:?}");
        let mut vars = HashMap::new();
        let mut out = Vec::new();
        let modules = HashMap::new();
        let sw = Block::hw("hw_serial_write", "串口",
                           [10,132,255], "0", "abc");
        sw.run(&mut vars, &mut out, &modules, 0, 0, 0);
        let avail = Block::hw("hw_serial_available", "串口",
                              [10,132,255], "0", "");
        assert_eq!(avail.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(3.0)));
        i2c.run(&mut vars, &mut out, &modules, 0, 0, 0);
        let i2c_read = Block::hw("hw_i2c_read", "I2C 读寄存器",
                                 [10,132,255], "0, 0x3C, 0", "");
        assert_eq!(i2c_read.eval_expr(&mut vars, &mut out, &modules, 0),
                   Ok(Value::Num(255.0)));
        // 空值/参数个数/范围真报错，不装样子
        let empty = Block::new("hw_pin_mode", "将引脚",
                               [10,132,255], "");
        let (_, out) = run_block(&empty);
        assert!(out.iter().any(|l| l.contains("参数应为 2 个")), "{out:?}");
        let bad_pwm = Block::hw("hw_pwm_write", "引脚",
                                [10,132,255], "D9", "300");
        let (_, out) = run_block(&bad_pwm);
        assert!(out.iter().any(|l| l.contains("占空比")), "{out:?}");
        // 引脚块：代码 D13->13/A0 保留，试运行 A0=14；可嵌入参数槽
        let pin = Block::new("hw_pin", "引脚", [10,132,255], "D13");
        assert_eq!(pin.expr_code(), "13");
        assert_eq!(pin.expr_text(), "引脚 D13");
        let pin_a = Block::new("hw_pin", "引脚", [10,132,255], "A0");
        assert_eq!(pin_a.expr_code(), "A0");
        assert_eq!(pin_a.eval_expr(&mut HashMap::new(), &mut Vec::new(),
                                   &HashMap::new(), 0),
                   Ok(Value::Num(14.0)));
        // 自定义引脚（其它主板）：下拉外可输入 GPIO21/PA5/38 等，
        // 归一后代码/试运行同一标识；不合法名拒绝
        assert!(find("hw_pin_mode").is_pin_field(EditField::Left));
        assert!(find("hw_pin").is_pin_field(EditField::Value));
        assert!(!find("hw_pin_mode").is_pin_field(EditField::Value));
        assert!(!find("hw_serial_init").is_pin_field(EditField::Left));
        assert_eq!(Block::hw_custom_pin(" gpio 21 ").as_deref(),
                   Some("GPIO21"));
        assert_eq!(Block::hw_custom_pin("pa5").as_deref(), Some("PA5"));
        assert_eq!(Block::hw_custom_pin("038").as_deref(), Some("38"));
        assert_eq!(Block::hw_custom_pin("P1_13").as_deref(),
                   Some("P1_13"));
        assert_eq!(Block::hw_custom_pin(""), None);
        assert_eq!(Block::hw_custom_pin("GPIO+1"), None);
        assert_eq!(Block::hw_custom_pin("21A"), None);
        let custom_mode = Block::hw("hw_pin_mode", "将引脚",
                                    [10,132,255], "GPIO21", "输出");
        assert_eq!(custom_mode.code(0),
                   "hw.pin_mode(GPIO21, \"output\")\n");
        let custom_write = Block::hw("hw_digital_write", "引脚",
                                     [10,132,255], "PA5", "高电平");
        let mut custom_read = Block::hw("hw_digital_read", "引脚",
                                        [10,132,255], "pa5", "");
        let mut chain2 = custom_write.clone();
        let mut print2 = Block::new("text_print", "输出",
                                    [255,159,10], "");
        print2.input = Some(Box::new(custom_read.clone()));
        chain2.next = Some(Box::new(print2));
        let (_, out) = run_block(&chain2);
        assert_eq!(out, vec!["True".to_string()], "{out:?}");
        custom_read.left_text = "38".into();
        assert_eq!(custom_read.expr_code(), "hw.digital_read(38)");
        let pin_custom = Block::new("hw_pin", "引脚",
                                    [10,132,255], "GPIO21");
        assert_eq!(pin_custom.expr_code(), "GPIO21");
        assert_eq!(pin_custom.eval_expr(&mut HashMap::new(),
                                        &mut Vec::new(),
                                        &HashMap::new(), 0),
                   Ok(Value::Str("GPIO21".into())));
        // 混合大小写标识符仍是变量引用，不被当引脚字面量大写
        assert_eq!(Block::hw_code_arg("my_pin", 'p'), "my_pin");
        // 旧存档逗号参数仍兼容
        let old = Block::new("hw_pin_mode", "将引脚",
                             [10,132,255], "13, 输出");
        assert_eq!(old.code(0), "hw.pin_mode(13, \"output\")\n");
        assert!(block_has_hw(&chain));
        assert!(block_matches_search("引脚 高电平", "硬件", "引脚", &write));
    }

    #[test]
    fn hw_locked_dropdown_slots() {
        let hw = |kind: &str, left: &str, value: &str|
            Block::hw(kind, "硬件", [10,132,255], left, value);
        // 枚举/资源编号槽锁定：模式/电平/波特率/触发/总线/定时器编号
        for (kind, field) in [
            ("hw_pin_mode", EditField::Value),
            ("hw_digital_write", EditField::Value),
            ("hw_serial_init", EditField::Value),
            ("hw_interrupt_enable", EditField::Value),
            ("hw_timer_stop", EditField::Value),
            ("hw_serial_available", EditField::Left),
            ("hw_serial_read", EditField::Left),
            ("hw_i2c_scan", EditField::Left),
            ("hw_spi_transfer", EditField::Left),
            ("hw_timer_read", EditField::Left),
        ] {
            assert!(hw(kind, "0", "0").slot_locked(field),
                    "{kind} 应锁定");
        }
        // 引脚与数值槽不锁：引脚可变量/引脚块，数值可表达式计算
        for (kind, field) in [
            ("hw_pin_toggle", EditField::Value),
            ("hw_digital_read", EditField::Left),
            ("hw_analog_read", EditField::Left),
            ("hw_pwm_write", EditField::Value),
            ("hw_pwm_frequency", EditField::Value),
            ("hw_serial_write", EditField::Value),
            ("hw_spi_transfer", EditField::Right),
            ("hw_delay_ms", EditField::Value),
        ] {
            assert!(!hw(kind, "0", "0").slot_locked(field),
                    "{kind} 不应锁定");
        }
        // 锁定槽不生成吸附目标，自由槽照常生成
        let var = Block::var_block("var_get", "变量 A".into(),
                                   [255,55,95], "", "A");
        for kind in ["hw_pin_mode", "hw_serial_init",
                     "hw_digital_write", "hw_interrupt_enable"] {
            let host = hw(kind, "D13", "输出");
            let mut ts = Vec::new();
            collect_targets(&host, egui::Pos2::ZERO, 0,
                            &mut Vec::new(), &mut ts);
            assert!(!ts.iter().any(|t| matches!(t.kind,
                SnapKind::Input | SnapKind::HeaderInput)),
                "{kind} 锁定槽不应有吸附目标");
            let slot = host.slot_rect(egui::Pos2::ZERO).center();
            let pos = slot - egui::vec2(2.0, EXPR_H / 2.0);
            assert!(find_snap(&ts, &var, pos).is_none(),
                    "{kind} 变量不应吸入锁定槽");
        }
        let host = hw("hw_pwm_write", "D9", "128");
        let mut ts = Vec::new();
        collect_targets(&host, egui::Pos2::ZERO, 0,
                        &mut Vec::new(), &mut ts);
        let slot = host.slot_rect(egui::Pos2::ZERO).center();
        let pos = slot - egui::vec2(2.0, EXPR_H / 2.0);
        assert!(find_snap(&ts, &var, pos).is_some(),
                "占空比数值槽应可嵌入变量");
        // 收纳路径：锁定语句压到独立表达式上不收纳，自由语句可收纳
        let mut ts = Vec::new();
        collect_targets(&var, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let locked = hw("hw_serial_init", "0", "115200");
        assert!(find_snap(&ts, &locked,
                          egui::pos2(120.0, 200.0 - BLOCK_H)).is_none(),
                "波特率锁定不应收纳变量");
        assert!(find_snap(&ts, &host,
                          egui::pos2(120.0, 200.0 - BLOCK_H)).is_some(),
                "占空比应可收纳变量");
        // apply_snap 兜底：手工构造锁定目标也拒绝且不丢块
        let mut canvas = vec![hw("hw_pin_mode", "D0", "输出"),
                              var.clone()];
        let target = SnapTarget { head: 0, path: vec![],
            kind: SnapKind::Input,
            rect: egui::Rect::from_min_size(egui::Pos2::ZERO,
                                            egui::vec2(40.0, 28.0)),
            bool_slot: false,
            capture: egui::Rect::from_min_size(egui::Pos2::ZERO,
                                               egui::Vec2::ZERO),
            flex: false };
        assert!(apply_snap(&mut canvas, 1, &target).is_none());
        assert_eq!(canvas.len(), 2);
        assert!(canvas[0].input.is_none());
        // 旧存档/导入误嵌清理：弹出表达式、恢复下拉默认值
        let mut mode = hw("hw_pin_mode", "D0", "");
        mode.input = Some(Box::new(
            Block::new("hw_pin", "引脚", [10,132,255], "D5")));
        let mut serial = hw("hw_serial_init", "0", "");
        serial.input = Some(Box::new(var.clone()));
        let mut blocks = vec![mode, serial];
        sanitize_locked_slots(&mut blocks);
        assert_eq!(blocks.len(), 4, "弹出的两块应保留在画布");
        assert!(blocks[0].input.is_none());
        assert_eq!(blocks[0].value, "输出");
        assert!(blocks[1].input.is_none());
        assert_eq!(blocks[1].value, "115200");
        assert_eq!(blocks[0].code(0), "hw.pin_mode(0, \"output\")\n");
        assert_eq!(blocks[1].code(0), "hw.serial_init(0, 115200)\n");
    }

    #[test]
    fn ext_panel_drag_follows_mouse() {
        let rect = egui::Rect::from_min_size(
            egui::pos2(100.0, 100.0), egui::vec2(820.0, 700.0));
        let blank = vec![egui::Rect::from_min_size(
            egui::pos2(110.0, 140.0), egui::vec2(800.0, 18.0))];
        // 标题栏可拖，关闭按钮区不拖
        assert!(ext_panel_drag_zone(egui::pos2(300.0, 115.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(900.0, 115.0), rect, &blank));
        // 空白拖动条可拖，列表控件区不拖，面板外不拖
        assert!(ext_panel_drag_zone(egui::pos2(400.0, 149.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(400.0, 400.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(50.0, 115.0), rect, &blank));
        // 绝对抓取偏移：指针移到哪面板左上跟到哪，无增量丢失
        let grab = egui::pos2(300.0, 115.0) - rect.min;
        let screen = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0), egui::vec2(1600.0, 1000.0));
        assert_eq!(clamp_ext_panel_pos(
            egui::pos2(700.0, 500.0) - grab, rect.size(), screen),
            egui::pos2(500.0, 485.0));
        // 拖出屏幕钳制，标题栏可抓回
        let clamped = clamp_ext_panel_pos(
            egui::pos2(-5000.0, -5000.0), rect.size(), screen);
        assert!(clamped.x >= screen.left() - rect.width() + 90.0);
        assert_eq!(clamped.y, screen.top());
        // 八向缩放判定：四边四角，内部与远处无
        assert_eq!(ext_panel_resize_dirs(egui::pos2(104.0, 400.0), rect), 1);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(916.0, 400.0), rect), 2);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 104.0), rect), 4);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 796.0), rect), 8);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(104.0, 104.0), rect), 5);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(916.0, 796.0), rect), 10);
        assert_eq!(ext_panel_resize_dirs(egui::pos2(400.0, 400.0), rect), 0);
        // 左/上缩放同步移左上，右/下只改尺寸，最小尺寸钳制
        let r = ext_panel_resized_rect(rect, 1, egui::vec2(-60.0, 0.0));
        assert_eq!((r.left(), r.width()), (40.0, 880.0));
        let r = ext_panel_resized_rect(rect, 4, egui::vec2(0.0, 50.0));
        assert_eq!((r.top(), r.height()), (150.0, 650.0));
        let r = ext_panel_resized_rect(rect, 10,
            egui::vec2(-5000.0, -5000.0));
        assert_eq!(r.size(), egui::vec2(560.0, 420.0));
        // 往下拉边框跟鼠标：面板已接近屏高也不被屏幕封顶卡住，
        // 下边 = 起始下边 + 位移（抓取偏移恒定）
        let r = ext_panel_resized_rect(rect, 8, egui::vec2(0.0, 400.0));
        assert_eq!(r.bottom(), rect.bottom() + 400.0);
        assert_eq!(r.top(), rect.top());
        // 外框/fixed_size 口径校准：fixed = 外框 - 实测 chrome，
        // 实际外框 = fixed + chrome = 目标外框
        let chrome = ext_panel_measure_chrome(
            egui::vec2(836.0, 728.0), egui::vec2(820.0, 700.0));
        assert_eq!(chrome, egui::vec2(16.0, 28.0));
        assert_eq!(ext_panel_fixed_size(rect.size(), chrome) + chrome,
                   rect.size());
        // 缩放带不抢拖动：左缘/顶缘按下是缩放不是拖动
        assert!(!ext_panel_drag_zone(egui::pos2(104.0, 115.0), rect, &blank));
        assert!(!ext_panel_drag_zone(egui::pos2(300.0, 104.0), rect, &blank));
        // 三点独立排在三个子面板之上、与顶部标题一样按窗口
        // 外框中心居中：横向锚点是外框中心，不是内容行中心。
        // 内容行随子面板变窄（右缘缩进）时行中心左移，三点
        // 中心仍恒等于外框中心，切换子面板不偏移；纵向取行
        // 中心，尺寸固定不漂移
        let frame_center_x = 510.0; // 外框 100..920 的中心
        let wide_row = egui::Rect::from_min_size(
            egui::pos2(118.0, 140.0), egui::vec2(784.0, 24.0));
        let narrow_row = egui::Rect::from_min_size(
            egui::pos2(118.0, 140.0), egui::vec2(757.0, 24.0));
        let wide = ext_panel_tab_dots_rect(wide_row, frame_center_x);
        let narrow = ext_panel_tab_dots_rect(narrow_row,
                                             frame_center_x);
        assert_eq!(wide.size(), egui::vec2(84.0, 20.0));
        assert_eq!(narrow.size(), wide.size());
        assert_eq!(wide.center().x, frame_center_x);
        assert_eq!(narrow.center().x, frame_center_x);
        assert_ne!(narrow.center().x, narrow_row.center().x);
        assert_eq!(narrow.center().y, narrow_row.center().y);
        // 三点只有当前选中的子面板发光，未选中灯灭
        for (tab, on_index) in [("modules", 0usize),
                                ("ai_config", 1), ("code", 2)] {
            for index in 0..3 {
                assert_eq!(ext_panel_tab_dot_on(tab, index),
                           index == on_index);
            }
        }
        assert!(!ext_panel_tab_dot_on("unknown", 0));
        // 切换抖动回归：chrome 首帧校准后冻结，之后三页签内容
        // 把实测外框撑成不同尺寸也不许改 chrome/fixed_size；
        // 三点中心只由状态几何决定，切换恒定（旧版每帧实测
        // 回写 chrome+pos，内容撑缩与 fixed_size 互相追赶振荡）
        let state_pos = egui::pos2(100.0, 80.0);
        let state_size = egui::vec2(820.0, 700.0);
        let fixed0 = ext_panel_fixed_size(state_size,
                                          egui::vec2(16.0, 16.0));
        let (chrome, calibrated) = ext_panel_calibrate_chrome(
            egui::vec2(16.0, 16.0), false,
            egui::vec2(820.0, 712.0), fixed0);
        assert!(calibrated);
        assert_eq!(chrome, egui::vec2(16.0, 28.0));
        let fixed = ext_panel_fixed_size(state_size, chrome);
        for measured in [egui::vec2(820.0, 700.0),
                         egui::vec2(840.0, 716.0),
                         egui::vec2(820.0, 688.0),
                         egui::vec2(844.0, 724.0)] {
            let (c, cal) = ext_panel_calibrate_chrome(
                chrome, calibrated, measured, fixed);
            assert!(cal);
            assert_eq!(c, chrome);
            assert_eq!(ext_panel_fixed_size(state_size, c), fixed);
            let dots = ext_panel_tab_dots_rect(wide_row,
                state_pos.x + state_size.x / 2.0);
            assert_eq!(dots.center().x,
                       state_pos.x + state_size.x / 2.0);
        }
        // 字体抖动回归：面板几何量化整像素，分数位置/尺寸/chrome
        // 实测回写后不再帧间来回跳；奇数栏宽把手左上也落整像素
        assert_eq!(ext_panel_snap_pos(egui::pos2(100.4, 80.6)),
                   egui::pos2(100.0, 81.0));
        assert_eq!(ext_panel_snap_size(egui::vec2(820.4, 699.6)),
                   egui::vec2(820.0, 700.0));
        let frac_chrome = ext_panel_measure_chrome(
            egui::vec2(836.4, 727.6), egui::vec2(820.0, 700.0));
        assert_eq!(frac_chrome, egui::vec2(16.0, 28.0));
        assert_eq!(ext_panel_fixed_size(
            egui::vec2(820.4, 699.6), frac_chrome),
            egui::vec2(804.0, 672.0));
        let odd = ext_panel_tab_dots_rect(
            egui::Rect::from_min_size(egui::pos2(118.0, 140.0),
                                      egui::vec2(505.0, 24.0)),
            370.5);
        assert_eq!(odd.min, egui::pos2(329.0, 142.0));
        assert_eq!(clamp_ext_panel_pos(egui::pos2(100.4, 80.6),
            egui::vec2(820.0, 700.0),
            egui::Rect::from_min_size(egui::Pos2::ZERO,
                                      egui::vec2(1600.0, 900.0))),
            egui::pos2(100.0, 81.0));
    }

    #[test]
    fn module_panel_ai_and_code_reverse() {
        // AI 生成校验：围栏 JSON 可解析，available 强制 true
        let existing = builtin_extensions();
        let ai_json = "```json\n{\"id\":\"ai_test_board\",\"name\":\"测试板\",\
            \"colour\":[1,2,3],\"sections\":[{\"title\":\"控制\",\"blocks\":[\
            {\"kind\":\"ext_ai_test_run\",\"label\":\"运行 速度\",\
             \"has_param\":true,\"code\":\"board.run({param})\"},\
            {\"kind\":\"ext_ai_test_dist\",\"label\":\"距离\",\
             \"has_param\":false,\"expr\":true,\
             \"code\":\"board.distance()\",\"sim\":42.0}]}]}\n```";
        let parsed = parse_ai_extension(ai_json, &existing).unwrap();
        assert!(parsed.available);
        assert_eq!(parsed.block_count(), 2);
        assert_eq!(parsed.category, "AI生成");
        // kind 无 ext_ 前缀 / 与已有重复 / 表达式缺 sim 都拒绝
        let bad_kind = ai_json.replace("ext_ai_test_run", "run_fast");
        assert!(parse_ai_extension(&bad_kind, &existing)
            .unwrap_err().contains("ext_"));
        let dup = ai_json.replace("ext_ai_test_run", "ext_servo_angle");
        assert!(parse_ai_extension(&dup, &existing)
            .unwrap_err().contains("重复"));
        let no_sim = ai_json.replace(",\"sim\":42.0", "");
        assert!(parse_ai_extension(&no_sim, &existing)
            .unwrap_err().contains("sim"));
        assert!(parse_ai_extension("没有 json", &existing).is_err());
        // 动态注册：注册后注册表与全部扩展立即可查，无需重启
        register_extension(&parsed);
        assert_eq!(ext_block_def("ext_ai_test_run").unwrap()
            .extension_id, "ai_test_board");
        assert!(all_extensions().iter()
            .any(|e| e.id == "ai_test_board"));
        // 代码反向：赋值/for range/if-else/print 真解析真运行
        let (chain, vars, modules) = parse_python_to_blocks(
            "total = 0\nfor i in range(3):\n    total += i\n\
             if total >= 3:\n    print(total)\nelse:\n    print(\"small\")\n")
            .unwrap();
        assert!(vars.contains(&"total".to_string()));
        assert!(vars.contains(&"i".to_string()));
        assert!(modules.is_empty());
        assert_eq!(chain.kind, "var_set");
        let code = chain.code(0);
        assert!(code.contains("total = 0"), "{code}");
        assert!(code.contains("for i in range(0, (3 - 1) + 1):"), "{code}");
        assert!(code.contains("if total >= 3:"), "{code}");
        let mut run_vars = HashMap::new();
        let mut out = Vec::new();
        chain.run(&mut run_vars, &mut out, &HashMap::new(), 0, 0, 0);
        assert_eq!(out, vec!["3".to_string()]);
        // def/return/调用
        let (chain2, _, modules2) = parse_python_to_blocks(
            "def double(x):\n    return x * 2\nprint(double(21))\n")
            .unwrap();
        assert_eq!(modules2, vec!["double".to_string()]);
        let mut map = HashMap::new();
        collect_modules(&chain2, &mut map);
        let mut out2 = Vec::new();
        chain2.run(&mut HashMap::new(), &mut out2, &map, 0, 0, 0);
        assert_eq!(out2, vec!["42".to_string()]);
        // while -> 重复执行直到（条件取非）真运行
        let (chain3, _, _) = parse_python_to_blocks(
            "n = 0\nwhile n < 3:\n    n += 1\nprint(n)\n").unwrap();
        let mut out3 = Vec::new();
        chain3.run(&mut HashMap::new(), &mut out3, &HashMap::new(), 0, 0, 0);
        assert_eq!(out3, vec!["3".to_string()]);
        // 超出范围：报行号、全有或全无
        let err = parse_python_to_blocks("import unknown_lib_xyz\nprint(1)\n")
            .unwrap_err();
        assert!(err.contains("第 1 行"), "{err}");
        // 多参数 print / 字典 / 下标赋值 / 推导 / enumerate 真运行
        let (chain_p, _, _) = parse_python_to_blocks(
            "print(1, 2)\n").unwrap();
        let mut out_p = Vec::new();
        chain_p.run(&mut HashMap::new(), &mut out_p, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_p, vec!["1 2".to_string()]);
        assert!(parse_python_to_blocks("").is_err());
        let (chain_d, _, _) = parse_python_to_blocks(
            "d = {\"a\": 1}\nd[\"b\"] = 2\nprint(d[\"a\"] + d.get(\"b\"))\n")
            .unwrap();
        let mut out_d = Vec::new();
        chain_d.run(&mut HashMap::new(), &mut out_d, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_d, vec!["3".to_string()]);
        // 复杂素数筛：切片赋值/幂/整除/推导/enumerate/多参数 print
        let sieve_code = "def primes(limit):\n    sieve = [True] * (limit + 1)\n    sieve[0:2] = [False, False]\n    for i in range(2, int(limit ** 0.5) + 1):\n        if sieve[i]:\n            step = i\n            start = i * i\n            sieve[start:limit + 1:step] = [False] * ((limit - start) // step + 1)\n    return [i for i, ok in enumerate(sieve) if ok]\n\nresult = primes(50)\nprint(result)\nprint(\"count:\", len(result))\n";
        let (chain_s, _, _) = parse_python_to_blocks(sieve_code).unwrap();
        let mut map_s = HashMap::new();
        collect_modules(&chain_s, &mut map_s);
        let mut out_s = Vec::new();
        chain_s.run(&mut HashMap::new(), &mut out_s, &map_s, 0, 0, 0);
        assert_eq!(out_s, vec![
            "[2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47]"
                .to_string(),
            "count: 15".to_string()]);
        // 冒泡排序：下标赋值/读取 arr[j+1]/len/嵌套循环/交换
        let bubble_code = "def bubble_sort(arr):\n    n = len(arr)\n    for i in range(n):\n        for j in range(0, n - i - 1):\n            if arr[j] > arr[j + 1]:\n                arr[j], arr[j + 1] = arr[j + 1], arr[j]\n    return arr\n\nprint(bubble_sort([5, 2, 9, 1, 7]))\n";
        let (chain_b, _, _) = parse_python_to_blocks(bubble_code).unwrap();
        let mut map_b = HashMap::new();
        collect_modules(&chain_b, &mut map_b);
        let mut out_b = Vec::new();
        chain_b.run(&mut HashMap::new(), &mut out_b, &map_b, 0, 0, 0);
        assert_eq!(out_b, vec!["[1, 2, 5, 7, 9]".to_string()]);
        // 快速排序：arr[0] 赋值/arr[1:] 切片推导/递归调用/列表拼接 return
        let quick_code = "def quick_sort(arr):\n    if len(arr) <= 1:\n        return arr\n    pivot = arr[0]\n    left = [x for x in arr[1:] if x < pivot]\n    right = [x for x in arr[1:] if x >= pivot]\n    return quick_sort(left) + [pivot] + quick_sort(right)\n\ndata = [38, 27, 43, 3, 9, 82, 10]\nprint(quick_sort(data))\n";
        let (chain_q, _, _) = parse_python_to_blocks(quick_code).unwrap();
        let mut map_q = HashMap::new();
        collect_modules(&chain_q, &mut map_q);
        let mut out_q = Vec::new();
        chain_q.run(&mut HashMap::new(), &mut out_q, &map_q, 0, 0, 0);
        assert_eq!(out_q, vec!["[3, 9, 10, 27, 38, 43, 82]".to_string()]);
        // 下标读取全面位置：嵌套下标/负下标/return 下标/推导内下标
        let (chain_i, _, _) = parse_python_to_blocks(
            "grid = [[1, 2], [3, 4]]\nprint(grid[1][0] + grid[-1][-1])\nprint([grid[i][1] for i in range(2)])\n")
            .unwrap();
        let mut out_i = Vec::new();
        chain_i.run(&mut HashMap::new(), &mut out_i, &HashMap::new(), 0, 0, 0);
        assert_eq!(out_i, vec!["7".to_string(), "[2, 4]".to_string()]);
        // 二分查找：括号表达式 + 整除 mid = (lo + hi) // 2、arr[mid] 比较
        let bin_code = "def binary_search(arr, target):\n    lo = 0\n    hi = len(arr) - 1\n    while lo <= hi:\n        mid = (lo + hi) // 2\n        if arr[mid] == target:\n            return mid\n        elif arr[mid] < target:\n            lo = mid + 1\n        else:\n            hi = mid - 1\n    return -1\n\nprint(binary_search([1, 3, 5, 7, 9, 11], 7))\nprint(binary_search([1, 3, 5, 7, 9, 11], 4))\nprint((2 + 3) ** 2)\n";
        let (chain_bin, _, _) = parse_python_to_blocks(bin_code).unwrap();
        let mut map_bin = HashMap::new();
        collect_modules(&chain_bin, &mut map_bin);
        let mut out_bin = Vec::new();
        chain_bin.run(&mut HashMap::new(), &mut out_bin, &map_bin, 0, 0, 0);
        assert_eq!(out_bin, vec!["3".to_string(), "-1".to_string(),
                                  "25".to_string()]);
        // Dijkstra：字典推导/嵌套字典/items 解包/not in/while
        let dijkstra_code = "def dijkstra(graph, start):\n    dist = {node: 9999 for node in graph}\n    dist[start] = 0\n    visited = []\n    while len(visited) < len(graph):\n        u = None\n        best = 9999\n        for node in graph:\n            if node not in visited and dist[node] < best:\n                best = dist[node]\n                u = node\n        visited.append(u)\n        for v, w in graph[u].items():\n            if dist[u] + w < dist[v]:\n                dist[v] = dist[u] + w\n    return dist\n\ngraph = {\n    \"A\": {\"B\": 1, \"C\": 4},\n    \"B\": {\"C\": 2, \"D\": 5},\n    \"C\": {\"D\": 1},\n    \"D\": {}\n}\nprint(dijkstra(graph, \"A\"))\n";
        let (chain_dj, _, _) = parse_python_to_blocks(dijkstra_code).unwrap();
        let mut map_dj = HashMap::new();
        collect_modules(&chain_dj, &mut map_dj);
        let mut out_dj = Vec::new();
        chain_dj.run(&mut HashMap::new(), &mut out_dj, &map_dj, 0, 0, 0);
        assert_eq!(out_dj, vec![
            "{'A': 0, 'B': 1, 'C': 3, 'D': 4}".to_string()]);
        // 文档字符串：模块/函数单行与多行三引号转注释积木，
        // 内容里的 #/分号不拆行，试运行只输出 print 结果
        let doc_code = "\"\"\"快速排序：平均 O(n log n)\"\"\"\ndef quick_sort(arr):\n    '''递归排序; # 说明'''\n    if len(arr) <= 1:\n        return arr\n    pivot = arr[0]\n    left = [x for x in arr[1:] if x < pivot]\n    right = [x for x in arr[1:] if x >= pivot]\n    return quick_sort(left) + [pivot] + quick_sort(right)\n\nprint(quick_sort([3, 1, 2]))\n";
        let (chain_doc, _, _) = parse_python_to_blocks(doc_code).unwrap();
        assert_eq!(chain_doc.kind, "comment");
        assert!(chain_doc.value.contains("快速排序"), "{}", chain_doc.value);
        let mut map_doc = HashMap::new();
        collect_modules(&chain_doc, &mut map_doc);
        let mut out_doc = Vec::new();
        chain_doc.run(&mut HashMap::new(), &mut out_doc, &map_doc, 0, 0, 0);
        assert_eq!(out_doc, vec!["[1, 2, 3]".to_string()]);
        assert!(chain_doc.code(0).contains("# 快速排序"));
        // 多行文档字符串 + 多行三引号赋值 + 未闭合报行号
        let multi_code = "\"\"\"模块说明\n第二行; 含 # 号\n\"\"\"\ntext = \"\"\"第一行\n第二行\"\"\"\nprint(text)\n";
        let (chain_m, _, _) = parse_python_to_blocks(multi_code).unwrap();
        let mut out_m = Vec::new();
        chain_m.run(&mut HashMap::new(), &mut out_m, &HashMap::new(),
                    0, 0, 0);
        assert_eq!(out_m, vec!["第一行\n第二行".to_string()]);
        let err_doc = parse_python_to_blocks("\"\"\"没闭合\nprint(1)\n")
            .unwrap_err();
        assert!(err_doc.contains("第 1 行"), "{err_doc}");
        // 常见库 import 无操作/模拟：多库/别名/from 导入/裸函数/模块调用
        let imp_code = "import math, os\nimport numpy as np\nfrom math import sqrt, pi\nfrom collections import Counter, deque, defaultdict\nimport matplotlib.pyplot as plt\nprint(sqrt(16))\nprint(math.floor(3.9))\nprint(Counter([1, 1, 2]))\nprint(deque([1, 2]))\nd = defaultdict(int)\nd[\"a\"] = 1\nprint(d)\narr = np.array([1, 2, 3])\nprint(arr)\nplt.plot([1, 2])\nplt.show()\nprint(pi > 3)\n";
        let (chain_imp, _, _) = parse_python_to_blocks(imp_code).unwrap();
        let mut out_imp = Vec::new();
        chain_imp.run(&mut HashMap::new(), &mut out_imp, &HashMap::new(),
                      0, 0, 0);
        assert_eq!(out_imp, vec![
            "4".to_string(), "3".to_string(),
            "{1: 2, 2: 1}".to_string(), "[1, 2]".to_string(),
            "{'a': 1}".to_string(), "[1, 2, 3]".to_string(),
            "True".to_string()]);
        assert!(chain_imp.code(0).contains("import numpy as np"));
        assert!(parse_python_to_blocks(
            "import unknown_lib_xyz\nprint(1)\n").is_err());
        // 集合/元组/格式化/异常/文件/常用内置
        let gaps_code = "s = {1, 2, 2, 3}\ns.add(4)\nprint(sorted(s))\nprint(s & {2, 4, 9})\nt = (1, 2)\nprint(t + (3,))\nprint(f\"{3.14159:.2f} {42:05d}\")\nprint(\"%s=%d\" % (\"x\", 7))\nprint(\"{0:.1f}-{name}\".format(2.25, name=\"ok\"))\ntry:\n    x = 1 / 0\nexcept ZeroDivisionError:\n    print(\"caught\")\nelse:\n    print(\"no\")\nfinally:\n    print(\"done\")\nwith open(\"a.txt\", \"w\") as f:\n    f.write(\"hello\\nworld\\n\")\nwith open(\"a.txt\") as f:\n    print(f.read())\nprint(chr(65) + str(ord(\"B\")))\nprint(sorted([\"b\", \"a\"], reverse=True))\nprint(sum([1, 2], 10))\nprint({**{\"a\": 1}, \"b\": 2})\nprint([*[1, 2], 3])\n";
        let (chain_g, _, _) = parse_python_to_blocks(gaps_code).unwrap();
        let mut out_g = Vec::new();
        chain_g.run(&mut HashMap::new(), &mut out_g, &HashMap::new(),
                    0, 0, 0);
        assert_eq!(out_g, vec![
            "[1, 2, 3, 4]".to_string(),
            "{2, 4}".to_string(),
            "(1, 2, 3)".to_string(),
            "3.14 00042".to_string(),
            "x=7".to_string(),
            "2.2-ok".to_string(),
            "caught".to_string(),
            "done".to_string(),
            "hello\nworld\n".to_string(),
            "A66".to_string(),
            "[b, a]".to_string(),
            "13".to_string(),
            "{'a': 1, 'b': 2}".to_string(),
            "[1, 2, 3]".to_string()]);

        // class：__init__/属性/方法/类属性/继承/super/__str__/isinstance
        let class_code = "class Animal:\n    kind = \"animal\"\n    def __init__(self, name):\n        self.name = name\n        self.tags = []\n    def speak(self):\n        return self.name + \" speaks\"\nclass Dog(Animal):\n    def __init__(self, name, age):\n        super().__init__(name)\n        self.age = age\n    def speak(self):\n        return self.name + \" barks\"\n    def add_tag(self, tag):\n        self.tags.append(tag)\n        self.tags.append((tag, self.age))\n    def __str__(self):\n        return \"Dog:\" + self.name\nd = Dog(\"旺财\", 3)\nprint(d.name)\nprint(d.age)\nprint(d.kind)\nprint(d.speak())\nd.add_tag(\"cute\")\nprint(d.tags)\nprint(d)\nprint(isinstance(d, Animal))\nd.age += 1\nprint(d.age)\nprint(getattr(d, \"name\"))\nsetattr(d, \"age\", 10)\nprint(d.age)\nprint(hasattr(d, \"name\"))\n";
        let (chain_c, _, modules_c) =
            parse_python_to_blocks(class_code).unwrap();
        assert!(modules_c.contains(&"Dog".to_string()));
        assert!(chain_c.code(0).contains("class Dog(Animal):"),
                "{}", chain_c.code(0));
        assert!(chain_c.code(0).contains("def __init__(self, name, age):"));
        let mut map_c = HashMap::new();
        collect_modules(&chain_c, &mut map_c);
        let mut out_c = Vec::new();
        chain_c.run(&mut HashMap::new(), &mut out_c, &map_c, 0, 0, 0);
        assert_eq!(out_c, vec![
            "旺财".to_string(), "3".to_string(), "animal".to_string(),
            "旺财 barks".to_string(),
            "[cute, (cute, 3)]".to_string(), "Dog:旺财".to_string(),
            "True".to_string(), "4".to_string(), "旺财".to_string(),
            "10".to_string(), "True".to_string()]);
        // append 各种形式：self.x/嵌套下标/元组参数/嵌套列表/表达式形式
        let append_code = "class Box:\n    def __init__(self):\n        self.items = []\n    def put(self, x):\n        self.items.append(x)\n        self.items.append((x, x + 1))\nb = Box()\nb.put(1)\nprint(b.items)\ngrid = [[], []]\ngrid[0].append(9)\ngrid[1].append([7, 8])\nprint(grid)\npts = []\npts.append((1, 2))\npts.append((3, 4))\nprint(pts)\nprint(pts[0])\nnested = []\nnested.append([1, [2, 3]])\nprint(nested)\n";
        let (chain_a, _, _) = parse_python_to_blocks(append_code).unwrap();
        let mut map_a = HashMap::new();
        collect_modules(&chain_a, &mut map_a);
        let mut out_a = Vec::new();
        chain_a.run(&mut HashMap::new(), &mut out_a, &map_a, 0, 0, 0);
        assert_eq!(out_a, vec![
            "[1, (1, 2)]".to_string(), "[[9], [[7, 8]]]".to_string(),
            "[(1, 2), (3, 4)]".to_string(), "(1, 2)".to_string(),
            "[[1, [2, 3]]]".to_string()]);
        // 内置函数全补齐：id/deepcopy/divmod/pow/iter/next/dir/vars 等
        let builtin_code = "import copy\na = [1, [2]]\nb = copy.deepcopy(a)\nb[1].append(3)\nprint(a)\nprint(b)\nc = deepcopy(a)\nprint(c)\nprint(id(a) == id(a))\nprint(id(a) == id(b))\nprint(divmod(17, 5))\nprint(pow(2, 10))\nprint(pow(2, 10, 100))\nit = iter([10, 20])\nprint(next(it))\nprint(next(it))\nprint(next(it, 99))\nprint(callable(len))\nprint(ascii(\"hi\"))\nprint(bytearray(\"AB\"))\nprint(complex(1, 2))\nprint(sorted(frozenset([2, 1, 2])))\nprint(eval(\"1 + 2 * 3\"))\nexec(\"z = 41\")\nprint(z + 1)\nprint(hash(\"x\") == hash(\"x\"))\nprint(slice(1, 5))\n";
        let (chain_bi, _, _) =
            parse_python_to_blocks(builtin_code).unwrap();
        let mut out_bi = Vec::new();
        chain_bi.run(&mut HashMap::new(), &mut out_bi, &HashMap::new(),
                     0, 0, 0);
        assert_eq!(out_bi, vec![
            "[1, [2]]".to_string(), "[1, [2, 3]]".to_string(),
            "[1, [2]]".to_string(), "True".to_string(),
            "False".to_string(), "(3, 2)".to_string(),
            "1024".to_string(), "24".to_string(), "10".to_string(),
            "20".to_string(), "99".to_string(), "True".to_string(),
            "'hi'".to_string(), "[65, 66]".to_string(),
            "(1+2j)".to_string(), "[1, 2]".to_string(),
            "7".to_string(), "42".to_string(), "True".to_string(),
            "(1, 5)".to_string()]);

        // 用户定义 deep_copy(obj, memo=None) 优先于内置别名：
        // 循环引用 d['self']=d、生成器 extend/update、is/is not
        let deep_code = "def deep_copy(obj, memo=None):\n    if memo is None:\n        memo = {}\n    if id(obj) in memo:\n        return memo[id(obj)]\n    if isinstance(obj, dict):\n        copy = {}\n        memo[id(obj)] = copy\n        copy.update((k, deep_copy(v, memo)) for k, v in obj.items())\n        return copy\n    if isinstance(obj, list):\n        copy = []\n        memo[id(obj)] = copy\n        copy.extend(deep_copy(item, memo) for item in obj)\n        return copy\n    return obj\nd = {\"a\": [1, 2]}\nd[\"self\"] = d\nc = deep_copy(d)\nprint(c[\"self\"] is c)\nprint(c is not d)\nprint(c[\"a\"])\nc[\"a\"].append(3)\nprint(d[\"a\"])\nprint(c)\ne = d\nprint(e is d)\na = []\na.append(a)\nprint(a[0] is a)\nprint(a)\nprint(deepcopy([1], {}))\n";
        let (chain_dc, _, _) =
            parse_python_to_blocks(deep_code).unwrap();
        let mut map_dc = HashMap::new();
        collect_modules(&chain_dc, &mut map_dc);
        let mut out_dc = Vec::new();
        chain_dc.run(&mut HashMap::new(), &mut out_dc, &map_dc,
                     0, 0, 0);
        assert_eq!(out_dc, vec![
            "True".to_string(), "True".to_string(),
            "[1, 2]".to_string(), "[1, 2]".to_string(),
            "{'a': [1, 2, 3], 'self': {...}}".to_string(),
            "True".to_string(), "True".to_string(),
            "[[...]]".to_string(), "[1]".to_string()]);

        // AI 生成代码：围栏提取 + 受限提示词 + 块数 + 解析失败带行号
        assert_eq!(extract_python_code(
            "好的\n```python\nprint(1)\n```\n完成"), "print(1)");
        assert_eq!(extract_python_code("print(2)"), "print(2)");
        let msgs = ai_blocks_messages("重复输出", "变量：A");
        assert!(msgs[0].1.contains("只输出代码"));
        assert!(msgs[0].1.contains("禁止"));
        assert!(msgs[1].1.contains("重复输出"));
        let (chain4, _, _) = parse_python_to_blocks(
            &extract_python_code("```\nfor i in range(3):\n    print(i)\n```"))
            .unwrap();
        assert!(count_blocks_recursive(&chain4) >= 3);
        let err3 = parse_python_to_blocks(
            &extract_python_code(
                "```python\nimport unknown_lib_xyz\n```")).unwrap_err();
        assert!(err3.contains("第 1 行"), "{err3}");
        // 解析错误只报行号与具体原因，不带已支持写法/改框重生成等废话
        assert!(!err3.contains("已支持"), "{err3}");
        assert!(!err3.contains("可直接改"), "{err3}");
        assert!(!err3.contains("重新生成"), "{err3}");
        // 缩进容错：tab/空格混用、兄弟宽度不一、整段前导缩进
        let (chain_tab, _, _) = parse_python_to_blocks(
            "def f():\n\tx = 1\n        y = 2\n    return x + y\nprint(f())\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_tab) >= 5);
        let (chain_mix, _, _) = parse_python_to_blocks(
            "for i in range(3):\n  print(i)\n     print(i * 2)\nprint(9)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_mix) >= 4);
        let (chain_lead, _, _) = parse_python_to_blocks(
            "    if True:\n        print(1)\n    else:\n        print(2)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_lead) >= 3);
        let (chain_else, _, _) = parse_python_to_blocks(
            "if False:\n    print(1)\n      else:\n    print(2)\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_else) >= 3);
        // def 冒号容错：漏写冒号自动补，块体缩进照常认层级
        let (chain_def, _, modules_def) = parse_python_to_blocks(
            "def pid(err, kp=1.0)\n    return err * kp\nprint(pid(2))\n")
            .unwrap();
        assert!(modules_def.contains(&"pid".to_string()));
        assert!(count_blocks_recursive(&chain_def) >= 3);
        // 中文冒号、返回标注、类内方法漏冒号同样容错
        let (chain_def2, _, _) = parse_python_to_blocks(
            "class C:\n    def get(self) -> int：\n        return 1\nc = C()\nprint(c.get())\n")
            .unwrap();
        assert!(count_blocks_recursive(&chain_def2) >= 3);
        // 上下文压缩：SOUL 去标题截断，推理模型上限更严
        let long_soul = format!("# 标题\n\n{}", "规".repeat(2000));
        assert!(!compact_soul(&long_soul, false).contains("# 标题"));
        assert!(compact_soul(&long_soul, true).chars().count()
            < compact_soul(&long_soul, false).chars().count());
        assert!(compact_soul(DEFAULT_SOUL, true).chars().count() <= 720);
        // max_tokens 自适应：简单问题小额度、查错大额度、推理加余量
        assert_eq!(ai_payload("my-model", &[], 400)["max_tokens"], 400);
        assert!(ai_adaptive_max_tokens("kilo-auto/free",
            AiContextLevel::None)
            < ai_adaptive_max_tokens("kilo-auto/free",
                AiContextLevel::Full));
        assert!(ai_adaptive_max_tokens("deepseek-r1",
            AiContextLevel::Full)
            > ai_adaptive_max_tokens("kilo-auto/free",
                AiContextLevel::Full));
        assert!(ai_generation_max_tokens("kilo-auto/free", "小车", 700, 1600)
            <= 1600);
        // 上下文分级：寒暄不带、概念轻量、当前程序全量、空画布降级
        assert_eq!(classify_ai_context("你好", true),
            AiContextLevel::None);
        assert_eq!(classify_ai_context("什么是循环", true),
            AiContextLevel::Light);
        assert_eq!(classify_ai_context("帮我查错，为什么报错", true),
            AiContextLevel::Full);
        assert_eq!(classify_ai_context("解释当前积木", false),
            AiContextLevel::Light);
        // 常见问题本地匹配：概念/操作直答，具体条目优先于通用
        assert_eq!(match_faq("什么是循环？").map(|f| f.title),
            Some("重复执行"));
        assert_eq!(match_faq("重复执行直到和重复执行有什么区别")
            .map(|f| f.title), Some("重复执行直到"));
        assert_eq!(match_faq("如果否则怎么用").map(|f| f.title),
            Some("如果否则"));
        assert_eq!(match_faq("变量怎么用").map(|f| f.title),
            Some("变量"));
        assert_eq!(match_faq("变量增加是什么意思").map(|f| f.title),
            Some("变量增加"));
        assert_eq!(match_faq("积木拼不上怎么办").map(|f| f.title),
            Some("积木吸附"));
        assert_eq!(match_faq("试运行没输出").map(|f| f.title),
            Some("试运行没输出"));
        assert_eq!(match_faq("跳出循环和继续有什么区别")
            .map(|f| f.title), Some("跳出与继续"));
        assert!(FAQ.len() >= 40);
        // 涉及当前程序/查错/生成的不拦截，交给 AI 带上下文
        assert!(match_faq("请解释我当前选中的积木").is_none());
        assert!(match_faq("帮我查错，为什么报错").is_none());
        assert!(match_faq("帮我做一个循环程序").is_none());
        assert!(match_faq("今天天气怎么样").is_none());
        // 按终端输出匹配 FAQ：空值报错对应空值条目
        assert_eq!(match_faq_terminal("终端报错什么意思",
            &[OutputLine::new("错误：空值：输出框没有填".into())])
            .map(|f| f.title), Some("空值报错"));
        assert!(match_faq_terminal("什么是循环",
            &[OutputLine::new("错误：空值".into())]).is_none());
        // 悬浮生成类需求路由到与模块面板相同的代码生成流程；
        // 问功能/故障/概念仍走普通对话
        for ask in ["帮我写一个循迹程序", "生成代码", "给我写个 PID 算法",
                    "做一个猜数字游戏", "把完整代码发我",
                    "write code for a robot"] {
            assert!(ai_prompt_wants_code_generation(ask), "{ask}");
        }
        for ask in ["AI 生成代码在哪", "生成代码怎么用",
                    "AI 生成代码解析失败怎么办", "什么是 PID",
                    "循环怎么写", "终端报错什么意思"] {
            assert!(!ai_prompt_wants_code_generation(ask), "{ask}");
        }
        // token 估算与历史摘要
        assert!(estimate_tokens("你好世界") >= 4);
        assert!(estimate_tokens("hello world hello") < 6);
        let summary = summarize_ai_history(&[
            (true, "循环怎么用".into()),
            (false, "重复执行积木可以循环。后面还有很多话".into()),
        ]);
        assert!(summary.contains("问：循环怎么用"));
        assert!(summary.contains("答：重复执行积木可以循环"));
        assert!(!summary.contains("后面还有很多话"));
        // 缓存键：同问题同上下文稳定，上下文变则键变
        assert_eq!(ai_cache_key("m", "问题", "ctx"),
            ai_cache_key("m", " 问题 ", "ctx"));
        assert_ne!(ai_cache_key("m", "问题", "ctx"),
            ai_cache_key("m", "问题", "ctx2"));
        // 真实 usage 解析（两种字段名）
        assert_eq!(parse_ai_usage(
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}"#),
            Some((10, 5, 15)));
        assert_eq!(parse_ai_usage(
            r#"{"usage":{"input_tokens":3,"output_tokens":2}}"#),
            Some((3, 2, 5)));
        assert_eq!(parse_ai_usage(r#"{"choices":[]}"#), None);
    }

    #[test]
    fn snap_nearest_and_tight() {
        // 两个相邻参数槽：取最近，不取第一个
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0, &mut Vec::new(), &mut targets);
        collect_targets(&host, egui::pos2(0.0, 200.0), 1, &mut Vec::new(), &mut targets);
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let slot = host.slot_rect(egui::pos2(0.0, 200.0));
        let pos = slot.center() - egui::vec2(2.0, EXPR_H/2.0); // 前端小点对准槽中心
        let t = find_snap(&targets, &num, pos).expect("应吸附到近槽");
        assert_eq!(t.head, 1);
        // 远离 40px 不吸（判定收紧）
        assert!(find_snap(&targets, &num, pos + egui::vec2(0.0, 60.0)).is_none());
        // 布尔块不进数值槽、进条件槽
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        assert!(find_snap(&targets, &cmp, pos).is_none());
        let ifb = Block::new("if", "如果", [255,159,10], "");
        let mut ts = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0, &mut Vec::new(), &mut ts);
        let cslot = ifb.slot_rect(egui::pos2(0.0, 0.0));
        let cpos = cslot.center() - egui::vec2(2.0, EXPR_H/2.0);
        assert!(find_snap(&ts, &cmp, cpos).is_some());
        // 语句进 C 腔
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        assert!(find_snap(&ts, &stmt,
            egui::pos2(INDENT, BLOCK_H)).is_some());
        // 变量块前端小点对准比较块左值 10：可嵌入并弹出旧数字块
        let mut cmp10 = Block::new("compare", "比较", [48,209,88], "<=");
        cmp10.left_text = "10".into();
        cmp10.right_text = "10".into();
        cmp10.x = 100.0; cmp10.y = 100.0;
        let mut cts = Vec::new();
        collect_targets(&cmp10, egui::pos2(100.0, 100.0), 0,
                        &mut Vec::new(), &mut cts);
        let var_a = Block::var_block("var_get", "变量 A".into(),
                                     [255,55,95], "", "A");
        let left = cmp10.cmp_left_rect(egui::pos2(100.0, 100.0));
        let vpos = left.center() - egui::vec2(2.0, EXPR_H/2.0);
        let vt = find_snap(&cts, &var_a, vpos).expect("变量前端对准左值应吸附");
        assert_eq!(vt.kind, SnapKind::Input);
        let mut canvas = vec![cmp10, var_a];
        let host_idx = apply_snap(&mut canvas, 1, &vt).expect("应嵌入比较左槽");
        assert_eq!(canvas[host_idx].input.as_ref().map(|b| b.kind.as_str()),
                   Some("var_get"));
        assert!(canvas[host_idx].left_text.is_empty());
        assert!(canvas.iter().any(|b| b.kind == "math_number"
            && b.value == "10"), "旧值 10 应弹成数字块");
        // 整块中心对准但前端小点远离槽：不吸（判定不要整体）
        let far_pos = left.center() - egui::vec2(60.0, EXPR_H/2.0);
        assert!(find_snap(&cts, &canvas[host_idx].input.clone().unwrap(),
                          far_pos).is_none());
    }


    #[test]
    fn snap_direction_centered_and_size_ratio() {
        // 向下接链：顶边中点对准落点顶边中点即吸（左缘可偏离）
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let below = egui::pos2(0.0, BLOCK_H);
        let t = find_snap(&targets, &stmt, below).expect("顶边居中应接链尾");
        assert_eq!(t.kind, SnapKind::Next);
        // 向上插入：底边中点贴目标顶边即插入
        let above = egui::pos2(0.0, -BLOCK_H);
        let t = find_snap(&targets, &stmt, above).expect("底边居中应插入上方");
        assert_eq!(t.kind, SnapKind::Before);
        // 大小等比：同一槽位，小块容差放大、大块容差减小
        let small = Block::new("math_number", "数字", [48,209,88], "5");
        let mut big = Block::new("math_arith", "运算", [48,209,88], "+");
        big.left_text = "123456789".into();
        big.right_text = "987654321".into();
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        assert!(snap_size_ratio(slot.size(), &small)
            > snap_size_ratio(slot.size(), &big));
        assert!(snap_size_ratio(slot.size(), &big) < 1.0);
    }

    #[test]
    fn snap_before_top_aligned_chain_near_hat() {
        // 程序开始→点亮→等待，拖重复执行贴近程序开始下方：
        // 顶边对齐点亮顶边应插入其上方，不落链尾
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        let mut led = Block::new("text_print", "输出", [255,159,10], "");
        led.next = Some(Box::new(Block::new(
            "text_print", "输出", [255,159,10], "")));
        hat.next = Some(Box::new(led));
        let mut targets = Vec::new();
        collect_targets(&hat, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let repeat = Block::new("repeat", "重复执行", [76,151,255], "");
        let t = find_snap(&targets, &repeat,
                          egui::pos2(0.0, BLOCK_H))
            .expect("顶边对齐应吸附");
        assert!(t.kind == SnapKind::Before && t.path == vec![0],
                "应插入程序开始下方第一块上方");
    }

    #[test]
    fn snap_nearest_wins_over_far_wide_zone() {
        // 就近原则：远处宽捕获目标不得抢赢真正就近的槽位。
        // 旧版 HeaderInput 宽捕获区内距离记 0、只剩 penalty，
        // 下方宿主的头部捕获区会抢走上方近槽，跳到远处吸附。
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let mut targets = Vec::new();
        // 近宿主在上（head 0），远宿主在下 60px（head 1）：
        // 锚点距近槽中心 8px，同时落入远宿主头部宽捕获区
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        collect_targets(&host, egui::pos2(0.0, 60.0), 1,
                        &mut Vec::new(), &mut targets);
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        let pos = slot.center() + egui::vec2(8.0, 0.0)
            - egui::vec2(2.0, EXPR_H / 2.0);
        let t = find_snap(&targets, &num, pos).expect("应吸附到近槽");
        assert_eq!(t.head, 0, "远处宽捕获区不得抢赢就近槽位");
        // 斜向远目标不得抢赢正向近目标：近槽距锚点 (8,0) 真实 8，
        // 远槽距锚点 (7,7) 切比雪夫 7 但真实约 9.9
        let slot0 = host.slot_rect(egui::Pos2::ZERO).center().to_vec2();
        let mut ts = Vec::new();
        collect_targets(&host, egui::pos2(208.0, 200.0) - slot0, 0,
                        &mut Vec::new(), &mut ts);
        collect_targets(&host, egui::pos2(207.0, 207.0) - slot0, 1,
                        &mut Vec::new(), &mut ts);
        let pos = egui::pos2(200.0, 200.0) - egui::vec2(2.0, EXPR_H / 2.0);
        let t = find_snap(&ts, &num, pos).expect("应吸附到正向近槽");
        assert_eq!(t.head, 0, "斜向远槽不得抢赢正向近槽");
    }

    #[test]
    fn snap_nested_if_nearest_slot_not_next_layer() {
        // 截图结构：如果否则 > 如果 > 如果，否则分支再嵌如果。
        // 比较块压在外层头部上时不得跳进内层如果的条件槽：
        // 内层头部宽捕获区向上盖住外层头部，旧版外层精确判定
        // 一失效就被内层抢赢，看起来不是就近吸附。
        let mut outer = Block::new("if_else", "如果否则", [255,159,10], "");
        let mut inner = Block::new("if", "如果", [255,159,10], "");
        inner.body = Some(Box::new(
            Block::new("if", "如果", [255,159,10], "")));
        outer.body = Some(Box::new(inner));
        outer.body2 = Some(Box::new(
            Block::new("if", "如果", [255,159,10], "")));
        let mut targets = Vec::new();
        collect_targets(&outer, egui::Pos2::ZERO, 0,
                        &mut Vec::new(), &mut targets);
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        let anchor_at = |center: egui::Pos2, off: egui::Vec2|
            center + off - egui::vec2(2.0, EXPR_H / 2.0);
        let outer_c = outer.slot_rect(egui::Pos2::ZERO).center();
        let inner_c = outer.body.as_ref().unwrap()
            .slot_rect(egui::pos2(INDENT, BLOCK_H)).center();
        // 压在外层头部右侧（距外层槽 36px）：吸外层，不跳内层
        let t = find_snap(&targets, &cmp,
            anchor_at(outer_c, egui::vec2(36.0, 0.0)))
            .expect("压外层头部应吸附");
        assert!(t.path.is_empty(), "应吸外层槽而非内层: {:?}", t.path);
        // 压到外层头部下缘（距外层槽 20px）：宁可不吸，不跳内层
        if let Some(t) = find_snap(&targets, &cmp,
            anchor_at(outer_c, egui::vec2(0.0, 20.0))) {
            assert!(t.path.is_empty(), "不得跳进内层: {:?}", t.path);
        }
        // 压在内层头部右侧：吸内层，不跳最内层
        let t = find_snap(&targets, &cmp,
            anchor_at(inner_c, egui::vec2(36.0, 0.0)))
            .expect("压内层头部应吸附");
        assert_eq!(t.path, vec![1], "应吸内层槽而非最内层");
        // 压到内层头部下缘：宁可不吸，不跳最内层
        if let Some(t) = find_snap(&targets, &cmp,
            anchor_at(inner_c, egui::vec2(0.0, 20.0))) {
            assert_eq!(t.path, vec![1], "不得跳进最内层");
        }
    }

    #[test]
    fn selection_outline_fits_shape() {
        // 胶囊：轮廓贴合本体宽高（非包围盒外扩），左右为半圆弧
        let num = Block::new("math_number", "数字", [48,209,88], "10");
        let pts = block_outline_points(&num);
        let max_x = pts.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let min_x = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        assert!((max_x - (num.width() - 1.0)).abs() < 0.01);
        assert!((min_x - 1.0).abs() < 0.01);
        assert!(pts.iter().all(|p| p.y >= 1.0 && p.y <= EXPR_H - 1.0));
        // 六边形：两端尖角在垂直中点
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        let pts = block_outline_points(&cmp);
        assert_eq!(pts.len(), 6);
        assert!((pts[2].y - EXPR_H / 2.0).abs() < 0.01);
        // C形：轮廓含内凹腔（有 x=INDENT+2 的竖脊点）与底部凸口
        let wh = Block::new("while", "重复执行直到", [94,92,230], "");
        let pts = block_outline_points(&wh);
        assert!(pts.iter().any(|p| (p.x - (INDENT + 2.0)).abs() < 0.01));
        let max_y = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((max_y - (wh.height() + 5.0)).abs() < 0.01);
    }

    #[test]
    fn snap_hint_approach_feedback() {
        // 接近反馈：容差外 1.6 倍内提前提示，strength 随接近增大，
        // 但松手吸附判定（1.0 倍）不变
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        let on_slot = slot.center() - egui::vec2(2.0, EXPR_H / 2.0);
        // 距槽中心 16px：已超出吸附容差（不吸），但在提示圈内
        let near = on_slot + egui::vec2(0.0, 16.0);
        assert!(find_snap(&targets, &num, near).is_none());
        let hint = snap_candidate(&targets, &num, near, 1.0, 1.6)
            .expect("接近槽位应给出提示候选");
        assert!(hint.strength > 0.0 && hint.strength < 1.0);
        // 对准槽位：strength 满格，落点影子居中于槽、按槽高缩放
        let hint = snap_candidate(&targets, &num, on_slot, 1.0, 1.6)
            .expect("对准槽位应有候选");
        assert_eq!(hint.strength, 1.0);
        let land = snap_landing_rect(&hint, &num, on_slot);
        // 落点与嵌入后实际位置一致：槽左缘不动、块在撑开的新槽内居中
        assert!((land.min.x - slot.min.x).abs() < 0.01
            || land.width() < slot.width());
        assert!((land.min.y - slot.min.y).abs() < 0.01);
        assert!((land.height() - slot.height()).abs() < 0.01);
        // 远离提示圈：无候选，默认静态
        assert!(snap_candidate(&targets, &num,
            on_slot + egui::vec2(0.0, 200.0), 1.0, 1.6).is_none());
        // 流光周长点在框上
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0),
                                          egui::vec2(100.0, 40.0));
        for f in [0.0, 0.25, 0.5, 0.9] {
            let pt = rect_perimeter_point(r, f);
            assert!(r.expand(0.01).contains(pt));
        }
    }

    #[test]
    fn snap_dwell_strength_and_hysteresis() {
        // 停留强度：动态框出现时为 0，约 0.45 秒 smoothstep 爬满；
        // 换目标重新计时，框消失清零
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        let slot = host.slot_rect(egui::pos2(0.0, 0.0));
        let on_slot = slot.center() - egui::vec2(2.0, EXPR_H / 2.0);
        // 提示圈内、基础容差外：不停留松手不吸
        let near = on_slot + egui::vec2(0.0, 16.0);
        let hint = snap_candidate(&targets, &num, near, 1.0, 1.6)
            .expect("提示圈内应有动态框");
        let mut dwell = SnapDwell::new();
        assert_eq!(dwell.observe(Some(&hint), 10.0), 0.0);
        assert_eq!(dwell.release_radius(10.0), 1.0);
        assert!(find_snap_dwell(&targets, &num, near, 1.0,
                                &dwell, 10.0).is_none(),
                "刚出现就松手不应加成");
        let half = dwell.strength(10.0 + SNAP_DWELL_FULL_SECS / 2.0);
        assert!((half - 0.5).abs() < 0.01, "半程强度应约 0.5，实际 {half}");
        assert!(dwell.strength(10.2) > dwell.strength(10.1));
        // 停满后同一位置松手必吸（容差扩大到提示圈）
        let full = 10.0 + SNAP_DWELL_FULL_SECS;
        assert_eq!(dwell.strength(full), 1.0);
        assert_eq!(dwell.release_radius(full), SNAP_DWELL_MAX_RADIUS);
        let t = find_snap_dwell(&targets, &num, near, 1.0, &dwell, full)
            .expect("停满后提示圈内松手应吸附");
        assert!(t.kind == SnapKind::Input);
        // 换目标重新计时、框消失清零
        let mut other = hint.clone();
        other.target.head = 9;
        assert_eq!(dwell.observe(Some(&other), full), 0.0);
        dwell.observe(Some(&hint), full);
        assert_eq!(dwell.observe(None, full + 1.0), 0.0);
        assert!(dwell.target.is_none());

        // 滞回：两个相邻链尾，动态框在左目标停满后，锚点略偏向
        // 右目标（更近但优势不大）仍保左目标，不跳来跳去；
        // 明显移到右目标理想位才切换
        let h1 = Block::new("text_print", "输出", [255,159,10], "");
        let h2 = Block::new("text_print", "输出", [255,159,10], "");
        let mut ts = Vec::new();
        collect_targets(&h1, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts);
        collect_targets(&h2, egui::pos2(60.0, 0.0), 1,
                        &mut Vec::new(), &mut ts);
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        // 左链尾理想位：锚点（顶边中点）在 (w/2, BLOCK_H)
        let left_pos = egui::pos2(0.0, BLOCK_H);
        let hint = snap_candidate(&ts, &stmt, left_pos, 1.0, 1.6)
            .expect("左链尾应有动态框");
        assert_eq!(hint.target.head, 0);
        let mut dwell = SnapDwell::new();
        dwell.observe(Some(&hint), 0.0);
        let later = SNAP_DWELL_FULL_SECS + 0.1;
        // 锚点移到两理想位中点再偏右 4px：右目标更近 8px，
        // 小于满格滞回优势（约 24px），动态框应留在左目标
        let mid_pos = egui::pos2(30.0 + 4.0, BLOCK_H);
        let kept = snap_candidate_dwell(&ts, &stmt, mid_pos, 1.0, 1.6,
                                        &dwell, later)
            .expect("中点附近仍应有动态框");
        assert_eq!(kept.target.head, 0,
                   "停满后相邻目标不应轻易抢走动态框");
        assert_eq!(kept.strength, 1.0, "停满动态框强度应满格");
        // 松手同样保左目标（与动态框一致，不吸到右边）
        let t = find_snap_dwell(&ts, &stmt, mid_pos, 1.0, &dwell, later)
            .expect("停满后中点松手应吸附");
        assert_eq!(t.head, 0);
        // 明显移到右链尾理想位：切换到右目标
        let right_pos = egui::pos2(60.0, BLOCK_H);
        let switched = snap_candidate_dwell(&ts, &stmt, right_pos, 1.0,
                                            1.6, &dwell, later)
            .expect("右链尾应有动态框");
        assert_eq!(switched.target.head, 1,
                   "明显移过去应切换目标");
    }

    #[test]
    fn snap_halo_landing_matches_actual() {
        // 光圈/落点与 apply_snap 后实际位置重合（非判定捕获带）
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        // 接链尾：落点顶边 = 宿主底边（判定带在底边上方 8px，不可画光圈）
        let next = targets.iter().find(|t| t.kind == SnapKind::Next).unwrap();
        let land = snap_landing_rect_target(next, &stmt, egui::Pos2::ZERO);
        assert!((land.min.y - BLOCK_H).abs() < 0.01);
        assert!((land.min.x - 0.0).abs() < 0.01);
        // 链头上方插入：落点在宿主上方、底边贴宿主顶边
        let before = targets.iter()
            .find(|t| t.kind == SnapKind::Before).unwrap();
        let land = snap_landing_rect_target(before, &stmt, egui::Pos2::ZERO);
        assert!((land.max.y - 0.0).abs() < 0.01);
        // 腔内已有积木：落点在已有链下方，不是腔顶
        let mut ifb = Block::new("if", "如果", [255,159,10], "");
        ifb.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "")));
        let mut ts = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts);
        let body = ts.iter().find(|t| t.kind == SnapKind::Body).unwrap();
        let land = snap_landing_rect_target(body, &stmt, egui::Pos2::ZERO);
        assert!((land.min.y - (BLOCK_H * 2.0)).abs() < 0.01);
        assert!((land.min.x - INDENT).abs() < 0.01);
    }

    #[test]
    fn hit_and_slot_deepest_first() {
        fn var_a() -> Block {
            Block::var_block("var_get", "变量 A".into(), [255,55,95], "", "A")
        }
        // 目标积木绘制中心：path_origin 给出绘制原点，尺寸按嵌入层数缩放
        fn center(root: &Block, path: &[u8], embed_depth: i32) -> egui::Pos2 {
            let b = root.get_path(path).unwrap();
            path_origin(root, path)
                + egui::vec2(b.width(), b.height()) / 2.0
                    * EMBED_SCALE.powi(embed_depth)
        }
        fn hit(root: &Block, point: egui::Pos2) -> Option<Vec<u8>> {
            hit_path(root, egui::Pos2::ZERO, point, &mut Vec::new())
        }

        // 截图结构：重复执行直到 > 如果 > 比较(变量A >= 变量A)，腔内 A 增加
        let build_shot = |right_var: bool| {
            let mut cmp = Block::new("compare", "比较", [48,209,88], ">=");
            cmp.input = Some(Box::new(var_a()));
            if right_var { cmp.input2 = Some(Box::new(var_a())); }
            else { cmp.right_text = "10".into(); }
            let mut change = Block::var_block("var_change", "A 增加".into(),
                                              [255,55,95], "1", "A");
            change.next = None;
            let mut ifb = Block::new("if", "如果", [255,159,10], "");
            ifb.input = Some(Box::new(cmp));
            ifb.body = Some(Box::new(change));
            let mut outer_cmp = Block::new("compare", "比较", [48,209,88], "<=");
            outer_cmp.left_text = "10".into();
            outer_cmp.right_text = "10".into();
            let mut wh = Block::new("while", "重复执行直到", [94,92,230], "");
            wh.input = Some(Box::new(outer_cmp));
            wh.body = Some(Box::new(ifb));
            wh
        };
        let shot = build_shot(true);
        // 拉变量只拆变量（左右各一），不拉整个判断
        assert_eq!(hit(&shot, center(&shot, &[1,2,2], 2)), Some(vec![1,2,2]));
        assert_eq!(hit(&shot, center(&shot, &[1,2,3], 2)), Some(vec![1,2,3]));
        // 点比较运算符空白才拆比较
        let cmp = shot.get_path(&[1,2]).unwrap();
        let op_pt = path_origin(&shot, &[1,2]) + egui::vec2(
            cmp.expr_pad() + cmp.cmp_left_w() + cmp.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE;
        assert_eq!(hit(&shot, op_pt), Some(vec![1,2]));
        // 标签/腔内语句/外层各归其位
        assert_eq!(hit(&shot, egui::pos2(INDENT + 7.0, BLOCK_H + 22.0)),
                   Some(vec![1])); // 如果标签
        assert_eq!(hit(&shot, egui::pos2(7.0, 22.0)), Some(vec![])); // 直到标签
        assert_eq!(hit(&shot, path_origin(&shot, &[1,1]) + egui::vec2(7.0, 22.0)),
                   Some(vec![1,1])); // A 增加
        // path_origin 嵌入缩放：变量绘制原点与手工按槽位推导一致
        let if_origin = egui::pos2(INDENT, BLOCK_H);
        let ifb = shot.get_path(&[1]).unwrap();
        let manual = ifb.input_origin(if_origin)
            + cmp.cmp_left_rect(egui::Pos2::ZERO).min.to_vec2() * EMBED_SCALE;
        let got = path_origin(&shot, &[1,2,2]);
        assert!((got - manual).length() < 0.01, "{got:?} vs {manual:?}");
        // 点击填值：变量处不填、不穿透；右值空框填比较右值；腔内填 A 增加
        assert!(find_slot(&shot, egui::Pos2::ZERO,
                          center(&shot, &[1,2,2], 2), &mut Vec::new()).is_none());
        let shot2 = build_shot(false);
        let cmp2 = shot2.get_path(&[1,2]).unwrap();
        let right_pt = path_origin(&shot2, &[1,2])
            + cmp2.cmp_right_rect(egui::Pos2::ZERO).center().to_vec2()
                * EMBED_SCALE;
        let (p, f) = find_slot(&shot2, egui::Pos2::ZERO, right_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![1,2]); assert!(f == EditField::Right);
        let change = shot.get_path(&[1,1]).unwrap();
        let slot_pt = change.slot_rect(path_origin(&shot, &[1,1])).center();
        let (p, f) = find_slot(&shot, egui::Pos2::ZERO, slot_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![1,1]); assert!(f == EditField::Value);

        // 运算嵌套：输出 > 外层运算 > 内层运算 > 变量/数字
        let build_arith = |inner_left_var: bool| {
            let mut inner = Block::new("math_arith", "运算", [48,209,88], "+");
            if inner_left_var { inner.input = Some(Box::new(var_a())); }
            else { inner.left_text = "3".into(); }
            inner.input2 = Some(Box::new(
                Block::new("math_number", "数字", [48,209,88], "5")));
            let mut outer = Block::new("math_arith", "运算", [48,209,88], "*");
            outer.input = Some(Box::new(inner));
            outer.input2 = Some(Box::new(var_a()));
            let mut print = Block::new("text_print", "输出", [255,159,10], "");
            print.input = Some(Box::new(outer));
            print
        };
        let arith = build_arith(true);
        assert_eq!(hit(&arith, center(&arith, &[2,2,2], 3)), Some(vec![2,2,2]));
        assert_eq!(hit(&arith, center(&arith, &[2,2,3], 3)), Some(vec![2,2,3]));
        assert_eq!(hit(&arith, center(&arith, &[2,3], 2)), Some(vec![2,3]));
        let inner = arith.get_path(&[2,2]).unwrap();
        let inner_op = path_origin(&arith, &[2,2]) + egui::vec2(
            inner.expr_pad() + inner.cmp_left_w() + inner.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE.powi(2);
        assert_eq!(hit(&arith, inner_op), Some(vec![2,2]));
        assert_eq!(hit(&arith, egui::pos2(7.0, 22.0)), Some(vec![]));
        // 点击填值最深层：内层左空框填内层、数字块本体填数字
        let arith2 = build_arith(false);
        let inner2 = arith2.get_path(&[2,2]).unwrap();
        let left_pt = path_origin(&arith2, &[2,2])
            + inner2.cmp_left_rect(egui::Pos2::ZERO).center().to_vec2()
                * EMBED_SCALE.powi(2);
        let (p, f) = find_slot(&arith2, egui::Pos2::ZERO, left_pt,
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![2,2]); assert!(f == EditField::Left);
        let (p, f) = find_slot(&arith, egui::Pos2::ZERO,
                               center(&arith, &[2,2,3], 3),
                               &mut Vec::new()).unwrap();
        assert_eq!(p, vec![2,2,3]); assert!(f == EditField::Value);

        // 条件嵌套：如果 > 与 > 比较>变量 / 非 > 比较>变量
        let mut c1 = Block::new("compare", "比较", [48,209,88], ">=");
        c1.input = Some(Box::new(var_a()));
        c1.right_text = "10".into();
        let mut c2 = Block::new("compare", "比较", [48,209,88], "<");
        c2.input = Some(Box::new(var_a()));
        c2.right_text = "5".into();
        let mut not = Block::new("logic_not", "非", [255,159,10], "");
        not.input = Some(Box::new(c2));
        let mut and = Block::new("logic_op", "与", [255,159,10], "与");
        and.input = Some(Box::new(c1));
        and.input2 = Some(Box::new(not));
        let mut ifc = Block::new("if", "如果", [255,159,10], "");
        ifc.input = Some(Box::new(and));
        ifc.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        assert_eq!(hit(&ifc, center(&ifc, &[2,2,2], 3)), Some(vec![2,2,2]));
        assert_eq!(hit(&ifc, center(&ifc, &[2,3,2,2], 4)),
                   Some(vec![2,3,2,2]));
        // 非的标签处拆非本身，与的运算符处拆与本身
        assert_eq!(hit(&ifc, path_origin(&ifc, &[2,3])
                       + egui::vec2(9.0, EXPR_H / 2.0) * EMBED_SCALE.powi(2)),
                   Some(vec![2,3]));
        let andb = ifc.get_path(&[2]).unwrap();
        let and_op = path_origin(&ifc, &[2]) + egui::vec2(
            andb.expr_pad() + andb.cmp_left_w() + andb.op_w() / 2.0,
            EXPR_H / 2.0) * EMBED_SCALE;
        assert_eq!(hit(&ifc, and_op), Some(vec![2]));
        assert!(find_slot(&ifc, egui::Pos2::ZERO,
                          center(&ifc, &[2,2,2], 3), &mut Vec::new()).is_none());

        // 下方链 + 否则腔：next/body2 内层优先于本体
        let mut p2 = Block::new("text_print", "输出", [255,159,10], "");
        p2.input = Some(Box::new(var_a()));
        let mut p1 = Block::new("text_print", "输出", [255,159,10], "1");
        p1.next = Some(Box::new(p2));
        assert_eq!(hit(&p1, center(&p1, &[0,2], 1)), Some(vec![0,2]));
        assert_eq!(hit(&p1, egui::pos2(7.0, BLOCK_H + 22.0)), Some(vec![0]));
        let mut ie = Block::new("if_else", "如果否则", [255,159,10], "");
        let mut cc = Block::new("compare", "比较", [48,209,88], ">");
        cc.input = Some(Box::new(var_a()));
        cc.right_text = "0".into();
        ie.input = Some(Box::new(cc));
        ie.body = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        ie.body2 = Some(Box::new(Block::var_block(
            "var_change", "A 增加".into(), [255,55,95], "1", "A")));
        assert_eq!(hit(&ie, center(&ie, &[2,2], 2)), Some(vec![2,2]));
        assert_eq!(hit(&ie, path_origin(&ie, &[4]) + egui::vec2(7.0, 22.0)),
                   Some(vec![4]));
        assert_eq!(hit(&ie, path_origin(&ie, &[1]) + egui::vec2(7.0, 22.0)),
                   Some(vec![1]));
    }

    #[test]
    fn audit_low_level_fixes() {
        // 重命名整词替换：A 不误伤 A1，运算符两侧都换
        assert_eq!(replace_token("A + A1", "A", "speed"), "speed + A1");
        assert_eq!(replace_token("变量 A", "A", "B"), "变量 B");
        assert_eq!(replace_token("", "A", "B"), "");
        // 模块定义与程序开始同属帽子类型：不参与普通吸附（不进腔/
        // 链尾/帽子下方）；帽子同样不可进腔或链中间
        let host = Block::new("if", "如果", [255,159,10], "真");
        let mut targets = Vec::new();
        collect_targets(&host, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut targets);
        let def = Block::var_block("module_def", "定义 f".into(),
                                   [0,168,150], "", "f");
        assert!(def.is_hat_shape() && !def.is_hat());
        assert!(find_snap(&targets, &def,
                          egui::pos2(INDENT - 2.0, BLOCK_H)).is_none(),
                "模块定义不应吸附进 C 腔");
        let hat = Block::new("program_start", "程序开始", [255,159,10], "");
        assert!(find_snap(&targets, &hat,
                          egui::pos2(INDENT - 2.0, BLOCK_H)).is_none());
    }

    #[test]
    fn snap_four_directions_symmetric() {
        // 槽位：表达式从上/下/左/右接近理想点 8px 都吸，24px 都不吸
        let host = Block::new("text_print", "输出", [255,159,10], "");
        let mut ts = Vec::new();
        collect_targets(&host, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let slot = host.slot_rect(egui::pos2(200.0, 200.0));
        let num = Block::new("math_number", "数字", [48,209,88], "50");
        // 理想 drag_pos：前端小点对准槽中心
        let ideal = slot.center() - egui::vec2(2.0, EXPR_H / 2.0);
        for off in [egui::vec2(0.0, -8.0), egui::vec2(0.0, 8.0),
                    egui::vec2(-8.0, 0.0), egui::vec2(8.0, 0.0)] {
            assert!(find_snap(&ts, &num, ideal + off).is_some(),
                    "槽位方向 {off:?} 应吸附");
            assert!(find_snap(&ts, &num, ideal + off * 3.0).is_none(),
                    "槽位方向 {off:?} 24px 不应吸附");
        }
        // 链尾 + C腔：语句四方向同理（自上往下与自下往上一致）
        let ifb = Block::new("if", "如果", [255,159,10], "真");
        let mut ts2 = Vec::new();
        collect_targets(&ifb, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts2);
        let stmt = Block::new("text_print", "输出", [255,159,10], "1");
        // C腔理想原点 (200+INDENT, 200+BLOCK_H)
        let body_ideal = egui::pos2(200.0 + INDENT, 200.0 + BLOCK_H);
        // 链尾理想原点 (200, 200+ifb.height())
        let next_ideal = egui::pos2(200.0, 200.0 + ifb.height());
        for (name, ideal) in [("C腔", body_ideal), ("链尾", next_ideal)] {
            for off in [egui::vec2(0.0, -12.0), egui::vec2(0.0, 12.0),
                        egui::vec2(-12.0, 0.0), egui::vec2(12.0, 0.0)] {
                assert!(find_snap(&ts2, &stmt, ideal + off).is_some(),
                        "{name}方向 {off:?} 应吸附");
            }
            // 远离四方向都不吸（避开另一目标的容差圈，取对角远点）
            assert!(find_snap(&ts2, &stmt,
                              ideal + egui::vec2(90.0, 90.0)).is_none());
        }
        // 自上往下冲过链尾理想点 15px 仍吸链尾
        let t = find_snap(&ts2, &stmt, next_ideal + egui::vec2(0.0, 15.0))
            .expect("自上往下过冲 15px 应吸附");
        assert!(t.kind == SnapKind::Next);
        // 自下往上同距也吸链尾，方向对称
        let t = find_snap(&ts2, &stmt, next_ideal + egui::vec2(0.0, -15.0))
            .expect("自下往上 15px 应吸附");
        assert!(t.kind == SnapKind::Next);
        // 自上往下拖到积木顶部：插入上方目标（此前无此目标必失败）
        // 理想原点：拖拽链底边贴 ifb 顶边
        let before_ideal = egui::pos2(200.0, 200.0 - stmt.chain_height());
        for off in [egui::vec2(0.0, -12.0), egui::vec2(0.0, 12.0),
                    egui::vec2(-12.0, 0.0), egui::vec2(12.0, 0.0),
                    egui::vec2(15.0, -15.0)] {
            let t = find_snap(&ts2, &stmt, before_ideal + off)
                .expect("顶部方向应吸附");
            assert!(t.kind == SnapKind::Before, "应插入上方而非其它目标");
        }
        // 插入链头上方：新链头为拖拽块，旧链头接尾
        let mut host2 = Block::new("text_print", "输出", [255,159,10], "2");
        host2.x = 200.0; host2.y = 200.0;
        let mut drag2 = stmt.clone(); drag2.x = 200.0;
        drag2.y = 200.0 - drag2.chain_height();
        let mut ts3 = Vec::new();
        collect_targets(&host2, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts3);
        let t = find_snap(&ts3, &drag2, egui::pos2(drag2.x, drag2.y))
            .expect("链头顶部应吸附");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![host2, drag2];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应插入链头上方");
        assert_eq!(canvas.len(), 1);
        assert_eq!(canvas[idx].value, "1");
        assert_eq!(canvas[idx].next.as_ref().map(|b| b.value.as_str()),
                   Some("2"));
        // 插入链中间上方：A->C 之间插入 B 得 A->B->C
        let mut a = Block::new("text_print", "输出", [255,159,10], "A");
        a.x = 0.0; a.y = 0.0;
        a.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "C")));
        let b = Block::new("text_print", "输出", [255,159,10], "B");
        let mut ts4 = Vec::new();
        collect_targets(&a, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts4);
        // C 顶部理想原点 (0, BLOCK_H - B链高)
        let t = find_snap(&ts4, &b,
            egui::pos2(0.0, BLOCK_H - b.chain_height()))
            .expect("链中间顶部应吸附");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![a, b];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应插入中间");
        let mid = canvas[idx].next.as_ref().expect("应有第二块");
        assert_eq!(mid.value, "B");
        assert_eq!(mid.next.as_ref().map(|x| x.value.as_str()), Some("C"));
        // C 型插入链中间：下方整条链囊括进 body，不接在下面
        let mut a2 = Block::new("text_print", "输出", [255,159,10], "A");
        a2.x = 0.0; a2.y = 0.0;
        let mut c2 = Block::new("text_print", "输出", [255,159,10], "C");
        c2.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "D")));
        a2.next = Some(Box::new(c2));
        let rep = Block::new("repeat", "重复执行", [94,92,230], "3");
        let mut ts5 = Vec::new();
        collect_targets(&a2, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts5);
        let t = find_snap(&ts5, &rep,
            egui::pos2(0.0, BLOCK_H - rep.chain_height()))
            .expect("C型链中间顶部应吸附");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![a2, rep];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应插入中间");
        let mid = canvas[idx].next.as_ref().expect("应有重复块");
        assert_eq!(mid.kind, "repeat");
        assert!(mid.next.is_none());
        let body = mid.body.as_ref().expect("下方链应进 body");
        assert_eq!(body.value, "C");
        assert_eq!(body.next.as_ref().map(|x| x.value.as_str()), Some("D"));
    }

    #[test]
    fn snap_actually_links_chain() {
        // 截图场景：程序开始拖到设A上方、输出拖到重复执行直到下方，
        // 必须真建 next 链，遍历顺序完整，不是视觉堆叠
        fn kinds(b: &Block, out: &mut Vec<String>) {
            out.push(b.kind.clone());
            if let Some(n) = &b.next { kinds(n, out); }
        }
        let mut set_a = Block::new("var_set", "设 A 为", [255,55,95], "0");
        set_a.x = 200.0; set_a.y = 244.0;
        let mut hat = Block::new("program_start", "程序开始", [255,159,10], "");
        hat.x = 200.0; hat.y = 200.0;
        let mut ts = Vec::new();
        collect_targets(&set_a, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        let t = find_snap(&ts, &hat, egui::pos2(hat.x, hat.y))
            .expect("帽子拖到链头上方应吸附建链");
        assert!(t.kind == SnapKind::Before);
        let mut canvas = vec![set_a, hat];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应建链");
        assert_eq!(canvas.len(), 1);
        let mut ks = Vec::new(); kinds(&canvas[idx], &mut ks);
        assert_eq!(ks, vec!["program_start", "var_set"]);
        // 视觉贴合带小间隙/重叠也建链：输出在 C块下方 12px、左偏 10px
        let mut rep = Block::new("while", "重复执行直到", [94,92,230], "真");
        rep.x = 200.0; rep.y = 200.0;
        let out_b = Block::new("text_print", "输出", [255,159,10], "1");
        let mut ts2 = Vec::new();
        collect_targets(&rep, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts2);
        let pos = egui::pos2(210.0, 200.0 + rep.height() + 12.0);
        let t = find_snap(&ts2, &out_b, pos).expect("贴合间隙应吸附");
        assert!(t.kind == SnapKind::Next);
        let mut canvas = vec![rep, out_b];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应接链尾");
        let mut ks = Vec::new(); kinds(&canvas[idx], &mut ks);
        assert_eq!(ks, vec!["while", "text_print"]);
        // 帽子不进 C腔/链中间
        let ifb = Block::new("if", "如果", [255,159,10], "真");
        let mut ts3 = Vec::new();
        collect_targets(&ifb, egui::pos2(0.0, 0.0), 0,
                        &mut Vec::new(), &mut ts3);
        let hat2 = Block::new("program_start", "程序开始", [255,159,10], "");
        assert!(find_snap(&ts3, &hat2,
                          egui::pos2(INDENT, BLOCK_H)).is_none(),
                "帽子不应进 C腔");
    }

    #[test]
    fn snap_top_down_all_categories_and_hat() {
        // 所有语句/C形块自上而下压到「程序开始」上：真接帽子下方
        // （含模块调用、变量、数据、循环、扩展硬件语句；定义是帽子
        // 类型独立成链，不在此列，见下方单独断言）
        let stmt_kinds: Vec<Block> = vec![
            Block::new("text_print", "输出", [255,159,10], "1"),
            Block::new("time_wait", "等待", [255,159,10], "100"),
            Block::new("if", "如果", [255,159,10], "真"),
            Block::new("repeat", "重复执行", [94,92,230], "3"),
            Block::new("while", "重复执行直到", [94,92,230], "真"),
            Block::new("for_each", "遍历", [94,92,230], ""),
            Block::new("break", "跳出循环", [94,92,230], ""),
            Block::new("continue", "继续", [94,92,230], ""),
            Block::new("list_append", "向", [175,82,222], ""),
            Block::var_block("var_set", "设 A 为".into(), [255,55,95], "0", "A"),
            Block::var_block("var_change", "A 增加".into(), [255,55,95], "1", "A"),
            Block::var_block("module_call", "调用 f".into(), [0,168,150], "", "f"),
            Block::new("ext_motor_run", "电机转动 引脚 速度", [121, 85, 72], "50"),
            Block::new("ext_motor_stop", "电机停止 引脚", [121, 85, 72], "5"),
            Block::new("ext_led_on", "点亮LED", [255,193,7], ""),
            Block::new("ext_servo_angle", "舵机转到 角度", [63,81,181], "90"),
        ];
        for drag0 in &stmt_kinds {
            let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
            hat.x = 200.0; hat.y = 200.0;
            let mut ts = Vec::new();
            collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                            &mut Vec::new(), &mut ts);
            // 自上而下压到帽子头部（底边未到帽子底边下方）
            let t = find_snap(&ts, drag0, egui::pos2(200.0, 180.0))
                .unwrap_or_else(|| panic!("{} 应吸附到帽子下方", drag0.kind));
            assert!(t.kind == SnapKind::HatNext, "{} 应走帽子下方捕获", drag0.kind);
            let mut drag = drag0.clone(); drag.x = 200.0; drag.y = 180.0;
            let mut canvas = vec![hat, drag];
            let idx = apply_snap(&mut canvas, 1, &t)
                .unwrap_or_else(|| panic!("{} 应真连接帽子", drag0.kind));
            assert_eq!(canvas.len(), 1);
            assert_eq!(canvas[idx].kind, "program_start");
            assert_eq!(canvas[idx].next.as_ref().map(|b| b.kind.as_str()),
                       Some(drag0.kind.as_str()),
                       "{} 应接在帽子下方", drag0.kind);
        }
        // 多层嵌套大链拖向帽子：链宽远超帽子时顶边中点在帽子捕获区
        // 外，左缘对齐也必须能吸（此前只能反过来拖帽子到大链上方）
        let mut nested = Block::new("if_else", "如果否则", [255,159,10], "");
        for _ in 0..5 {
            let mut outer = Block::new("if_else", "如果否则", [255,159,10], "");
            outer.body = Some(Box::new(nested));
            nested = outer;
        }
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        hat.x = 200.0; hat.y = 200.0;
        assert!(nested.chain_width() > hat.width() + 80.0,
                "嵌套链应明显宽于帽子：{} vs {}",
                nested.chain_width(), hat.width());
        let mut ts = Vec::new();
        collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        for pos in [egui::pos2(200.0, 180.0), egui::pos2(200.0, 244.0)] {
            let t = find_snap(&ts, &nested, pos)
                .expect("左缘对齐的多层嵌套链应吸附到帽子下方");
            assert!(t.kind == SnapKind::HatNext);
        }
        assert!(find_snap(&ts, &nested, egui::pos2(240.0, 244.0)).is_none(),
                "左缘偏离帽子 40px 不应吸附");
        // 定义不参与普通吸附：压到帽子（已有链）上不插入，
        // 语句也不能插入定义上方/接定义下方；但积木可吸进定义腔打包
        let mut hat = Block::new("program_start", "程序开始", [255,191,0], "");
        hat.x = 200.0; hat.y = 200.0;
        hat.next = Some(Box::new(
            Block::new("text_print", "输出", [255,159,10], "1")));
        let mut ts = Vec::new();
        collect_targets(&hat, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let def = Block::var_block("module_def", "定义 f".into(),
                                   [0,168,150], "", "f");
        assert!(find_snap(&ts, &def, egui::pos2(200.0, 180.0)).is_none(),
                "定义不应插入帽子下方");
        let mut def2 = Block::var_block("module_def", "定义 g".into(),
                                        [0,168,150], "", "g");
        def2.x = 200.0; def2.y = 244.0;
        let mut ts = Vec::new();
        collect_targets(&def2, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        assert!(!ts.iter().any(|t| t.kind == SnapKind::Before
                                 || t.kind == SnapKind::Next),
                "定义上方/下方不应生成普通吸附目标");
        let stmt = Block::new("text_print", "输出", [255,159,10], "1");
        assert!(find_snap(&ts, &stmt, egui::pos2(200.0, 200.0)).is_none(),
                "语句不应插入定义上方");
        assert!(find_snap(&ts, &stmt,
                          egui::pos2(200.0, 244.0 + def2.height())).is_none(),
                "语句不应接定义下方");
        // 腔内打包照常：语句吸进定义 body 并真连接
        let t = find_snap(&ts, &stmt,
                          egui::pos2(200.0 + INDENT, 244.0 + BLOCK_H))
            .expect("语句应吸进定义腔");
        assert!(t.kind == SnapKind::Body);
        let mut canvas = vec![def2, stmt];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应真连接定义腔");
        assert_eq!(canvas[idx].body.as_ref().map(|b| b.kind.as_str()),
                   Some("text_print"));
        // 表达式自上而下压到头部上方即入槽（数学/数据/变量/模块/传感器）
        let expr_cases: Vec<(Block, Block)> = vec![
            (Block::new("text_print", "输出", [255,159,10], ""),
             Block::new("math_number", "数字", [48,209,88], "50")),
            (Block::new("if", "如果", [255,159,10], ""),
             Block::new("compare", "比较", [48,209,88], "<")),
            (Block::new("repeat", "重复执行", [94,92,230], ""),
             Block::var_block("var_get", "变量 A".into(), [255,55,95], "", "A")),
            (Block::var_block("var_set", "设 A 为".into(), [255,55,95], "", "A"),
             Block::new("ext_joy_x", "摇杆X轴 引脚", [255,87,34], "")),
            (Block::var_block("module_call", "调用 f".into(), [0,168,150], "", "f"),
             Block::var_block("module_call_expr", "调用 f".into(), [0,168,150], "", "f")),
            (Block::new("ext_motor_run", "电机转动 引脚 速度", [121,85,72], ""),
             Block::new("list_len", "长度", [175,82,222], "")),
            (Block::new("while", "重复执行直到", [94,92,230], ""),
             Block::new("ext_joy_pressed", "摇杆按下 引脚", [255,87,34], "")),
        ];
        for (host0, drag0) in &expr_cases {
            let mut host = host0.clone(); host.x = 200.0; host.y = 200.0;
            let mut ts = Vec::new();
            collect_targets(&host, egui::pos2(200.0, 200.0), 0,
                            &mut Vec::new(), &mut ts);
            // 左对齐、底边贴头部顶边自上而下（前端远离槽中心）
            let t = find_snap(&ts, drag0, egui::pos2(200.0, 200.0 - EXPR_H))
                .unwrap_or_else(|| panic!("{} 应入 {} 槽", drag0.kind, host0.kind));
            assert!(t.kind == SnapKind::HeaderInput);
            let mut canvas = vec![host, drag0.clone()];
            let idx = apply_snap(&mut canvas, 1, &t).expect("表达式应真入槽");
            assert_eq!(canvas[idx].input.as_ref().map(|b| b.kind.as_str()),
                       Some(drag0.kind.as_str()));
        }
        // 双槽头部捕获按横向位置选左/右槽
        let cmp = Block::new("compare", "比较", [48,209,88], "<");
        let mut ts = Vec::new();
        collect_targets(&cmp, egui::pos2(200.0, 200.0), 0,
                        &mut Vec::new(), &mut ts);
        let var_a = Block::var_block("var_get", "变量 A".into(),
                                     [255,55,95], "", "A");
        let t = find_snap(&ts, &var_a, egui::pos2(200.0, 200.0 - EXPR_H))
            .expect("应入比较左槽");
        assert_eq!(t.path.last(), Some(&2));
        let right = cmp.cmp_right_rect(egui::pos2(200.0, 200.0));
        let t = find_snap(&ts, &var_a,
                          egui::pos2(right.center().x - 2.0, 200.0 - EXPR_H))
            .expect("应入比较右槽");
        assert_eq!(t.path.last(), Some(&3));
        // 语句自上而下压到独立表达式：表达式收进参数槽
        let mut num = Block::new("math_number", "数字", [48,209,88], "50");
        num.x = 200.0; num.y = 244.0;
        let mut ts = Vec::new();
        collect_targets(&num, egui::pos2(200.0, 244.0), 0,
                        &mut Vec::new(), &mut ts);
        let stmt = Block::new("text_print", "输出", [255,159,10], "");
        let t = find_snap(&ts, &stmt, egui::pos2(200.0, 200.0))
            .expect("语句应收独立数字块");
        assert!(t.kind == SnapKind::AdoptInput);
        let mut canvas = vec![num, stmt];
        let idx = apply_snap(&mut canvas, 1, &t).expect("应真收进参数槽");
        assert_eq!(canvas.len(), 1);
        assert_eq!(canvas[idx].input.as_ref().map(|b| b.kind.as_str()),
                   Some("math_number"));
    }

    #[test]
    fn ai_floating_assistant_restored_unrestricted() {
        // 悬浮入口恢复：与模块面板共用启动开关，开启即显示；
        // 默认仍关闭，开启后对话与代码生成功能一致、无生成拦截
        assert!(!ai_floating_assistant_visible(false));
        assert!(ai_floating_assistant_visible(true));
        let mut settings = AiSettings::default();
        assert!(!settings.assistant_on);
        assert!(!ai_floating_assistant_visible(settings.assistant_on));
        settings.assistant_on = true;
        assert!(ai_floating_assistant_visible(settings.assistant_on));
    }

    #[test]
    fn ai_multiple_conversations_create_switch_delete() {
        // 旧设置无对话：恢复出一条空白对话，当前项与下一 id 可用
        let (mut conversations, mut active, mut next) =
            normalize_ai_conversations(Vec::new(), 0, 1);
        assert_eq!(conversations.len(), 1);
        assert_eq!(active, conversations[0].id);
        assert!(next > active);
        // 当前空白时连点新建不堆空对话
        let (same, same_next) = ai_conversation_create(
            &mut conversations, active, next);
        assert_eq!((same, same_next), (active, next));
        assert_eq!(conversations.len(), 1);
        // 首条用户消息定标题，草稿只属于本对话
        assert!(ai_conversation_push(
            &mut conversations, active, true,
            "帮我做一个循迹小车程序，要能避障".into()));
        assert_eq!(conversations[0].title,
                   "帮我做一个循迹小车程序，要能避障");
        conversations[0].input = "第一条草稿".into();
        let first = active;
        // 新建插到最前并切换，旧对话历史/草稿原样保留
        let created = ai_conversation_create(
            &mut conversations, active, next);
        active = created.0;
        next = created.1;
        assert_ne!(active, first);
        assert_eq!(conversations[0].id, active);
        assert!(conversations[0].messages.is_empty());
        assert!(conversations[0].input.is_empty());
        assert_eq!(conversations[1].input, "第一条草稿");
        assert!(ai_conversation_push(
            &mut conversations, active, true, "什么是 PID".into()));
        assert!(ai_conversation_push(
            &mut conversations, first, false, "循迹回复".into()));
        assert_eq!(conversations[0].messages.len(), 1);
        assert_eq!(conversations[1].messages.len(), 2);
        // 切回旧对话只看旧历史；删非当前对话不改变当前项
        active = first;
        let second = conversations[0].id;
        let deleted = ai_conversation_delete(
            &mut conversations, active, second, next);
        active = deleted.0;
        next = deleted.1;
        assert_eq!(active, first);
        assert_eq!(conversations.len(), 1);
        // 已删对话的在途结果丢弃，不复活
        assert!(!ai_conversation_push(
            &mut conversations, second, false, "迟到回复".into()));
        // 删掉最后一条自动留空白对话，面板仍有当前对话
        let deleted = ai_conversation_delete(
            &mut conversations, active, first, next);
        active = deleted.0;
        next = deleted.1;
        assert_eq!(conversations.len(), 1);
        assert_eq!(conversations[0].id, active);
        assert!(conversations[0].is_blank());
        assert!(next > active);
        // 坏 id/重复 id/当前项不存在时修复，标题从首条用户消息补
        let mut broken = vec![
            AiConversation::new(0),
            AiConversation::new(7),
            AiConversation::new(7),
        ];
        broken[1].messages.push((true, "旧对话标题".into()));
        let (repaired, repaired_active, repaired_next) =
            normalize_ai_conversations(broken, 999, 3);
        let ids: Vec<u64> = repaired.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.iter().all(|id| *id > 0));
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>()
            .len(), 3);
        assert_eq!(repaired_active, repaired[0].id);
        assert!(repaired_next > *ids.iter().max().unwrap());
        assert_eq!(repaired[1].title, "旧对话标题");
        // 标题与列表副标题按宽度截断，长文本不撑列表
        assert!(ai_conversation_title(&"长".repeat(40)).ends_with('…'));
        let preview = ai_truncate_to_width(&"长".repeat(40), 100.0);
        assert!(preview.ends_with('…'));
        assert!(preview.chars().map(ai_char_width).sum::<f32>() <= 100.0);
        // 持久化往返：历史/草稿/用量随对话保存恢复
        let mut saved = AiConversation::new(42);
        saved.title = "循迹".into();
        saved.messages.push((true, "问题".into()));
        saved.input = "草稿".into();
        saved.last_usage = "本次用量：1 token".into();
        let restored: Vec<AiConversation> = serde_json::from_value(
            serde_json::to_value(vec![saved]).unwrap()).unwrap();
        assert_eq!(restored[0].id, 42);
        assert_eq!(restored[0].messages[0].1, "问题");
        assert_eq!(restored[0].input, "草稿");
        assert_eq!(restored[0].last_usage, "本次用量：1 token");
    }

    #[test]
    fn ai_assistant_user_configured() {
        // AI 显示在模块面板、默认关闭、服务商齐全、无模型预置启用
        let mut settings = AiSettings::default();
        assert!(!settings.assistant_on);
        let names: Vec<&str> = settings.providers.iter()
            .map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Kilo Code", "DeepSeek", "通义千问",
                                "OpenAI", "Ollama", "自定义"]);
        assert!(settings.providers.iter().all(|p| p.models.is_empty()
            && p.enabled_models.is_empty() && p.default_model.is_empty()));
        assert!(settings.validate().is_err());
        // 默认 SOUL 内嵌：助教人格、给提示不给答案
        assert!(settings.soul.contains("RobotBlocks AI 助教"));
        assert!(settings.soul.contains("给提示，不给完整答案"));
        assert_eq!(settings.soul, DEFAULT_SOUL);
        // Base URL 拼 /models 与 /chat/completions，容忍填完整地址
        assert_eq!(ai_endpoint("http://localhost:11434/v1/", "models"),
                   "http://localhost:11434/v1/models");
        assert_eq!(ai_endpoint(
            "https://api.kilo.ai/api/gateway/chat/completions", "models"),
            "https://api.kilo.ai/api/gateway/models");
        // 拉取/手填后勾选启用 + 选默认才可开启
        let provider = settings.provider_mut().unwrap();
        provider.models = vec!["kilo-auto/free".into()];
        assert!(settings.validate().is_err());
        let provider = settings.provider_mut().unwrap();
        provider.enabled_models = vec!["kilo-auto/free".into()];
        provider.default_model = "kilo-auto/free".into();
        assert!(settings.validate().is_ok());
        // /models 解析：data[].id / models[] / 错误如实返回
        assert_eq!(parse_ai_models(
            r#"{"data":[{"id":"b"},{"id":"a"},{"id":"a"}]}"#).unwrap(),
            vec!["a".to_string(), "b".to_string()]);
        assert_eq!(parse_ai_models(
            r#"{"models":[{"name":"llama3.1"}]}"#).unwrap(),
            vec!["llama3.1".to_string()]);
        assert!(parse_ai_models(r#"{"error":{"message":"bad key"}}"#)
            .unwrap_err().contains("bad key"));
        // 请求体用默认模型；聊天响应字符串/分段/错误都如实解析
        let payload = ai_payload("my-model",
            &[("user".into(), "你好".into())], 400);
        assert_eq!(payload["model"], "my-model");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":" 答案 "}}]}"#).unwrap(),
            "答案");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":[{"text":"你"},{"text":"好"}]}}]}"#)
            .unwrap(), "你好");
        assert!(parse_ai_response(
            r#"{"error":{"message":"bad key"}}"#).unwrap_err()
            .contains("bad key"));
        // 推理模型：content 空、只有 reasoning_content，正常结束时用它作答
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"finish_reason":"stop","message":{"content":"","reasoning_content":" 思考后答案 "}}]}"#)
            .unwrap(), "思考后答案");
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":null,"reasoning":"答案2"}}]}"#)
            .unwrap(), "答案2");
        // content 分段数组变体 + think 标签剥离
        assert_eq!(parse_ai_response(
            r#"{"choices":[{"message":{"content":[{"type":"output_text","text":"<think>想</think>好"}]}}]}"#)
            .unwrap(), "好");
        // 空 content + finish_reason=length：报错带原因和响应摘要
        let err = parse_ai_response(
            r#"{"choices":[{"finish_reason":"length","message":{"content":"","reasoning_content":"想了很久"}}]}"#)
            .unwrap_err();
        assert!(err.contains("finish_reason=length") && err.contains("响应摘要"));
        // 完全空响应：报错带摘要方便排查
        let err = parse_ai_response(r#"{"choices":[]}"#).unwrap_err();
        assert!(err.contains("响应摘要") && err.contains("choices"));
        // 模型筛选：免费判定 + 搜索/只看免费/只看已启用叠加
        assert!(model_is_free("kilo-auto/free"));
        assert!(model_is_free("nvidia/nemotron-3.5-lightning:free"));
        assert!(model_is_free("reflection/beam-free"));
        assert!(!model_is_free("gpt-4o"));
        assert!(!model_is_free("acme/freedom-1"));
        let enabled = vec!["kilo-auto/free".to_string()];
        assert!(model_matches_filter("kilo-auto/free", "kilo",
                                     true, true, false, &enabled));
        assert!(!model_matches_filter("openrouter/free", "",
                                      true, true, false, &enabled));
        assert!(!model_matches_filter("nvidia/nemotron:free", "gpt",
                                      false, false, false, &enabled));
        assert!(model_matches_filter("nvidia/nemotron:free",
                                     "nvidia free", true, false, false,
                                     &enabled));
        // 推理判定 + 只看非推理筛选
        assert!(model_is_reasoning(
            "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free"));
        assert!(model_is_reasoning("deepseek/deepseek-r1:free"));
        assert!(model_is_reasoning("openai/o1-mini"));
        assert!(model_is_reasoning("qwen/qwq-32b"));
        assert!(model_is_reasoning("acme/thinking-v2"));
        assert!(!model_is_reasoning("kilo-auto/free"));
        assert!(!model_is_reasoning("nvidia/nemotron-3.5-lightning:free"));
        assert!(!model_is_reasoning("acme/turbo1-pro1"));
        assert!(!model_matches_filter("deepseek/deepseek-r1:free", "",
                                      true, false, true, &enabled));
        assert!(model_matches_filter("kilo-auto/free", "",
                                     true, false, true, &enabled));
        // 小闪电单测：延迟格式 + 缓存键随 Base URL 变化失效
        assert_eq!(format_latency(320), "320 ms");
        assert_eq!(format_latency(1500), "1.5 s");
        let mut provider = AiProviderConfig::new(
            "kilo", "Kilo Code", "https://api.kilo.ai/api/gateway");
        let key1 = ai_model_test_key(&provider, "kilo-auto/free");
        provider.base_url = "https://example.com/v1".into();
        assert_ne!(key1, ai_model_test_key(&provider, "kilo-auto/free"));
    }

    #[test]
    fn reset_centers_blocks_geometric_center() {
        let canvas = egui::Rect::from_min_size(
            egui::pos2(200.0, 100.0), egui::vec2(800.0, 600.0));
        // 无积木：pan 归零
        assert_eq!(reset_view_pan(canvas, &[]), egui::Vec2::ZERO);
        assert_eq!(blocks_geometric_center(&[]), None);
        // 两条链散布：几何中心 = 包围盒并集中心，复位后落在画布中心
        let mut a = Block::new("text_print", "输出", [255,159,10], "1");
        a.x = -300.0; a.y = 500.0;
        let mut b = Block::new("text_print", "输出", [255,159,10], "2");
        b.x = 900.0; b.y = -200.0;
        let blocks = vec![a, b];
        let center = blocks_geometric_center(&blocks).unwrap();
        let expect = egui::pos2(
            (-300.0 + 900.0 + blocks[1].chain_width()) / 2.0,
            (-200.0 + 500.0 + blocks[0].chain_height()) / 2.0);
        assert_eq!(center, expect);
        let pan = reset_view_pan(canvas, &blocks);
        // zoom=1 时几何中心的屏幕坐标应正好是画布中心
        assert_eq!(canvas.min + pan + center.to_vec2(), canvas.center());
    }

    #[test]
    fn ui_language_english_categories() {
        let en_cats = categories_lang(true);
        let names: Vec<&str> = en_cats.iter()
            .map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Hardware", "Sensing", "Logic", "Loops",
                           "Math", "Data", "Variables", "Modules"]);
        // kind/value 内部值不变：逻辑与 value 仍存中文
        let logic_op = &en_cats[2].sections[2].blocks[0];
        assert_eq!(logic_op.kind, "logic_op");
        assert_eq!(logic_op.value, "与");
        assert_eq!(variable_blocks_lang("A", true)[0].label, "set A to");
        assert_eq!(module_blocks_lang("run", true)[0].label, "define run");
        assert_eq!(categories_lang(false)[2].name, "逻辑");
    }

    #[test]
    fn update_cache_beside_exe() {
        // 旧方式：更新缓存就在 exe 旁（同目录同盘），更新完清掉
        let tmp = update_tmp_path();
        let exe = std::env::current_exe().unwrap();
        assert_eq!(tmp.parent(), exe.parent());
        assert!(tmp.to_string_lossy().ends_with(".exe.new"));
    }

    #[test]
    fn update_disconnect_after_terminal_not_interrupted() {
        // 复现「检测失败：更新任务中断」：检测线程发完 Available
        // 就退出，界面同一帧排空通道会先收到事件、再收到断开；
        // Available 又同帧把 update_rx 换成下载通道，旧判定
        // （断开且 update_rx 存在）会误杀刚启动的下载
        let (tx, rx) = std::sync::mpsc::channel::<UpdateEvent>();
        tx.send(UpdateEvent::Available {
            tag: "v9.99".into(), url: "https://example.invalid/x.exe".into(),
            size: 1,
        }).unwrap();
        drop(tx); // 线程发完即退出，发送端断开
        let mut terminal_seen = false;
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(UpdateEvent::Available { .. }) => terminal_seen = true,
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true; break;
                }
            }
        }
        assert!(terminal_seen && disconnected);
        assert!(!update_disconnected_is_failure(disconnected, terminal_seen));
        // 没收到终局事件就断开（线程异常退出）才是真中断；
        // 只收到下载进度就断开同样算中断
        assert!(update_disconnected_is_failure(true, false));
        assert!(!update_disconnected_is_failure(false, false));
        assert!(!update_disconnected_is_failure(false, true));
    }

    #[test]
    fn update_check_status_and_asset_pick() {
        // 限流/无发布/服务器错误分开报，不再一律无法连接
        assert!(update_check_status_failure(403).0.contains("限流"));
        assert!(update_check_status_failure(429).0.contains("限流"));
        assert!(update_check_status_failure(404).0.contains("暂无发布"));
        assert!(update_check_status_failure(500).0.contains("返回错误"));
        // 优先 robot-blocks.exe；链接为空不进下载流程
        let v = serde_json::json!({"assets": [
            {"name": "other.exe", "browser_download_url": "https://x/o", "size": 1},
            {"name": "robot-blocks.exe", "browser_download_url": "https://x/r", "size": 2},
        ]});
        assert_eq!(pick_update_asset(&v),
                   Some(("https://x/r".to_string(), 2)));
        let v = serde_json::json!({"assets": [
            {"name": "robot-blocks.exe", "browser_download_url": "", "size": 2},
        ]});
        assert_eq!(pick_update_asset(&v), None);
        let v = serde_json::json!({"assets": []});
        assert_eq!(pick_update_asset(&v), None);
        assert_eq!(pick_update_asset(&serde_json::json!({})), None);
    }

    #[test]
    fn inline_dropdown_right_click_blank_cancel() {
        // 右键任意位置取消（含框内右键）
        assert!(inline_dropdown_cancel(false, true, false, true));
        assert!(inline_dropdown_cancel(false, true, false, false));
        // 左键点框外空白取消，框内左键（选选项）不取消
        assert!(inline_dropdown_cancel(false, false, true, false));
        assert!(!inline_dropdown_cancel(false, false, true, true));
        // 无点击不取消；打开当帧不判定，防刚点开就被关掉
        assert!(!inline_dropdown_cancel(false, false, false, false));
        assert!(!inline_dropdown_cancel(true, true, true, false));
    }

    #[test]
    fn inline_popup_led_pin_color_cancel_standard() {
        // 框内左键不关（色板点选/填引脚可连续改）
        assert_eq!(inline_popup_action(false, false, true, true, false),
                   (false, false));
        // 左键点框外确认
        assert_eq!(inline_popup_action(false, false, true, false, false),
                   (true, false));
        // 右键任意位置/Esc 取消不写回（含框内右键）
        assert_eq!(inline_popup_action(false, true, false, true, false),
                   (false, true));
        assert_eq!(inline_popup_action(false, false, false, true, true),
                   (false, true));
        // 打开当帧不判定；无点击不动作
        assert_eq!(inline_popup_action(true, true, true, false, true),
                   (false, false));
        assert_eq!(inline_popup_action(false, false, false, false, false),
                   (false, false));
    }

    #[test]
    fn window_cancel_outside_matches_context_menu_style() {
        // 窗口取消同属性框：左右键按下松开都在窗外才取消
        let rect = Some(egui::Rect::from_min_size(
            egui::pos2(100.0, 100.0), egui::vec2(200.0, 200.0)));
        let inside = Some(egui::pos2(150.0, 150.0));
        let outside = Some(egui::pos2(400.0, 400.0));
        // 窗内左键/右键不取消（连续操作、右键复制行）
        assert!(!window_cancel_outside(
            inside, inside, rect, true, false));
        assert!(!window_cancel_outside(
            inside, inside, rect, false, true));
        // 窗外左键/右键取消
        assert!(window_cancel_outside(
            outside, outside, rect, true, false));
        assert!(window_cancel_outside(
            outside, outside, rect, false, true));
        // 窗内按下拖出窗外松开不取消；窗外按下窗内松开不取消
        assert!(!window_cancel_outside(
            inside, outside, rect, true, false));
        assert!(!window_cancel_outside(
            outside, inside, rect, false, true));
        // 无点击、rect 未测、位置缺失都不取消
        assert!(!window_cancel_outside(
            outside, outside, rect, false, false));
        assert!(!window_cancel_outside(
            outside, outside, None, true, true));
        assert!(!window_cancel_outside(
            None, outside, rect, true, false));
        assert!(!window_cancel_outside(
            outside, None, rect, false, true));
    }

    #[test]
    fn ai_code_inputs_fixed_length() {
        // 容器再宽也不超过固定长度，内容长短不参与尺寸计算
        assert_eq!(fixed_input_length(2000.0, AI_FIXED_INPUT_WIDTH),
                   AI_FIXED_INPUT_WIDTH);
        assert_eq!(fixed_input_length(2000.0, AI_FIXED_SHORT_INPUT_WIDTH),
                   AI_FIXED_SHORT_INPUT_WIDTH);
        assert_eq!(fixed_input_length(2000.0, AI_CHAT_INPUT_WIDTH),
                   AI_CHAT_INPUT_WIDTH);
        // 悬浮聊天固定宽幅：正常内容宽 376 时消息区扣
        // 14px 常显滑块为 362，输入框固定 328 并与发送
        // 按钮填满整行；容器更宽也不再变宽
        assert_eq!(AI_CHAT_SCROLLBAR_WIDTH, 14.0);
        assert_eq!(ai_chat_content_width(376.0), 362.0);
        assert_eq!(ai_chat_content_width(2000.0), 1986.0);
        assert_eq!(AI_CHAT_INPUT_WIDTH, 328.0);
        assert_eq!(ai_chat_input_width(376.0), 328.0);
        assert_eq!(ai_chat_input_width(2000.0), 328.0);
        assert_eq!(ai_chat_input_width(300.0), 252.0);
        // 容器比固定尺寸窄时只收窄防溢出，不反向撑大
        assert_eq!(fixed_input_length(320.0, AI_FIXED_INPUT_WIDTH), 320.0);
        assert_eq!(fixed_input_length(-10.0, AI_FIXED_INPUT_WIDTH), 0.0);
        // 多行框固定高：描述/聊天 56、SOUL 168
        assert_eq!(AI_PROMPT_INPUT_HEIGHT, 56.0);
        assert_eq!(AI_SOUL_INPUT_HEIGHT, 168.0);
    }

    #[test]
    fn ai_generation_status_preview_truncates_long_error() {
        // 短状态原样显示，不加多余后缀
        assert_eq!(status_msg_preview("生成中...", false), "生成中...");
        // 长解析报错只留开头一点，完整内容在输出栏
        let long_error = "错误：AI 生成代码解析失败，第 4 行：表达式「0x7fffffff」暂不支持。（本次用量：输入 410 + 输出 1269 = 1679 token（服务商返回））";
        let preview = status_msg_preview(long_error, true);
        assert!(preview.starts_with(
            "错误：AI 生成代码解析失败，第 4 行：表达式「0x7fffffff」"),
            "{preview}");
        assert!(preview.ends_with("… 详情见输出栏"), "{preview}");
        assert!(!preview.contains("1679 token"), "{preview}");
        assert!(preview.chars().count() < long_error.chars().count());
        // 多行长报错压成一行预览，不把窗口纵向/横向撑开
        let multiline = format!("错误：{}\n{}",
                                "服务商返回异常".repeat(12),
                                "detail ".repeat(30));
        let preview = status_msg_preview(&multiline, true);
        assert!(!preview.contains('\n'), "{preview}");
        assert!(preview.ends_with("… 详情见输出栏"), "{preview}");
        // 生成中状态不在输出栏，截断时不误导去输出栏找
        let generating = format!("正在用 {} / {} 生成代码…",
                                 "provider".repeat(8),
                                 "model".repeat(8));
        let preview = status_msg_preview(&generating, false);
        assert!(preview.ends_with('…'), "{preview}");
        assert!(!preview.contains("详情见输出栏"), "{preview}");
    }

    #[test]
    fn code_input_fills_panel_scrollbar_right() {
        // 反向框不固定：视口吃满可用宽高（只留底部间距），
        // 面板多宽视口多宽，右滚动条才吸附右侧边栏
        assert_eq!(code_input_viewport(egui::vec2(2000.0, 1000.0)),
                   egui::vec2(2000.0, 992.0));
        assert_eq!(code_input_viewport(egui::vec2(640.0, 420.0)),
                   egui::vec2(640.0, 412.0));
        // 短代码内容正好填满视口内区（扣滚动条占位）
        let view = egui::vec2(640.0, 412.0);
        assert_eq!(code_input_content_size(view, "print(1)"),
                   egui::vec2(626.0, 398.0));
        // 超长行内容宽超过视口（横向滚不换行），
        // 多行内容高超过视口（纵向滚）
        let long_line = "x".repeat(200);
        assert!(code_input_content_size(view, &long_line).x > view.x);
        let many_lines = "print(1)\n".repeat(100);
        assert!(code_input_content_size(view, &many_lines).y > view.y);
    }

    #[test]
    fn cat_bar_adaptive_width() {
        // 两字分类（硬件/逻辑…）按钮收窄到 70，栏宽 86（原 116）
        assert_eq!(cat_button_width("硬件"), 70.0);
        assert_eq!(cat_panel_width(&["硬件".into(), "逻辑".into()]), 86.0);
        // 长扩展名自动放宽，不截断
        assert!(cat_button_width("智能小车") > cat_button_width("硬件"));
        assert!(cat_panel_width(&["硬件".into(), "智能小车".into()]) > 86.0);
    }

    #[test]
    fn slot_range_slider_and_clamp() {
        // 范围槽清单：PWM/SPI 字节 0-255、舵机角度 0-180、
        // 舵机速度 -100..100、电机速度 0-100、蜂鸣频率
        // 31-8000、亮度 0-255；
        // 重复次数不设上限，不给滑块、不钳制
        let pwm = Block::hw("hw_pwm_write", "引脚",
                            [10,132,255], "D9", "128");
        assert_eq!(pwm.slot_range(EditField::Value), Some((0, 255)));
        assert_eq!(pwm.slot_range(EditField::Left), None);
        let spi = Block::hw("hw_spi_transfer", "SPI",
                            [10,132,255], "0", "255");
        assert_eq!(spi.slot_range(EditField::Right), Some((0, 255)));
        let repeat = Block::new("repeat", "重复执行", [94,92,230], "10");
        assert_eq!(repeat.slot_range(EditField::Value), None);
        let servo = Block::new("ext_servo_angle", "舵机转到 角度",
                               [63,81,181], "90");
        assert_eq!(servo.slot_range(EditField::Value), Some((0, 180)));
        let motor = Block::new("ext_motor_run", "电机转动 引脚 速度",
                               [121,85,72], "50");
        assert_eq!(motor.slot_range(EditField::Value), Some((0, 100)));
        let beep = Block::new("ext_buzzer_beep", "蜂鸣 引脚 频率",
                              [156,39,176], "440");
        assert_eq!(beep.slot_range(EditField::Value),
                   Some((31, 8000)));
        let spd = Block::new("ext_servo_speed", "舵机速度 引脚 速度",
                             [63,81,181], "50");
        assert_eq!(spd.slot_range(EditField::Value),
                   Some((-100, 100)));
        // 无固定上限的不给滑块：延时/频率/数字
        let delay = Block::new("hw_delay_ms", "延时", [10,132,255], "1000");
        assert_eq!(delay.slot_range(EditField::Value), None);
        // 手打超范围钳到边界；表达式/变量/空值原样保留
        assert_eq!(clamp_range_text((0, 255), "300"), "255");
        assert_eq!(clamp_range_text((0, 255), "-5"), "0");
        assert_eq!(clamp_range_text((0, 255), "128"), "128");
        assert_eq!(clamp_range_text((0, 180), "90.6"), "91");
        assert_eq!(clamp_range_text((0, 255), "x + 1"), "x + 1");
        assert_eq!(clamp_range_text((0, 255), ""), "");
        // 试运行同一范围：PWM 默认 128 与 255 合法，300 报错；
        // 舵机角度 200 报错；重复负数报错
        for ok in ["128", "255", "0"] {
            let b = Block::hw("hw_pwm_write", "引脚",
                              [10,132,255], "D9", ok);
            let (_, out) = run_block(&b);
            assert!(!out.iter().any(|l| l.contains("占空比")),
                    "{ok} 应合法: {out:?}");
        }
        let bad_servo = Block::new("ext_servo_angle", "舵机转到 角度",
                                   [63,81,181], "200");
        let (_, out) = run_block(&bad_servo);
        assert!(out.iter().any(|l| l.contains("0 到 180")), "{out:?}");
        let bad_repeat = Block::new("repeat", "重复执行",
                                    [94,92,230], "-3");
        let (_, out) = run_block(&bad_repeat);
        assert!(out.iter().any(|l| l.contains("重复次数")), "{out:?}");
    }

    #[test]
    fn repeat_no_1000_limit() {
        // 重复执行不设 1000 次上限：5000 次照常跑完
        RUN_STEPS.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut set_a = Block::new("var_set", "设 A 为",
                                   [255,55,95], "0");
        let mut rep = Block::new("repeat", "重复执行",
                                 [94,92,230], "5000");
        rep.body = Some(Box::new(
            Block::new("var_change", "A 增加", [255,55,95], "1")));
        set_a.next = Some(Box::new(rep));
        let (vars, out) = run_block(&set_a);
        assert!(out.is_empty(), "重复 5000 次不应报错: {out:?}");
        assert_eq!(vars.get("A"), Some(&Value::Num(5000.0)));
        // 重复执行直到同样不限轮数：跑满 5000 轮才停
        RUN_STEPS.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut set_b = Block::new("var_set", "设 A 为",
                                   [255,55,95], "0");
        let mut ru = Block::new("while", "重复执行直到",
                                [94,92,230], "A >= 5000");
        ru.body = Some(Box::new(
            Block::new("var_change", "A 增加", [255,55,95], "1")));
        set_b.next = Some(Box::new(ru));
        let (vars, out) = run_block(&set_b);
        assert!(out.is_empty(), "重复直到 5000 轮不应报错: {out:?}");
        assert_eq!(vars.get("A"), Some(&Value::Num(5000.0)));
        // 负数仍报错（只校验非负整数）
        let bad = Block::new("repeat", "重复执行", [94,92,230], "-3");
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("非负整数")), "{out:?}");
    }

    #[test]
    fn trial_huge_output_virtualized_and_not_cloned() {
        // 截图场景：重复 380 次套重复 1000 次、i 增加后输出 i。
        // 步数预算在约十万行输出处停下报错（语义不变），
        // 性能靠输出区虚拟滚动（只画可见行）而不是砍输出行数
        RUN_STEPS.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut set_i = Block::new("var_set", "设 i 为",
                                   [255,55,95], "0");
        set_i.var_name = "i".into();
        let mut change = Block::new("var_change", "i 增加",
                                    [255,55,95], "1");
        change.var_name = "i".into();
        let mut print = Block::new("text_print", "输出",
                                   [255,159,10], "");
        print.input = Some(Box::new(Block::var_block(
            "var_get", "变量 i".into(), [255,55,95], "", "i")));
        change.next = Some(Box::new(print));
        let mut inner = Block::new("repeat", "重复执行",
                                   [94,92,230], "1000");
        inner.body = Some(Box::new(change));
        let mut outer = Block::new("repeat", "重复执行",
                                   [94,92,230], "380");
        outer.body = Some(Box::new(inner));
        set_i.next = Some(Box::new(outer));
        let (_, out) = run_block(&set_i);
        assert!(out.len() > 99_000, "输出行数 {}", out.len());
        assert_eq!(out[out.len() - 2], "99949");
        assert!(out.last().unwrap().contains("200000"),
                "{:?}", out.last());
        // 事件快照拼回：只截断到试运行前行数再拼接，
        // 不克隆旧输出；print 文本里的换行拆成等高物理行，
        // 整段报错逐行标红
        let mut lines = vec![OutputLine::new("旧一".into()),
                             OutputLine::new("旧二".into()),
                             OutputLine::new("试运行提示".into())];
        replace_trial_output(&mut lines, 2, vec![
            "第一行\n第二行".into(),
            "错误：坏了\n详情".into(),
            "".into(),
        ]);
        let texts: Vec<&str> = lines.iter()
            .map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["旧一", "旧二", "第一行", "第二行",
                           "错误：坏了", "详情", ""]);
        assert!(!lines[2].error && !lines[3].error);
        assert!(lines[4].error && lines[5].error);
        // 试运行中用户清了输出：旧行不复活，结果接在现有行后
        let mut cleared = vec![OutputLine::new("清后一行".into())];
        replace_trial_output(&mut cleared, 100_000,
                             vec!["结果".into()]);
        assert_eq!(cleared.len(), 2);
        assert_eq!(cleared[1].text, "结果");
    }

    #[test]
    fn block_text_never_occluded() {
        // 硬下限：15.5 粗体下真实字宽的保守值。旧估算 ASCII 一律 8、
        // 汉字 15，把 "PWM 占空比" 算成 77，后槽盖住「比/率」；
        // 只用 text_w 自证的断言拦不住，必须钉死下限。
        assert!(Block::text_w("占") >= 15.5);
        assert!(Block::text_w("W") >= 14.0);
        assert!(Block::text_w("PWM 占空比") >= 88.0);
        assert!(Block::text_w("PWM 频率") >= 72.0);
        assert!(Block::text_w("random") >= 52.0);
        assert!(Block::text_w("frequency") >= 74.0);
        // 全积木审计：每段文字（前缀/中间词/后缀/标签）与相邻槽、
        // 积木右缘之间都留足间隙，几何与绘制共用同一把尺
        for cat in categories() {
            for sec in &cat.sections {
                for b in &sec.blocks {
                    if b.is_binary_expr() {
                        assert!(b.width()
                                >= b.cmp_right_rect(egui::Pos2::ZERO).right()
                                   + b.expr_pad(),
                                "{} 双槽表达式右槽出框", b.kind);
                        assert!(b.op_w() >= Block::text_w(b.op_display()) + 8.0,
                                "{} 运算符「{}」被左右槽挤压",
                                b.kind, b.op_display());
                    } else if b.is_unary_expr() {
                        let suffix_w = if b.unary_suffix().is_empty() { 0.0 }
                            else { SUFFIX_GAP + Block::text_w(b.unary_suffix()) };
                        assert!(b.width() >= b.unary_slot_x() + b.not_slot_w()
                                + suffix_w,
                                "{} 单槽表达式后缀出框", b.kind);
                    } else if b.shape() == Shape::Expr {
                        assert!(b.width()
                                >= Block::text_w(&b.expr_text()) + 24.0,
                                "{} 表达式文字贴边", b.kind);
                    } else if b.is_two_slot() {
                        assert!(b.second_slot_x()
                                - (b.slot_x() + b.first_slot_w())
                                >= Block::text_w(b.two_slot_mid())
                                   + 2.0 * MID_LABEL_GAP,
                                "{} 中间词「{}」被后槽遮挡",
                                b.kind, b.two_slot_mid());
                        let suffix_w = if b.suffix().is_empty() { 0.0 }
                            else { SUFFIX_GAP + Block::text_w(b.suffix()) };
                        assert!(b.width() >= b.second_slot_x() + b.slot_w()
                                + suffix_w + BLOCK_TRAILING_PAD,
                                "{} 后缀「{}」出框", b.kind, b.suffix());
                    } else if b.has_param() {
                        assert!(b.slot_x() >= BLOCK_LABEL_X
                                + Block::text_w(&b.prefix_label())
                                + LABEL_SLOT_GAP,
                                "{} 前缀「{}」被参数槽遮挡",
                                b.kind, b.prefix_label());
                        let suffix_w = if b.suffix().is_empty() { 0.0 }
                            else { SUFFIX_GAP + Block::text_w(b.suffix()) };
                        assert!(b.width() >= b.slot_x() + b.slot_w() + suffix_w,
                                "{} 后缀「{}」出框", b.kind, b.suffix());
                    } else {
                        assert!(b.width() >= BLOCK_LABEL_X
                                + Block::text_w(&b.prefix_label())
                                + BLOCK_TRAILING_PAD,
                                "{} 标签「{}」出框", b.kind, b.prefix_label());
                    }
                }
            }
        }
        // 双槽表达式左侧标签按实算留宽，英文 random 不压左槽
        for (kind, label) in [("range", "范围"), ("random", "随机"),
                              ("hw_spi_transfer", "SPI")] {
            let b = Block::new(kind, label, [0, 0, 0], "");
            assert!(b.binary_label_w() >= Block::text_w(label) + 8.0,
                    "{kind} 左侧标签被左槽遮挡");
        }
        assert!(Block::text_w("random") + 10.0 >= 62.0);
    }

    #[test]
    fn sidebar_toggle_icon_no_text_direction() {
        // 收起态竖胶囊、展开态横胶囊，都不放文字；
        // 收起时箭头朝左（展开方向），展开时朝右（收起方向）
        assert_eq!(sidebar_toggle_size(true), egui::vec2(40.0, 64.0));
        assert_eq!(sidebar_toggle_size(false), egui::vec2(52.0, 44.0));
        let c = egui::pos2(100.0, 50.0);
        let open = sidebar_chevron_points(c, true);
        assert!(open[1].x < open[0].x && open[1].x < open[2].x,
            "收起态箭头应朝左");
        let close = sidebar_chevron_points(c, false);
        assert!(close[1].x > close[0].x && close[1].x > close[2].x,
            "展开态箭头应朝右");
        // 箭头上下对称、落在面板图标主区内不压右侧分区
        assert_eq!(open[0].y + open[2].y, 2.0 * c.y);
        assert!(close[1].x - c.x <= 4.2);
    }

    #[test]
    fn ai_assistant_design_reset_icon_geometry() {
        // 入口固定圆形命中区，不再是文字胶囊；开/关同尺寸不抖
        assert_eq!(ai_assistant_launcher_size(), egui::vec2(52.0, 52.0));
        // 四角星上下左右对称、尖点在半径上、凹点明显内收
        let c = egui::pos2(100.0, 80.0);
        let p = ai_spark_points(c, 12.0);
        assert_eq!(p[0], egui::pos2(100.0, 68.0));
        assert_eq!(p[2], egui::pos2(112.0, 80.0));
        assert_eq!(p[4], egui::pos2(100.0, 92.0));
        assert_eq!(p[6], egui::pos2(88.0, 80.0));
        assert!(p[1].x - c.x < 4.0 && c.y - p[1].y < 4.0);
        assert_eq!(p[0].x + p[4].x, 2.0 * c.x);
        assert_eq!(p[2].y + p[6].y, 2.0 * c.y);
        // 发送箭头居中朝上，左右对称
        let (shaft, head) = ai_send_arrow_points(c);
        assert_eq!(shaft[0].x, c.x);
        assert_eq!(shaft[1].x, c.x);
        assert!(head[1].y < head[0].y && head[1].y < head[2].y);
        assert_eq!(head[0].x + head[2].x, 2.0 * c.x);
        // 气泡外宽最宽 78%（含左右内边距），小面板也有下限
        assert!((ai_bubble_max_width(362.0) - 282.36).abs() < 0.01);
        assert_eq!(ai_bubble_max_width(50.0), 80.0);
        assert_eq!(ai_bubble_max_width(-10.0), 80.0);
        // 文字宽扣内边距：长消息外宽恒不超 78%，短消息收窄
        let text_w = ai_bubble_text_width(1000.0, 362.0);
        assert!(text_w + AI_BUBBLE_PADDING_X
            <= ai_bubble_max_width(362.0) + 0.01);
        assert_eq!(ai_bubble_text_width(100.0, 362.0), 100.0);
        assert_eq!(ai_bubble_text_width(1.0, 362.0), 24.0);
    }

    #[test]
    fn ai_panel_never_fills_screen() {
        // 面板像网页助手固定 404x620：窗口够大时尺寸恒定，
        // 与消息多少无关；窗口放不下才收窄防溢出
        assert_eq!(AI_PANEL_FIXED_SIZE, egui::vec2(404.0, 620.0));
        assert_eq!(ai_panel_size(egui::vec2(2560.0, 1440.0)),
                   AI_PANEL_FIXED_SIZE);
        assert_eq!(ai_panel_size(egui::vec2(1280.0, 720.0)),
                   AI_PANEL_FIXED_SIZE);
        assert_eq!(ai_panel_size(egui::vec2(800.0, 600.0)),
                   egui::vec2(404.0, 500.0));
        assert_eq!(ai_panel_size(egui::vec2(320.0, 400.0)),
                   egui::vec2(300.0, 360.0));
        // 不可断长行（长链接/代码）预换行后每行不超气泡宽，
        // 内容不丢字（去掉断行符与原文一致）
        let long = "https://example.com/".repeat(20);
        let wrapped = ai_wrap_bubble_text(&long, 160.0);
        assert!(wrapped.contains('\n'));
        for line in wrapped.lines() {
            let w: f32 = line.chars().map(ai_char_width).sum();
            assert!(w <= 160.0, "行宽 {w} 超气泡宽");
        }
        assert_eq!(wrapped.replace('\n', ""), long);
        // 长中文同样断行不超宽
        let zh = "机器人沿黑线行驶时需要不断修正方向".repeat(10);
        let wrapped = ai_wrap_bubble_text(&zh, 150.0);
        for line in wrapped.lines() {
            let w: f32 = line.chars().map(ai_char_width).sum();
            assert!(w <= 150.0, "行宽 {w} 超气泡宽");
        }
        assert_eq!(wrapped.replace('\n', ""), zh);
        // 短文本与已有换行原样保留
        assert_eq!(ai_wrap_bubble_text("你好", 160.0), "你好");
        assert_eq!(ai_wrap_bubble_text("第一行\n第二行", 160.0),
                   "第一行\n第二行");
        // 带空格的长句优先在空格断，不丢词
        let sentence = "the quick brown fox jumps over the lazy dog"
            .repeat(4);
        let wrapped = ai_wrap_bubble_text(&sentence, 120.0);
        for line in wrapped.lines() {
            let w: f32 = line.chars().map(ai_char_width).sum();
            assert!(w <= 120.0, "行宽 {w} 超气泡宽");
        }
        assert_eq!(wrapped.replace('\n', " ").split_whitespace()
            .collect::<Vec<_>>(),
            sentence.split_whitespace().collect::<Vec<_>>());
        // 长中文气泡排版：中文里空格稀疏，旧算法无条件退回
        // 上一个空格断行，行长参差且标点落行首；现逐字断行
        // 行长均匀、收尾标点不落行首、开括号不落行尾
        let reply = "机器人沿黑线行驶时需要不断修正方向，并根据传感器读数调整左右电机速度。"
            .repeat(3);
        let longest = reply.chars().map(ai_char_width).sum::<f32>();
        let bubble_w = ai_bubble_text_width(longest, 362.0);
        let wrapped = ai_wrap_bubble_text(&reply, bubble_w);
        assert_eq!(wrapped.replace('\n', ""), reply);
        for line in wrapped.lines() {
            let w: f32 = line.chars().map(ai_char_width).sum();
            assert!(w <= bubble_w, "行宽 {w} 超气泡宽 {bubble_w}");
            let first = line.chars().next().unwrap();
            assert!(!matches!(first, '。' | '，' | '、' | '」'),
                "收尾标点落行首：{line}");
            let last = line.chars().last().unwrap();
            assert!(!matches!(last, '「' | '（' | '“'),
                "开括号落行尾：{line}");
        }
        // 除最后一行外每行都接近满宽，不再出现六成短行
        let lines: Vec<&str> = wrapped.lines().collect();
        for line in &lines[..lines.len() - 1] {
            let w: f32 = line.chars().map(ai_char_width).sum();
            assert!(w >= bubble_w * 0.85,
                "行太短排版参差：{line}（{w}/{bubble_w}）");
        }
    }

    #[test]
    fn hex_and_radix_number_literals() {
        // AI 生成代码的 0x7fffffff 此前整段反向生成报暂不支持：
        // 数字字面量统一认 0x/0o/0b 与下划线分隔
        assert_eq!(py_number_value("0x7fffffff"), Some(2147483647.0));
        assert_eq!(py_number_value("0XFF"), Some(255.0));
        assert_eq!(py_number_value("-0x10"), Some(-16.0));
        assert_eq!(py_number_value("0o17"), Some(15.0));
        assert_eq!(py_number_value("0b1010"), Some(10.0));
        assert_eq!(py_number_value("1_000_000"), Some(1000000.0));
        assert_eq!(py_number_value("0x_ff"), Some(255.0));
        assert_eq!(py_number_value("3.14"), Some(3.14));
        assert_eq!(py_number_value(".5"), Some(0.5));
        assert_eq!(py_number_value("1e3"), Some(1000.0));
        for bad in ["0x", "0xG", "0b2", "0123", "inf", "nan",
                    "1__0", "_1", "1_", "1_.5", "1e", ".", "",
                    "abc", "1.2.3"] {
            assert_eq!(py_number_value(bad), None, "{bad}");
        }
        // 反向生成 + 试运行 + 代码生成原样保留十六进制写法
        let (chain, _, _) = parse_python_to_blocks(
            "LIMIT = 0x7fffffff\nmask = 0xff\nprint(LIMIT)\n\
             print(0b1010 & mask)\nprint(-0x10 + 0o17)\n\
             print([0x1, 0x2][1])\n").unwrap();
        let mut out = Vec::new();
        chain.run(&mut HashMap::new(), &mut out, &HashMap::new(),
                  0, 0, 0);
        assert_eq!(out, vec!["2147483647".to_string(),
                             "10".to_string(), "-1".to_string(),
                             "2".to_string()]);
        assert!(chain.code(0).contains("0x7fffffff"),
                "{}", chain.code(0));
        // 槽位文本/范围钳制同样认十六进制
        assert_eq!(parse_value_text("0xff", &HashMap::new())
            .unwrap().as_num(), Some(255.0));
        assert_eq!(clamp_range_text((0, 255), "0xff"), "255");
        assert_eq!(clamp_range_text((0, 255), "0x1ff"), "255");
    }

    #[test]
    fn builtin_function_reference_map_str() {
        // map(str, xs) 输出内容此前报「模块 str 未定义」：
        // 内置函数当函数引用传参须按内置语义求值
        let (chain, _, _) = parse_python_to_blocks(
            "nums = [1, 22, 333]\n\
             print(' '.join(map(str, nums)))\n\
             print(list(map(int, ['4', '5'])))\n\
             print(list(filter(None, [0, 1, '', 'x'])))\n\
             print(sorted(['bbb', 'a', 'cc'], key=len))\n\
             print(max(['bbb', 'a'], key=len))\n\
             print(sorted([10, 2, 30], key=str))\n").unwrap();
        let mut out = Vec::new();
        chain.run(&mut HashMap::new(), &mut out, &HashMap::new(),
                  0, 0, 0);
        assert_eq!(out, vec!["1 22 333".to_string(),
                             "[4, 5]".to_string(),
                             "[1, 'x']".to_string(),
                             "['a', 'cc', 'bbb']".to_string(),
                             "bbb".to_string(),
                             "[10, 2, 30]".to_string()]);
        assert!(chain.code(0).contains("key=len"),
                "{}", chain.code(0));
        // 用户自定同名函数优先于内置，不被 str 兜底截胡
        let (chain, _, _) = parse_python_to_blocks(
            "def str(x):\n    return 'U'\n\
             print(list(map(str, [1, 2])))\n").unwrap();
        let mut map = HashMap::new();
        collect_modules(&chain, &mut map);
        let mut out = Vec::new();
        chain.run(&mut HashMap::new(), &mut out, &map, 0, 0, 0);
        assert_eq!(out, vec!["['U', 'U']".to_string()]);
    }

    #[test]
    fn comment_block_removed_note_notepad() {
        // 逻辑分类不再有注释积木（中英都不出现），
        // 注释改走右键记事本（积木 note 字段）
        for en in [false, true] {
            for cat in categories_lang(en) {
                for section in &cat.sections {
                    assert!(section.blocks.iter()
                        .all(|b| b.kind != "comment"),
                        "{} {}", cat.name, section.title);
                }
            }
        }
        // note 随积木序列化往返；空 note 不写进存档；
        // 旧存档无 note 字段按空处理
        let mut b = Block::new("text_print", "输出", [255, 159, 10], "1");
        assert!(!b.has_note());
        let json = serde_json::to_string(&b).unwrap();
        assert!(!json.contains("\"note\""), "{json}");
        b.note = "第一行\n第二行".into();
        assert!(b.has_note());
        let json = serde_json::to_string(&b).unwrap();
        let back: Block = serde_json::from_str(&json).unwrap();
        assert_eq!(back.note, "第一行\n第二行");
        let old: Block = serde_json::from_str(
            r#"{"kind":"text_print","label":"输出","colour":[255,159,10],
                "value":"1","x":0.0,"y":0.0,"next":null,"body":null,
                "input":null}"#).unwrap();
        assert_eq!(old.note, "");
        // 生成代码：记事本写成本积木上方的 # 注释（多行逐行）
        assert_eq!(b.code(0), "# 第一行\n# 第二行\nprint(1)\n");
        // 嵌入表达式的记事本写到宿主语句上方
        let mut host = Block::new("var_set", "设 A 为", [255, 55, 95], "");
        host.var_name = "A".into();
        let mut expr = Block::new("math_number", "数字", [48, 209, 88], "50");
        expr.note = "阈值".into();
        host.input = Some(Box::new(expr));
        assert_eq!(host.code(0), "# 阈值\nA = 50\n");
        // C 形块腔内积木的记事本带缩进
        let mut inner = Block::new("text_print", "输出", [255, 159, 10], "2");
        inner.note = "腔内说明".into();
        let outer = cblock("repeat", "重复执行", inner);
        assert!(outer.code(0).contains("  # 腔内说明\n  print(2)\n"),
                "{}", outer.code(0));
        // 纯空白记事本不生成注释
        let mut blank = Block::new("text_print", "输出", [255, 159, 10], "3");
        blank.note = "  \n ".into();
        assert!(!blank.has_note());
        assert_eq!(blank.code(0), "print(3)\n");
    }

    #[test]
    fn generic_download_protocol_and_code() {
        // 通用下载编码/校验已知向量（无固件 bin/SLIP 路径）
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert!(raw_repl_write_script("aGVsbG8=", false)
            .contains("open('main.py','wb')"));
        assert!(raw_repl_write_script("aGVsbG8=", true)
            .contains("open('main.py','ab')"));
        // 下载代码注入通用真机 hw 驱动，不留占位接口、不绑某块板
        let mut chain = Block::hw(
            "hw_pin_mode", "将引脚", [10, 132, 255], "GPIO2", "输出");
        chain.next = Some(Box::new(Block::hw(
            "hw_digital_write", "引脚", [10, 132, 255],
            "GPIO2", "高电平")));
        let code = micropython_download_code_for(
            &[chain], &[]).unwrap();
        assert!(code.contains("class _RobotBlocksHW"));
        assert!(code.contains("hw = _RobotBlocksHW()"));
        assert!(code.contains("def _pin_id(self, pin):"), "{code}");
        assert!(code.contains("hw.pin_mode(GPIO2, \"output\")")
                || code.contains("hw.pin_mode(2, \"output\")"), "{code}");
        assert!(!code.contains("占位接口"));
        assert!(!code.contains("ESP32"), "{code}");
        assert!(!code.contains("range(49)"), "{code}");
        // 板上命名引脚原样交给 machine.Pin（通用，不写死范围）
        let named = Block::hw(
            "hw_pin_mode", "将引脚", [10, 132, 255], "PA5", "输出");
        let code = micropython_download_code_for(
            &[named], &[]).unwrap();
        assert!(code.contains("PA5"), "{code}");
        // 已删除模块的旧积木下载拦截真报错点名，不崩
        let old = Block::new(
            "ext_led_blink", "LED闪烁 引脚 次数", [255, 193, 7], "3");
        let err = micropython_download_code_for(
            &[old], &["led".into()]).unwrap_err();
        assert!(err.contains("未知积木"), "{err}");
        assert!(err.contains("ext_led_blink"), "{err}");
        // FAQ 口径：通用下载一个按键，不再有固件烧录面板
        assert_eq!(match_faq("怎么下载程序到开发板").map(|f| f.title),
                   Some("下载到开发板"));
    }

    #[test]
    fn raw_repl_buffered_and_diagnosis() {
        // 横幅和提示符同包到达：取横幅后提示符留在缓冲，
        // 不能丢弃再等一个不会再来的提示符
        let mut buf = b"\r\nraw REPL; CTRL-B to exit\r\n>".to_vec();
        assert!(take_until_needle(&mut buf, b"raw REPL; CTRL-B to exit")
            .is_some());
        assert_eq!(buf, b"\r\n>".to_vec());
        assert!(take_until_needle(&mut buf, b">").is_some());
        // OK 与输出同包：取 OK 后输出帧完整保留
        let mut buf = b"OKRB_OK\r\n\x04\x04>".to_vec();
        assert!(take_until_needle(&mut buf, b"OK").is_some());
        assert_eq!(buf, b"RB_OK\r\n\x04\x04>".to_vec());
        // ESP-IDF 日志：串口通、不是 MicroPython，不换波特率重试
        let log = b"I (7799) wifi: Wait for next scan\r\n\
                    I (15319) AudioCodec: Set output enable to false\r\n";
        assert!(is_esp_idf_log(&String::from_utf8_lossy(log)));
        let (msg, retry) = repl_failure(log, "COM5", 115200);
        assert!(msg.contains("串口通信正常"), "{msg}");
        assert!(msg.contains("ESP-IDF"), "{msg}");
        assert!(!retry);
        // 无响应/乱码才换 115200 重试；可读但非 REPL 不换
        let (msg, retry) = repl_failure(b"", "COM5", 9600);
        assert!(msg.contains("无响应"), "{msg}");
        assert!(retry);
        let (_, retry) = repl_failure(&[0xff, 0x00, 0xfe, 0x01, 0x80],
                                      "COM5", 9600);
        assert!(retry);
        let (msg, retry) = repl_failure(b"hello board\r\n", "COM5", 115200);
        assert!(msg.contains("hello board"), "{msg}");
        assert!(!retry);
        assert!(!is_esp_idf_log("MicroPython v1.24\r\n>>> "));
        // ESP32 跑 MicroPython 的 ROM 启动日志不算 ESP-IDF
        assert!(!is_esp_idf_log(
            "ESP-ROM:esp32s3-20210327\r\nrst:0x1 (POWERON),boot:0x8\r\n"));
        // DTR 只在 115200 无响应/乱码时兜底置位：已收到可读
        // 日志（ESP-IDF，retryable=false）永不碰控制线，板子
        // 不重启、日志直接显示；波特率不对先换 115200
        assert!(should_assert_dtr_fallback(115200, true, false));
        assert!(!should_assert_dtr_fallback(115200, false, false));
        assert!(!should_assert_dtr_fallback(9600, true, false));
        assert!(!should_assert_dtr_fallback(115200, true, true));
    }

    fn chain_blocks(mut blocks: Vec<Block>) -> Block {
        let mut head = blocks.remove(0);
        if !blocks.is_empty() {
            head.next = Some(Box::new(chain_blocks(blocks)));
        }
        head
    }

    #[test]
    fn pio_board_catalog() {
        // 精选目录：55 块常用板、6 个家族分类、全部支持 arduino
        assert_eq!(pio_boards().len(), 56);
        let cats = pio_board_categories();
        assert_eq!(cats.len(), 6);
        assert_eq!(cats.iter().map(|c| c.count).sum::<usize>(),
                   55);
        assert_eq!(cats.iter().map(|c| c.count)
            .collect::<Vec<_>>(), vec![15, 21, 4, 9, 1, 6]);
        assert!(pio_boards().iter()
            .all(|b| b.supports_arduino()));
        let uno = pio_board_by_id("uno").unwrap();
        assert_eq!(uno.name, "Arduino Uno");
        assert_eq!(uno.platform, "atmelavr");
        assert_eq!(uno.mcu, "ATMEGA328P");
        assert!(uno.supports_arduino());
        let s3 = pio_board_by_id("esp32-s3-devkitc-1").unwrap();
        assert_eq!(s3.platform, "espressif32");
        assert!(s3.supports_arduino());
        // 分类显示名映射 + 未映射回原名
        assert_eq!(pio_platform_display_name("espressif32"),
                   "Espressif 32");
        assert_eq!(pio_platform_display_name("atmelavr"),
                   "Atmel AVR");
        assert_eq!(pio_platform_display_name("no_such_platform"),
                   "no_such_platform");
        // 搜索：name/id/mcu/vendor/platform 不分大小写
        assert!(pio_board_matches(uno, "uno"));
        assert!(pio_board_matches(uno, "ATMEGA328"));
        assert!(pio_board_matches(s3, "esp32s3"));
        let pico = pio_board_by_id("pico").unwrap();
        assert!(pio_board_matches(pico, "raspberry"));
        assert!(!pio_board_matches(uno, "esp32"));
        // 分类 + 搜索同时生效
        assert_eq!(pio_board_category("uno"), "Arduino");
        assert_eq!(pio_board_category("esp32-s3-devkitc-1"),
                   "ESP32");
        assert_eq!(pio_board_category("pico"), "Raspberry Pi");
        assert_eq!(pio_board_category("teensy40"), "其他");
        assert_eq!(pio_filter_boards(Some("Raspberry Pi"), "")
            .len(), 1);
        assert_eq!(pio_filter_boards(Some("ESP32"), "xiao")
            .len(), 3);
        assert_eq!(pio_filter_boards(None, "").len(), 55);
    }

    #[test]
    fn platformio_ini_boards() {
        assert_eq!(platformio_ini(
                pio_board_by_id("esp32-s3-devkitc-1").unwrap(), &[]),
            "[env:esp32-s3-devkitc-1]\nplatform = espressif32@6.5.0\nboard = esp32-s3-devkitc-1\nframework = arduino\nmonitor_speed = 115200\nplatform_packages =\n    framework-arduinoespressif32@https://dl.espressif.cn/github_assets/espressif/arduino-esp32/releases/download/2.0.14/esp32-2.0.14.zip\n");
        assert_eq!(platformio_ini(pio_board_by_id("uno").unwrap(), &[]),
            "[env:uno]\nplatform = atmelavr\nboard = uno\nframework = arduino\nmonitor_speed = 115200\n");
        // 通用板子同样按目录生成
        assert_eq!(platformio_ini(pio_board_by_id("pico").unwrap(), &[]),
            "[env:pico]\nplatform = raspberrypi\nboard = pico\nframework = arduino\nmonitor_speed = 115200\n");
        // C6/H2 需 Arduino core 3.x：官方 espressif32 全系列
        // core 2.0.x 不支持，走 pioarduino 平台，不钉 6.9.0
        for id in ["esp32-c6-devkitc-1", "esp32-h2-devkitm-1",
                   "seeed_xiao_esp32c6"] {
            let ini = platformio_ini(
                pio_board_by_id(id).unwrap(), &[]);
            assert!(ini.contains(
                "platform = https://github.com/pioarduino/platform-espressif32/releases/download/61.04.00/platform-espressif32.zip"),
                "{id}: {ini}");
            assert!(!ini.contains("espressif32@"), "{id}: {ini}");
        }
        // env 名清洗：+ 和 . 换 -（精选表外 id 构造验证）
        let mut odd = pio_board_by_id("uno").unwrap().clone();
        odd.id = "STC89C516RD+".into();
        assert_eq!(odd.env_name(), "STC89C516RD-");
        odd.id = "t102-v1.1".into();
        assert_eq!(odd.env_name(), "t102-v1-1");
        // lib_deps 只在用到库时出现
        let ini = platformio_ini(
            pio_board_by_id("esp32-s3-devkitc-1").unwrap(),
            &["adafruit/Adafruit NeoPixel".to_string()]);
        assert!(ini.contains(
            "lib_deps =\n    adafruit/Adafruit NeoPixel\n"), "{ini}");
        assert!(!platformio_ini(
            pio_board_by_id("uno").unwrap(), &[])
            .contains("lib_deps"));
    }

    #[test]
    fn download_target_settings_roundtrip() {
        for target in [DownloadTarget::MicroPython,
                       DownloadTarget::Pio("uno".into()),
                       DownloadTarget::Pio(
                           "esp32-s3-devkitc-1".into())] {
            assert_eq!(DownloadTarget::from_id(target.id()), target);
        }
        // 旧 settings 值迁移到目录 id
        assert_eq!(DownloadTarget::from_id("esp32-s3"),
            DownloadTarget::Pio("esp32-s3-devkitc-1".into()));
        assert_eq!(DownloadTarget::from_id("arduino-uno"),
            DownloadTarget::Pio("uno".into()));
        // 旧 settings 无字段/坏值/目录外 id 回默认 MicroPython
        assert_eq!(DownloadTarget::from_id(""),
                   DownloadTarget::MicroPython);
        assert_eq!(DownloadTarget::from_id("unknown"),
                   DownloadTarget::MicroPython);
        assert_eq!(DownloadTarget::MicroPython.pio_board(), None);
        assert_eq!(DownloadTarget::from_id("uno").pio_board()
            .map(|b| b.id.as_str()), Some("uno"));
        // 标签：无内核版型备注「无内核」，有内核不备注
        assert_eq!(DownloadTarget::MicroPython.label(),
                   "MicroPython");
        assert_eq!(DownloadTarget::from_id("uno").label(),
                   "Arduino Uno（无内核）");
        assert!(!DownloadTarget::from_id("esp32-s3").label()
            .contains("无内核"));
        // 无内核下载真报错点名版型
        let err = no_kernel_error(
            pio_board_by_id("uno").unwrap());
        assert!(err.contains("Arduino Uno 无内核"), "{err}");
        // 不支持 arduino 的板子下载前真报错点名（精选表
        // 全支持，构造数据测兜底校验函数）
        let mut board = pio_board_by_id("uno").unwrap().clone();
        board.name = "1Bitsy".into();
        board.frameworks = vec!["libopencm3".into()];
        assert!(!board.supports_arduino());
        let err = check_arduino_board(&board).unwrap_err();
        assert!(err.contains("1Bitsy"), "{err}");
        assert!(err.contains("不支持 Arduino"), "{err}");
        assert!(check_arduino_board(
            pio_board_by_id("uno").unwrap()).is_ok());
    }

    #[test]
    fn arduino_blink_code() {
        let mut repeat = Block::new("repeat", "重复执行",
                                    [94, 92, 230], "10");
        repeat.body = Some(Box::new(chain_blocks(vec![
            Block::hw("hw_digital_write", "引脚", [10, 132, 255],
                      "D13", "高电平"),
            Block::new("hw_delay_ms", "延时", [10, 132, 255], "500"),
            Block::hw("hw_digital_write", "引脚", [10, 132, 255],
                      "D13", "低电平"),
            Block::new("hw_delay_ms", "延时", [10, 132, 255], "500"),
        ])));
        let canvas = vec![chain_blocks(vec![
            Block::new("program_start", "程序开始", [255, 191, 0], ""),
            Block::hw("hw_pin_mode", "将引脚", [10, 132, 255],
                      "D13", "输出"),
            repeat,
        ])];
        let code = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap();
        assert!(code.contains("#include <Arduino.h>"), "{code}");
        assert!(code.contains("void setup() {"), "{code}");
        assert!(code.contains("  Serial.begin(115200);"), "{code}");
        assert!(code.contains("  pinMode(13, OUTPUT);"), "{code}");
        assert!(code.contains(
            "for (long rb_i_1 = 0, rb_n_1 = (long)(10); rb_i_1 < rb_n_1; rb_i_1++) {"),
            "{code}");
        assert!(code.contains("digitalWrite(13, HIGH);"), "{code}");
        assert!(code.contains("digitalWrite(13, LOW);"), "{code}");
        assert!(code.contains(
            "delay((unsigned long)max(0.0, (double)(500)));"), "{code}");
        assert!(code.contains("void loop() {}"), "{code}");
        // ESP32-S3 同一程序同样生成
        let code = arduino_code_for(&canvas, pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap();
        assert!(code.contains("pinMode(13, OUTPUT);"), "{code}");
    }

    #[test]
    fn arduino_if_var_print_and_chinese_var() {
        let mut if_b = Block::new("if", "如果", [255, 159, 10], "A < 5");
        if_b.body = Some(Box::new(
            Block::new("text_print", "输出", [255, 159, 10], "A")));
        let canvas = vec![chain_blocks(vec![
            Block::var_block("var_set", "设 A 为".into(),
                             [255, 55, 95], "0", "A"),
            if_b,
            Block::var_block("var_change", "A 增加".into(),
                             [255, 55, 95], "1", "A"),
        ])];
        let code = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap();
        assert!(code.contains("double A = 0;"), "{code}");
        assert!(code.contains("  A = 0;"), "{code}");
        assert!(code.contains("  if (A < 5) {"), "{code}");
        assert!(code.contains("    Serial.println(A);"), "{code}");
        assert!(code.contains("  A += 1;"), "{code}");
        // 中文变量名映射 rb_var_N，声明处注释原名
        let mut print = Block::new("text_print", "输出",
                                   [255, 159, 10], "");
        print.input = Some(Box::new(Block::var_block(
            "var_get", "变量 速度".into(), [255, 55, 95], "", "速度")));
        let canvas = vec![chain_blocks(vec![
            Block::var_block("var_set", "设 速度 为".into(),
                             [255, 55, 95], "10", "速度"),
            print,
        ])];
        let code = arduino_code_for(&canvas, pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap();
        assert!(code.contains("double rb_var_1 = 0; // 速度"), "{code}");
        assert!(code.contains("  rb_var_1 = 10;"), "{code}");
        assert!(code.contains("  Serial.println(rb_var_1);"), "{code}");
    }

    #[test]
    fn arduino_module_function() {
        let mut def = Block::var_block("module_def", "定义 加倍".into(),
                                       [0, 168, 150], "x", "加倍");
        def.body = Some(Box::new(
            Block::new("return", "返回", [255, 159, 10], "x * 2")));
        let mut set_a = Block::var_block("var_set", "设 A 为".into(),
                                         [255, 55, 95], "", "A");
        let mut call = Block::var_block(
            "module_call_expr", "调用 加倍".into(), [0, 168, 150],
            "", "加倍");
        call.left_text = "21".into();
        set_a.input = Some(Box::new(call));
        let code = arduino_code_for(&[def, set_a], pio_board_by_id("uno").unwrap())
            .unwrap();
        assert!(code.contains("double rb_func_1(double x) {"), "{code}");
        assert!(code.contains("  return x * 2;"), "{code}");
        assert!(code.contains("  A = rb_func_1(21);"), "{code}");
    }

    #[test]
    fn arduino_unsupported_blocks_named_all() {
        let mut set_a = Block::var_block("var_set", "设 A 为".into(),
                                         [255, 55, 95], "", "A");
        set_a.input = Some(Box::new(
            Block::new("list_create", "列表", [175, 82, 222], "1, 2")));
        let mut print = Block::new("text_print", "输出",
                                   [255, 159, 10], "");
        print.input = Some(Box::new(
            Block::new("input", "输入", [175, 82, 222], "")));
        let car = Block::new("ext_led_blink", "LED闪烁 引脚 次数",
                             [255, 193, 7], "3");
        let canvas = vec![chain_blocks(vec![set_a, print, car])];
        let err = arduino_code_for(&canvas, pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap_err();
        // 全部不支持项一次性点名，不只报第一个
        assert!(err.contains("list_create"), "{err}");
        assert!(err.contains("(input)"), "{err}");
        assert!(err.contains("ext_led_blink"), "{err}");
        // 空参数真报错，不生成 None
        let canvas = vec![Block::new("text_print", "输出",
                                     [255, 159, 10], "")];
        let err = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap_err();
        assert!(err.contains("为空"), "{err}");
    }

    #[test]
    fn arduino_uno_limits_named_esp32_ok() {
        let canvas = vec![chain_blocks(vec![
            Block::hw("hw_pin_mode", "将引脚", [10, 132, 255],
                      "D13", "下拉输入"),
            Block::hw("hw_pwm_frequency", "引脚", [10, 132, 255],
                      "D9", "490"),
            Block::hw("hw_serial_init", "串口", [10, 132, 255],
                      "1", "115200"),
        ])];
        let err = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap_err();
        assert!(err.contains("不支持下拉输入"), "{err}");
        assert!(err.contains("不支持 PWM 频率"), "{err}");
        assert!(err.contains("没有串口 1"), "{err}");
        let code = arduino_code_for(&canvas, pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap();
        assert!(code.contains("pinMode(13, INPUT_PULLDOWN);"), "{code}");
        assert!(code.contains(
            "analogWriteFrequency(9, (uint32_t)(490));"), "{code}");
        assert!(code.contains("Serial1.begin(115200);"), "{code}");
        // Uno 中断只有 D2/D3
        let canvas = vec![Block::hw(
            "hw_interrupt_enable", "引脚", [10, 132, 255],
            "D13", "上升沿")];
        let err = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap_err();
        assert!(err.contains("只有 D2/D3"), "{err}");
        let canvas = vec![Block::hw(
            "hw_interrupt_enable", "引脚", [10, 132, 255],
            "D2", "上升沿")];
        let code = arduino_code_for(&canvas, pio_board_by_id("uno").unwrap())
            .unwrap();
        assert!(code.contains(
            "attachInterrupt(digitalPinToInterrupt(2), rb_isr_2, RISING);"),
            "{code}");
    }

    #[test]
    fn led_color_hex_roundtrip_and_fallback() {
        assert_eq!(format_led_color(parse_led_color("#FF0000")), "#FF0000");
        assert_eq!(format_led_color(parse_led_color("00ff80")), "#00FF80");
        assert_eq!(format_led_color(parse_led_color("#F00")), "#FF0000");
        // 旧值/空/非法回退红色
        for bad in ["", "128", "red", "#GGGGGG", "#12345"] {
            assert_eq!(parse_led_color(bad), [255, 0, 0], "{bad}");
            assert_eq!(parse_led_color_strict(bad), None, "{bad}");
        }
        assert_eq!(clamp_led_rgb(-5, 128, 300), [0, 128, 255]);
        // 代码生成带引号
        let def = ext_block_def("ext_led_color").unwrap();
        assert!(def.param_text);
        assert_eq!(def.default_value, "#FF0000");
    }

    #[test]
    fn led_module_blocks_reasonable() {
        // 只留基础控制 4 块，灯光效果组已删，无假传感块
        let led = builtin_extensions().into_iter()
            .find(|e| e.id == "led").unwrap();
        let kinds: Vec<&str> = led.sections.iter()
            .flat_map(|s| s.blocks.iter().map(|b| b.kind.as_str()))
            .collect();
        assert_eq!(kinds, vec![
            "ext_led_on", "ext_led_off", "ext_led_color",
            "ext_led_set_brightness"]);
        for gone in ["ext_led_blink", "ext_led_breathe",
                     "ext_led_rainbow", "ext_led_flow"] {
            assert!(ext_block_def(gone).is_none(), "{gone} 应已删除");
        }
        assert!(ext_block_def("ext_led_brightness").is_none());
        assert!(ext_block_def("ext_led_is_on").is_none());
        // 默认值与范围槽
        for (kind, def_v, range) in [
            ("ext_led_set_brightness", "128", Some((0, 255))),
        ] {
            let def = ext_block_def(kind).unwrap();
            assert_eq!(def.default_value, def_v, "{kind}");
            let b = Block::new(kind, &def.label, [255, 193, 7],
                               &def.default_value);
            assert_eq!(b.slot_range(EditField::Value), range, "{kind}");
        }
        // 通用模块：全部带引脚参数，默认 48
        for kind in ["ext_led_on", "ext_led_off"] {
            let def = ext_block_def(kind).unwrap();
            assert!(def.has_param, "{kind}");
            assert_eq!(def.default_value, "48", "{kind}");
        }
        // 双槽块引脚默认 48，旧程序无引脚回退 48
        let cat = led.to_category();
        let color = &cat.sections[0].blocks[2];
        assert_eq!(color.left_text, "48");
        let old = Block::new("ext_led_color", "设置LED颜色", [0,0,0], "#FF0000");
        assert_eq!(old.led_pin(), "48");
    }

    #[test]
    fn arduino_led_blocks_esp32s3_and_uno() {
        let led = |kind: &str, label: &str, v: &str|
            Block::new(kind, label, [255, 193, 7], v);
        // ESP32-S3：点亮/熄灭走板载 RGB NeoPixel
        let canvas = vec![chain_blocks(vec![
            led("ext_led_on", "点亮LED", ""),
            led("ext_led_off", "熄灭LED", ""),
        ])];
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("esp32-s3-devkitc-1").unwrap()).unwrap();
        assert!(prog.code.contains(
            "Adafruit_NeoPixel rb_led_strip_48(1, 48,"), "{}", prog.code);
        assert!(prog.code.contains("rb_led_strip_48.begin();"),
                "{}", prog.code);
        assert!(prog.code.contains("rb_led_show_48();"), "{}", prog.code);
        assert!(prog.code.contains("rb_led_strip_48.clear();"),
                "{}", prog.code);
        assert_eq!(prog.lib_deps,
                   vec!["adafruit/Adafruit NeoPixel".to_string()]);
        // 颜色解析成 RGB 分量
        let canvas = vec![led("ext_led_color", "设置LED颜色 色值",
                              "#00FF80")];
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("esp32-s3-devkitc-1").unwrap()).unwrap();
        assert!(prog.code.contains(
            "rb_led_r_48 = 0; rb_led_g_48 = 255; rb_led_b_48 = 128;"),
            "{}", prog.code);
        assert_eq!(prog.lib_deps.len(), 1);
        // Uno 同样按引脚走 NeoPixel，任何板子都能下载
        let mut bright = led("ext_led_set_brightness",
                             "设置LED亮度 引脚 亮度", "128");
        bright.left_text = "6".into();
        let canvas = vec![chain_blocks(vec![
            led("ext_led_on", "点亮LED 引脚", "6"),
            bright,
            led("ext_led_off", "熄灭LED 引脚", "6"),
        ])];
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(prog.code.contains(
            "Adafruit_NeoPixel rb_led_strip_6(1, 6,"), "{}", prog.code);
        assert!(prog.code.contains("rb_led_show_6();"), "{}", prog.code);
        assert_eq!(prog.lib_deps.len(), 1);
        // C6 颜色块不再报没有板载 RGB
        let mut color = led("ext_led_color",
                            "设置LED颜色 引脚 色值", "#FF0000");
        color.left_text = "8".into();
        let prog = arduino_program_for(&vec![color],
            pio_board_by_id("esp32-c6-devkitc-1").unwrap()).unwrap();
        assert!(prog.code.contains("rb_led_strip_8(1, 8,"), "{}", prog.code);
        // ESP32 硬件 PWM：core 2.x/3.x 版本宏双分支
        let canvas = vec![chain_blocks(vec![
            Block::hw("hw_pwm_write", "引脚", [10, 132, 255],
                      "21", "128"),
            Block::hw("hw_pwm_frequency", "引脚", [10, 132, 255],
                      "21", "1000"),
        ])];
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("esp32-s3-devkitc-1").unwrap()).unwrap();
        assert!(prog.code.contains(
            "#if ESP_ARDUINO_VERSION >= ESP_ARDUINO_VERSION_VAL(3, 0, 0)"),
            "{}", prog.code);
        assert!(prog.code.contains("analogWriteResolution(pin, 8)"),
                "{}", prog.code);
        assert!(prog.code.contains("ledcSetup("), "{}", prog.code);
        assert!(prog.code.contains("ledcAttachPin("), "{}", prog.code);
        assert!(prog.code.contains("ledcWrite("), "{}", prog.code);
        assert!(prog.code.contains("rb_pwm_write(21,"), "{}", prog.code);
        assert!(prog.code.contains("rb_pwm_frequency(21,"),
                "{}", prog.code);
        // 参数超范围真报错
        let canvas = vec![led("ext_led_set_brightness",
                              "设置LED亮度 亮度", "300")];
        let err = arduino_code_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap_err();
        assert!(err.contains("超出范围"), "{err}");
    }

    #[test]
    fn generic_modules_definitions_and_translations() {
        // 七个通用模块积木清单：带引脚参数、无假传感块
        let expect: Vec<(&str, Vec<&str>)> = vec![
            ("servo", vec!["ext_servo_angle", "ext_servo_speed",
                           "ext_servo_stop"]),
            ("led", vec!["ext_led_on", "ext_led_off",
                         "ext_led_color",
                         "ext_led_set_brightness"]),
            ("buzzer", vec!["ext_buzzer_beep", "ext_buzzer_stop"]),
            ("motor", vec!["ext_motor_run", "ext_motor_reverse",
                           "ext_motor_stop"]),
            ("display", vec!["ext_display_config",
                             "ext_display_wiring",
                             "ext_display_text",
                             "ext_display_number",
                             "ext_display_clear",
                             "ext_display_brightness"]),
            ("joystick", vec!["ext_joy_x", "ext_joy_y",
                              "ext_joy_pressed"]),
            ("wifi", vec!["ext_wifi_connect",
                          "ext_wifi_disconnect",
                          "ext_wifi_connected",
                          "ext_wifi_signal"]),
        ];
        for (id, kinds) in &expect {
            let ext = builtin_extensions().into_iter()
                .find(|e| &e.id == id).unwrap();
            let got: Vec<&str> = ext.sections.iter()
                .flat_map(|s| s.blocks.iter()
                    .map(|b| b.kind.as_str())).collect();
            assert_eq!(&got, kinds, "{id}");
        }
        // 已删假传感/效果块注册表查不到
        for gone in ["ext_servo_read", "ext_buzzer_note",
                     "ext_buzzer_melody", "ext_buzzer_volume",
                     "ext_buzzer_volume_read", "ext_motor_degrees",
                     "ext_motor_encoder", "ext_motor_is_running",
                     "ext_display_width", "ext_joy_up",
                     "ext_joy_down", "ext_joy_left",
                     "ext_joy_right", "ext_wifi_send",
                     "ext_wifi_received_count"] {
            assert!(ext_block_def(gone).is_none(), "{gone}");
        }
        // 分类积木默认值：引脚槽与参数槽拖出即可用
        let cat_block = |ext_id: &str, kind: &str| -> Block {
            let ext = builtin_extensions().into_iter()
                .find(|e| e.id == ext_id).unwrap();
            ext.to_category().sections.into_iter()
                .flat_map(|s| s.blocks)
                .find(|b| b.kind == kind).unwrap()
        };
        let servo = cat_block("servo", "ext_servo_angle");
        assert_eq!(servo.left_text, "9");
        assert_eq!(servo.value, "90");
        assert_eq!(servo.code(0), "servo.angle(\"9\", 90)\n");
        let beep = cat_block("buzzer", "ext_buzzer_beep");
        assert_eq!(beep.left_text, "8");
        assert_eq!(beep.value, "440");
        assert_eq!(beep.code(0), "buzzer.beep(\"8\", 440)\n");
        let motor = cat_block("motor", "ext_motor_run");
        assert_eq!(motor.left_text, "5");
        assert_eq!(motor.value, "50");
        assert_eq!(motor.code(0), "motor.run(\"5\", 50)\n");
        let joy_x = cat_block("joystick", "ext_joy_x");
        assert_eq!(joy_x.left_text, "A0");
        assert_eq!(joy_x.expr_code(), "joystick.x(\"A0\")");
        let wifi = cat_block("wifi", "ext_wifi_connect");
        assert_eq!(wifi.left_text, "MyWiFi");
        assert_eq!(wifi.code(0),
                   "wifi.connect(\"MyWiFi\", \"\")\n");
        // 显示屏设置/接线默认值与代码
        let dcfg = cat_block("display", "ext_display_config");
        assert_eq!(dcfg.left_text, "I2C");
        assert_eq!(dcfg.value, "128×64");
        assert_eq!(dcfg.code(0),
                   "display.config(\"I2C\", \"128×64\")\n");
        let dwire = cat_block("display", "ext_display_wiring");
        assert_eq!(dwire.value, "0x3C");
        assert_eq!(dwire.code(0),
                   "display.wiring(\"0x3C\")\n");
        assert_eq!(parse_display_config("SPI", "128×32"),
                   Ok((true, 128, 32)));
        assert!(parse_display_config("UART", "128×64").is_err());
        // 分辨率宽高自填：任意合法宽×高通过，非法真报错
        assert_eq!(parse_display_config("I2C", "240×240"),
                   Ok((false, 240, 240)));
        assert_eq!(parse_display_config("I2C", "96x64"),
                   Ok((false, 96, 64)));
        assert!(parse_display_config("I2C", "0×64").is_err());
        assert!(parse_display_config("I2C", "128").is_err());
        assert!(parse_display_config("I2C", "宽×高").is_err());
        assert!(parse_display_wiring("0x3D", false).is_ok());
        assert!(parse_display_wiring("0x3E", false).is_err());
        assert_eq!(parse_display_wiring("DC9 CS10 RES8", true)
                   .map(|x| (x.1, x.2, x.3)),
                   Ok(("9".into(), "10".into(), "8".into())));
        assert!(parse_display_wiring("0x3C", true).is_err());
        // 试运行：非法协议/接线真报错
        let mut bad = dcfg.clone();
        bad.left_text = "UART".into();
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("协议")),
                "{out:?}");
        let mut bad = dwire.clone();
        bad.value = "随便".into();
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("接线")),
                "{out:?}");
        // MicroPython 下载放行通用模块并注入板端驱动
        let canvas = vec![chain_blocks(vec![
            servo.clone(), beep.clone(), motor.clone(),
            cat_block("display", "ext_display_text"),
            cat_block("wifi", "ext_wifi_connect"),
        ])];
        let enabled: Vec<String> = expect.iter()
            .map(|(id, _)| id.to_string()).collect();
        let code = micropython_download_code_for(
            &canvas, &enabled).unwrap();
        assert!(code.contains("class _RBServo"), "{code}");
        assert!(code.contains("class _RBDisplay"), "{code}");
        assert!(code.contains("servo = _RBServo()"), "{code}");
        assert!(code.contains("servo.angle(\"9\", 90)"), "{code}");
        assert!(code.contains("display.show_text(\"Hello\")"),
                "{code}");
        assert!(!code.contains("没有通用真机驱动"), "{code}");
        // 试运行真校验：频率/速度超范围、引脚不合法报错
        let mut bad = beep.clone();
        bad.value = "9000".into();
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("31 到 8000")),
                "{out:?}");
        let mut bad = motor.clone();
        bad.value = "101".into();
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("0 到 100")),
                "{out:?}");
        let mut bad = servo.clone();
        bad.left_text = "引脚!".into();
        let (_, out) = run_block(&bad);
        assert!(out.iter().any(|l| l.contains("引脚")),
                "{out:?}");
        // 已删块旧程序试运行真报错不崩
        let old = Block::new("ext_led_blink", "LED闪烁 引脚 次数",
                             [255, 193, 7], "3");
        let (_, out) = run_block(&old);
        assert!(out.iter().any(|l| l.contains("未知积木")),
                "{out:?}");
        // Arduino：Servo 库 + tone + analogWrite + SSD1306
        let canvas = vec![chain_blocks(vec![
            servo.clone(), beep.clone(), motor.clone(),
            cat_block("display", "ext_display_text"),
            cat_block("display", "ext_display_clear"),
        ])];
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(prog.code.contains("#include <Servo.h>"),
                "{}", prog.code);
        assert!(prog.code.contains("rb_servo_9.write("),
                "{}", prog.code);
        assert!(prog.code.contains("tone(8,"), "{}", prog.code);
        assert!(prog.code.contains("analogWrite(5,"),
                "{}", prog.code);
        assert!(prog.code.contains(
            "#include <Adafruit_SSD1306.h>"), "{}", prog.code);
        assert!(prog.code.contains("rb_display.println(\"Hello\");"),
                "{}", prog.code);
        assert!(prog.lib_deps.contains(
            &"arduino-libraries/Servo".to_string()),
            "{:?}", prog.lib_deps);
        assert!(prog.lib_deps.contains(
            &"adafruit/Adafruit SSD1306".to_string()),
            "{:?}", prog.lib_deps);
        assert!(prog.lib_deps.contains(
            &"adafruit/Adafruit GFX Library".to_string()),
            "{:?}", prog.lib_deps);
        // ESP32 舵机走 ESP32Servo，电机走 rb_pwm_write
        let prog = arduino_program_for(&canvas,
            pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap();
        assert!(prog.code.contains("#include <ESP32Servo.h>"),
                "{}", prog.code);
        assert!(prog.code.contains("rb_pwm_write(5,"),
                "{}", prog.code);
        assert!(prog.lib_deps.contains(
            &"madhephaestus/ESP32Servo".to_string()),
            "{:?}", prog.lib_deps);
        // 显示屏 SPI 128×32：Arduino 构造带引脚，缺接线真报错
        let mut spi_cfg = dcfg.clone();
        spi_cfg.left_text = "SPI".into();
        spi_cfg.value = "128×32".into();
        let mut spi_wire = dwire.clone();
        spi_wire.value = "DC9 CS10 RES8".into();
        let canvas = vec![chain_blocks(vec![
            spi_cfg.clone(), spi_wire,
            cat_block("display", "ext_display_text")])];
        let code = arduino_code_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains(
            "Adafruit_SSD1306 rb_display(128, 32, &SPI, 9, 8, 10)"),
            "{code}");
        assert!(code.contains("#include <SPI.h>"), "{code}");
        let canvas = vec![chain_blocks(vec![
            spi_cfg.clone(),
            cat_block("display", "ext_display_text")])];
        let err = arduino_code_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap_err();
        assert!(err.contains("DC/CS"), "{err}");
        // I2C 0x3D 地址进 Arduino begin
        let mut wire3d = dwire.clone();
        wire3d.value = "0x3D".into();
        let canvas = vec![chain_blocks(vec![
            wire3d, cat_block("display", "ext_display_clear")])];
        let code = arduino_code_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains("0x3D"), "{code}");
        // MicroPython SPI 缺接线下载前真报错
        let canvas = vec![chain_blocks(vec![
            spi_cfg, cat_block("display", "ext_display_text")])];
        let err = micropython_download_code_for(
            &canvas, &enabled).unwrap_err();
        assert!(err.contains("SPI"), "{err}");
        // 摇杆 Arduino 表达式：模拟读/数字读布尔
        let mut print = Block::new("text_print", "输出",
                                   [255, 159, 10], "");
        print.input = Some(Box::new(joy_x.clone()));
        let code = arduino_code_for(&[print],
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains("analogRead(A0)"), "{code}");
        let mut ifb = Block::new("if", "如果", [255, 159, 10], "");
        ifb.input = Some(Box::new(
            cat_block("joystick", "ext_joy_pressed")));
        let code = arduino_code_for(&[ifb],
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains("digitalRead(2) == LOW"), "{code}");
        // WiFi Arduino 仅 ESP32：Uno 真报错点名，ESP32 放行
        let canvas = vec![wifi.clone()];
        let err = arduino_code_for(&canvas,
            pio_board_by_id("uno").unwrap()).unwrap_err();
        assert!(err.contains("WiFi"), "{err}");
        assert!(err.contains("仅 ESP32"), "{err}");
        let code = arduino_code_for(&canvas,
            pio_board_by_id("esp32-s3-devkitc-1").unwrap())
            .unwrap();
        assert!(code.contains("#include <WiFi.h>"), "{code}");
        assert!(code.contains(
            "WiFi.begin(\"MyWiFi\", \"\");"), "{code}");
    }

    #[test]
    fn kernel_target_roundtrip_and_compile() {
        assert_eq!(DownloadTarget::from_id("esp32-kernel"),
                   DownloadTarget::Esp32Kernel);
        assert_eq!(DownloadTarget::Esp32Kernel.label(), "ESP32-S3 内核");
        // 内核标注判定：ESP32-S3/STM32F103 有内核，
        // 其余 ESP32/STM32 与其他版型走 PlatformIO
        for (id, kernel) in [
            ("esp32-s3-devkitc-1-n16r8v", true),
            ("seeed_xiao_esp32s3", true),
            ("bluepill_f103c8", true),
            ("nucleo_f103rb", true),
            ("esp32dev", false),
            ("esp32-c3-devkitm-1", false),
            ("blackpill_f411ce", false),
            ("uno", false),
        ] {
            assert_eq!(pio_board_by_id(id).unwrap().has_kernel(),
                       kernel, "{id}");
        }
        // 点亮 LED 引脚 48 + 等待 -> 字节码含 LED_ON 48
        let mut led = Block::new("ext_led_on", "点亮LED",
                                 [255, 159, 10], "48");
        led.next = Some(Box::new(Block::new(
            "time_wait", "等待", [255, 159, 10], "1000")));
        let mut start = Block::new("program_start", "程序开始",
                                   [255, 159, 10], "");
        start.next = Some(Box::new(led));
        let payload = kernel_compile(&[start]).unwrap();
        assert!(payload.windows(2).any(|w| w == [op::LED_ON, 48]));
        let frame = kernel_frame(&payload);
        assert_eq!(&frame[..4], b"RBK1");
        // 不支持积木点名报错
        let bad = Block::new("ext_servo_angle", "舵机转到",
                             [255, 159, 10], "90");
        assert!(kernel_compile(&[bad]).is_err());
    }

    #[test]
    fn kernel_flash_protocol_helpers() {
        // 芯片家族 -> 内核种类
        assert_eq!(KernelKind::for_platform("espressif32"),
                   Some(KernelKind::Esp32));
        assert_eq!(KernelKind::for_platform("ststm32"),
                   Some(KernelKind::Stm32));
        assert_eq!(KernelKind::for_platform("atmelavr"), None);
        // SLIP 转义：0xC0->DB DC，0xDB->DB DD，帧头尾 0xC0
        assert_eq!(slip_encode(&[0x01, 0xC0, 0xDB, 0x02]),
                   vec![0xC0, 0x01, 0xDB, 0xDC, 0xDB, 0xDD,
                        0x02, 0xC0]);
        // ESP32 FLASH_DATA 校验种子 0xEF 逐字节 XOR
        assert_eq!(esp_flash_checksum(&[]), 0xEF);
        assert_eq!(esp_flash_checksum(&[0xEF]), 0x00);
        assert_eq!(esp_flash_checksum(&[1, 2, 3]), 0xEF ^ 1 ^ 2 ^ 3);
        // STM32 AN3155 校验逐字节 XOR
        assert_eq!(stm32_checksum(&[0x08, 0x00, 0x00, 0x00]), 0x08);
        assert_eq!(stm32_checksum(&[0xFF, 0xFF]), 0x00);
        // 固件合法性：空/拿错文件烧录前点名
        assert!(validate_firmware(KernelKind::Esp32, &[]).is_err());
        assert!(validate_firmware(
            KernelKind::Esp32, &[0x00, 1, 2]).is_err());
        assert!(validate_firmware(
            KernelKind::Esp32, &[0xE9, 1, 2]).is_ok());
        assert!(validate_firmware(
            KernelKind::Stm32, &[0xE9, 1, 2, 3, 4, 5, 6, 7]).is_err());
        let mut stm = vec![0u8; 16];
        stm[..4].copy_from_slice(&0x2000_5000u32.to_le_bytes());
        assert!(validate_firmware(KernelKind::Stm32, &stm).is_ok());
        assert!(validate_firmware(
            KernelKind::Stm32, &vec![0u8; 64 * 1024 + 4]).is_err());
    }
    #[test]
    fn wait_delay_unit_ms_seconds() {
        // 默认毫秒、旧存档空单位=毫秒；切秒后各后端换算
        let mut w = Block::new("time_wait", "等待", [255,159,10], "2");
        assert_eq!(w.suffix(), "毫秒");
        assert!(w.code(0).contains("time.sleep(2 / 1000)"));
        w.left_text = "秒".into();
        assert_eq!(w.suffix(), "秒");
        assert!(w.code(0).contains("time.sleep(2)"));
        let code = arduino_code_for(&[w.clone()],
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains("(2) * 1000"), "{code}");
        let mut d = Block::new("hw_delay_ms", "延时", [0,0,0], "3");
        d.left_text = "秒".into();
        assert!(d.code(0).contains("hw.delay_ms((3) * 1000)"),
                "{}", d.code(0));
        let code = arduino_code_for(&[d],
            pio_board_by_id("uno").unwrap()).unwrap();
        assert!(code.contains("(3) * 1000"), "{code}");
    }
