//! stop-slop：中文 AI 写作痕迹检测 CLI（stop-slop-zh 配套，只检测不改写）。

mod candidates;
mod chat;
mod conversation;
mod guard;
mod hook;
mod prefs;
mod report;
mod rules;
mod text;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use text::Doc;

const USAGE: &str = "stop-slop —— 中文 AI 写作痕迹检测（只检测，不改写）

用法：
  stop-slop detect <文件或目录> [--chat [--history history.json|-] [--context context.json|-]] [--json] [--max-hits N]
  stop-slop detect --shots <shots.json|-> [--json] [--max-hits N]
  stop-slop candidates <文件> [--out 路径]
  stop-slop candidates --shots <shots.json|-> [--out 路径]
  stop-slop compare <改前> <改后> [--json] [--strict]
  stop-slop hook install|uninstall
  stop-slop brief --conversation <对话文件|->  按本轮对话判断是否需要回复
  stop-slop brief --proactive     主动联系前的写作提示
  stop-slop brief <本轮问题文件|->   起草前给一条提示，不回显原话
  stop-slop prefs check (--hook | --transcript 会话记录 | --session 会话ID) [--text 正文] <偏好文件>...
  stop-slop --version

detect      分级报告：A 机械改 / B 建议改 / F 标点指纹 / C 只报告 / X 慎改 / H 人审
candidates  抽语义层候选 JSON（rename / cohesion / colon / iso3），交给模型按判据填标签
compare     改前改后各检测一遍，输出 Markdown 对比表；两边都是文件时另查结构保护
            （YAML / 代码 / 标题 / 链接 / 表格 / 显式 id），--strict 时不通过返回非零

hook        Claude Code 发送前提醒：会话还没加载 stop-slop-zh 就要发中文时，拦一次提醒先加载

prefs       给发送钩子用：当前版本的偏好是不是还在 Claude Code 会话的上下文里。
            退出码 0 读过、1 没读过或文件变了、2 判断不了，后两种都不要放行

--shots     口播模式：输入 JSON 数组 [{id, text}, ...]（'-' 读 stdin），
            每个镜头当一段正文检测，命中带 shot 字段；默认列出全部命中

目录会递归读取 .md / .txt。规则说明见 https://github.com/leeguooooo/stop-slop-zh";

fn collect(path: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    let mut entries: Vec<_> = std::fs::read_dir(path)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        if p.is_dir() {
            collect(&p, out)?;
        } else if matches!(
            p.extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("md" | "txt" | "markdown")
        ) {
            out.push(p);
        }
    }
    Ok(())
}

fn load(target: &str) -> Result<Vec<Doc>, String> {
    let root = Path::new(target);
    if !root.exists() {
        return Err(format!("路径不存在：{target}"));
    }
    let mut files = Vec::new();
    collect(root, &mut files).map_err(|e| format!("读取失败：{e}"))?;
    if files.is_empty() {
        return Err(format!("{target} 下没有 .md / .txt 文件"));
    }
    let mut docs = Vec::new();
    for f in files {
        let bytes = std::fs::read(&f).map_err(|e| format!("读取 {} 失败：{e}", f.display()))?;
        let src = String::from_utf8_lossy(&bytes);
        let name = if root.is_dir() {
            f.strip_prefix(root).unwrap_or(&f).display().to_string()
        } else {
            f.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        docs.push(Doc::parse(&name, &src));
    }
    Ok(docs)
}

struct Opts {
    pos: Vec<String>,
    json: bool,
    max_hits: Option<usize>,
    out: Option<String>,
    shots: Option<String>,
    strict: bool,
}

/// 口播模式输入：镜头旁白列表。
#[derive(serde::Deserialize)]
struct Shot {
    id: String,
    text: String,
}

/// 把镜头拼成一篇 Markdown：每个镜头一段，返回文档和「段首行号 → 镜头 id」表。
fn shots_doc(src: &str) -> Result<(Doc, Vec<(usize, String)>), String> {
    let shots: Vec<Shot> =
        serde_json::from_str(src).map_err(|e| format!("--shots 不是 [{{id, text}}] 数组：{e}"))?;
    let mut md = String::new();
    let mut starts = Vec::new();
    let mut line = 1usize;
    for s in shots {
        // 旁白里的换行并成一段；去掉会被当成标题 / 列表 / 引用 / 表格的行首符号
        let t = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let t = t.trim_start_matches(['#', '>', '|', '-', '*', '+', ' ']);
        if t.is_empty() {
            continue;
        }
        starts.push((line, s.id));
        md.push_str(t);
        md.push_str("\n\n");
        line += 2;
    }
    if starts.is_empty() {
        return Err("--shots 里没有非空旁白".into());
    }
    Ok((Doc::parse("shots", &md), starts))
}

fn read_input(src: &str) -> Result<String, String> {
    if src == "-" {
        let mut b = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut b)
            .map_err(|e| format!("读取 stdin 失败：{e}"))?;
        Ok(b)
    } else {
        std::fs::read_to_string(src).map_err(|e| format!("读取 {src} 失败：{e}"))
    }
}

fn shot_of(starts: &[(usize, String)], line: usize) -> Option<String> {
    starts
        .iter()
        .rev()
        .find(|(l, _)| *l <= line)
        .map(|(_, id)| id.clone())
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        pos: Vec::new(),
        json: false,
        max_hits: None,
        out: None,
        shots: None,
        strict: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => o.json = true,
            "--strict" => o.strict = true,
            "--max-hits" => {
                let v = it.next().ok_or("--max-hits 需要一个数字")?;
                o.max_hits = Some(v.parse().map_err(|_| format!("--max-hits 不是数字：{v}"))?);
            }
            "--shots" => o.shots = Some(it.next().ok_or("--shots 需要 JSON 文件路径或 -")?.clone()),
            "--out" | "-o" => o.out = Some(it.next().ok_or("--out 需要路径")?.clone()),
            s if s.starts_with("--") => return Err(format!("未知参数：{s}")),
            _ => o.pos.push(a.clone()),
        }
    }
    Ok(o)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        println!("{USAGE}");
        return Ok(());
    };
    match cmd.as_str() {
        "-V" | "--version" | "version" => {
            println!("stop-slop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        "brief" => {
            if args.len() == 3 && args[1] == "--conversation" {
                println!("{}", conversation::brief_json(&read_input(&args[2])?)?);
                return Ok(());
            }
            if args.len() != 2 {
                return Err("用法：stop-slop brief <本轮问题文件|->".into());
            }
            if args[1] == "--proactive" {
                println!("{}", chat::PROACTIVE);
                return Ok(());
            }
            println!("{}", chat::brief(&read_input(&args[1])?));
            Ok(())
        }
        "detect" => {
            let mut opts = args[1..].to_vec();
            let chat = opts.iter().any(|v| v == "--chat");
            opts.retain(|v| v != "--chat");
            let context = if let Some(i) = opts.iter().position(|a| a == "--context") {
                if !chat || i + 1 == opts.len() {
                    return Err("--context 需要 --chat 和上下文 JSON 文件或 -".into());
                }
                let src = opts.remove(i + 1);
                opts.remove(i);
                if src == "-" && opts.windows(2).any(|pair| pair == ["--history", "-"]) {
                    return Err("--context 和 --history 不能同时读 stdin".into());
                }
                let ctx = serde_json::from_str::<chat::Context>(&read_input(&src)?)
                    .map_err(|_| "请检查上下文 JSON 对象的字段名和字段类型")?;
                if ctx
                    .required_terms
                    .iter()
                    .any(|g| g.is_empty() || g.iter().any(|s| s.trim().is_empty()))
                {
                    return Err("required_terms 每组至少提供一种说法，不能留空".into());
                }
                ctx
            } else {
                chat::Context::default()
            };
            let history = if let Some(i) = opts.iter().position(|a| a == "--history") {
                if !chat || i + 1 == opts.len() {
                    return Err("--history 需要 --chat 和历史 JSON 文件或 -".into());
                }
                let src = opts.remove(i + 1);
                opts.remove(i);
                serde_json::from_str::<Vec<String>>(&read_input(&src)?)
                    .map_err(|_| "历史必须是从旧到新的字符串数组")?
            } else {
                Vec::new()
            };
            let o = parse(&opts)?;
            if chat && o.shots.is_some() {
                return Err("--chat 和 --shots 不能同时使用".into());
            }
            let r = if let Some(src) = &o.shots {
                if !o.pos.is_empty() {
                    return Err("--shots 和文件参数只能二选一".into());
                }
                let (doc, starts) = shots_doc(&read_input(src)?)?;
                let mut r = rules::detect(&[doc], o.max_hits.unwrap_or(usize::MAX));
                r.meta.mode = "spoken".into();
                for item in &mut r.items {
                    for h in &mut item.hits {
                        h.shot = shot_of(&starts, h.line);
                    }
                }
                r
            } else {
                let [target] = o.pos.as_slice() else {
                    return Err(
                        "用法：stop-slop detect <文件或目录> [--chat [--history history.json|-] [--context context.json|-]] [--json] [--max-hits N]"
                            .into(),
                    );
                };
                let docs = load(target)?;
                if docs.len() != 1
                    && (context.audience.is_some()
                        || !context.required_terms.is_empty()
                        || !context.previous.is_empty()
                        || !context.question.is_empty())
                {
                    return Err("带上下文时每次只检查一条回复".into());
                }
                rules::detect_context(&docs, o.max_hits.unwrap_or(5), chat, &history, &context)
            };
            if o.json {
                println!("{}", serde_json::to_string_pretty(&r).unwrap());
            } else {
                print!("{}", report::text(&r));
            }
            Ok(())
        }
        "hook" => hook::run(&args[1..]),
        "prefs" => {
            if !prefs::run(&args[1..])? {
                std::process::exit(1);
            }
            Ok(())
        }
        "candidates" => {
            let o = parse(&args[1..])?;
            let c = if let Some(src) = &o.shots {
                if !o.pos.is_empty() {
                    return Err("--shots 和文件参数只能二选一".into());
                }
                let (doc, starts) = shots_doc(&read_input(src)?)?;
                let mut c = candidates::extract(&doc);
                c.meta["mode"] = "spoken".into();
                for v in c
                    .rename
                    .iter_mut()
                    .chain(c.cohesion.iter_mut())
                    .chain(c.colon.iter_mut())
                    .chain(c.iso3.iter_mut())
                {
                    if let Some(line) = v["line"].as_u64() {
                        let line = line as usize;
                        v["shot"] = shot_of(&starts, line).into();
                        if v["type"] == "cohesion" {
                            // 接口在两个镜头之间：上一个镜头是接口行之前最近的那个
                            v["prev_shot"] = shot_of(&starts, line.saturating_sub(1)).into();
                        }
                    }
                }
                c
            } else {
                let [target] = o.pos.as_slice() else {
                    return Err("用法：stop-slop candidates <文件> [--out 路径]".into());
                };
                if !Path::new(target).is_file() {
                    return Err("candidates 只接受单个文件".into());
                }
                let docs = load(target)?;
                candidates::extract(&docs[0])
            };
            let s = serde_json::to_string_pretty(&c).unwrap();
            match o.out {
                Some(p) => {
                    std::fs::write(&p, s).map_err(|e| format!("写入 {p} 失败：{e}"))?;
                    eprintln!("候选 {} 条 → {p}", c.meta["n_candidates"]);
                }
                None => println!("{s}"),
            }
            Ok(())
        }
        "compare" => {
            let o = parse(&args[1..])?;
            let [a, b] = o.pos.as_slice() else {
                return Err("用法：stop-slop compare <改前> <改后> [--json] [--strict]".into());
            };
            let ra = rules::detect(&load(a)?, 0);
            let rb = rules::detect(&load(b)?, 0);
            let g = if Path::new(a).is_file() && Path::new(b).is_file() {
                let read = |p: &str| {
                    std::fs::read(p)
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .map_err(|e| format!("读取 {p} 失败：{e}"))
                };
                Some(guard::check(&read(a)?, &read(b)?))
            } else {
                None
            };
            if o.json {
                let v = serde_json::json!({"before": ra, "after": rb, "structure_guard": g});
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else {
                print!("{}", report::compare_md(&ra, &rb));
                if let Some(g) = &g {
                    print!("{}", guard::markdown(g));
                }
            }
            if o.strict && g.as_ref().is_some_and(|g| !g.passed) {
                return Err("结构保护检查未通过".into());
            }
            Ok(())
        }
        other => Err(format!("未知子命令：{other}\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::rules::count_in;

    fn hit(src: &str, id: &str) {
        assert!(count_in(src, id) > 0, "{id} 应命中：{src}");
    }
    fn miss(src: &str, id: &str) {
        assert_eq!(count_in(src, id), 0, "{id} 不应命中：{src}");
    }

    #[test]
    fn r1_degree() {
        hit("这其实是一种非常重要的能力。", "R1");
        miss("这相当于一次重启。", "R1");
        miss("特别是在晚上。", "R1");
        miss("其实在压缩的过程中丢了信息。", "R1");
        miss("局内若拿不到明确实发数量，只显示已有进度。", "R1");
        miss("这样能准确实现需求。", "R1");
        miss("这次调整的目的确定下来了。", "R1");
        hit("这确实是个问题。", "R1");
        hit("他的确很忙。", "R1");
        miss("收到的确认邮件里有链接。", "R1");
        hit("说明确实有问题。", "R1");
        hit("证明确实有效。", "R1");
        hit("这个项目的确很复杂。", "R1");
        hit("他的确保证按时完成。", "R1");
        hit("他的确认真。", "R1");
    }

    #[test]
    fn r2_binary() {
        hit("真正的壁垒不是技术，而是认知。", "R2");
        hit("看似简单，实则复杂。", "R2");
        miss("你是不是想太多了，而是要先睡一觉。", "R2");
        miss("这不是我的错。", "R2");
    }

    #[test]
    fn r4_slogan() {
        hit("这，就是坚持的力量。", "R4");
        hit("唯有坚持，方能成功。", "R4");
        miss("他坚持了三年。", "R4");
    }

    #[test]
    fn r8_opening_cliche() {
        hit("在当今数字化的时代，团队协作工具越来越多。", "R8a");
        hit("随着人工智能技术的不断发展，客服系统也在变化。", "R8a");
        hit("在科技日新月异的今天，学习方式也变了。", "R8a");
        hit("自古以来，人们就重视记录。", "R8a");
        hit("在新能源汽车蓬勃发展的浪潮中，电池厂商纷纷扩产。", "R8a");
        hit("21世纪是数据的世纪，企业都在建数据平台。", "R8a");
        hit("不可否认，这次改版有问题。", "R8a");
        miss("他在北京的今天下午开会。", "R8a");
        miss("随着用户增长，服务器扩了两台。", "R8a");
        miss("这个答案显而易见的错了。", "R8a");
        miss("当今最快的芯片是哪款？", "R8a");
    }

    #[test]
    fn r6_meta() {
        hit("值得注意的是，接口变了。", "R6a");
        miss("接口在 v2 改了路径。", "R6a");
        hit("首先，打开设置。", "R6b");
        miss("他首先想到的是钱。", "R6b");
        hit("研究表明睡眠很重要。", "R6c");
        miss("张三 2024 年的论文测了 200 人。", "R6c");
        hit("家人们，今天聊聊。", "R6d");
        miss("我和家人吃饭。", "R6d");
        hit("要继续用旧模式我给你们开一个，说一声。", "R4a");
        miss("他一声不吭。", "R4a");
        miss("切换前跟我说一声，我要停同步。", "R4a");
        miss("上正式服时说一声。", "R4a");
        miss("到货后，麻烦在群里说一声。", "R4a");
        hit("上线后说一声。其他有需要就说一声。", "R4a");
        hit("上线后随时找我。", "R4a");
        hit("本文将介绍接入流程。", "R3a");
        hit("我们将于近期升级接口。", "R7a");
        hit("我们深入探讨了这个问题。", "R6e");
        miss("我们讨论了这个问题。", "R6e");
    }

    #[test]
    fn r10_rating() {
        hit("最反直觉的是这里。还有最重要的是那里。", "R10a");
        hit("有意思的是，它没用上。", "R10b");
        miss("它没有用上这个函数。", "R10b");
    }

    #[test]
    fn r11_prompt_colon() {
        hit("一句话总结：这个方案成本太高。", "R11");
        miss("## 总结：下一步", "R11");
        miss("原因有两个：", "R11");
        hit("问题在于：没人维护。", "R11");
        miss("```\n总结：代码里的不算\n```", "R11");
        // 行尾冒号归慎改
        hit("原因有两个：", "X3");
    }

    #[test]
    fn r12_translationese() {
        hit("当用户打开页面时，系统会加载数据。", "R12a");
        miss("用户打开页面的时候，系统会加载数据。", "R12a");
        miss("这是应当做的事，他当时很忙时，没空。", "R12a");
        hit("对于早期团队来说，招人最难。", "R12b");
        miss("早期团队最难的事是招人。", "R12b");
        hit("然而，事情没那么简单。", "R12c");
        miss("事情然而没那么简单。", "R12c");
    }

    #[test]
    fn b_level() {
        hit("我们对系统进行优化。", "R3");
        miss("我们优化了系统。", "R3");
        hit("写作是一种思考，是一种表达，更是一种修行。", "R2b");
        hit(
            "这个能够帮助团队在不增加人力的情况下显著提升审核速度的工具很好。",
            "R12d",
        );
        miss("这个问题是从零到一阶段最容易被忽视的问题。", "R12d");
        hit("我们支持苹果、香蕉、橘子三种水果。", "R13a");
        miss("- 苹果、香蕉、橘子", "R13a");
        miss(
            "用原来的 eventId、wheelId、revision、requestId 重发。",
            "R13a",
        );
        miss("建议分别等待 3、6、12 秒重查。", "R13a");
        miss("3月2号、8号、18号和21号都有安排么", "R13a");
        miss("2月4日、3月8日、5月1日已订满。", "R13a");
        hit("核对计划、日期、预算。", "R13a");
        miss("客户端语言键 en、zh-CN、zh-TW、vi、ja。", "R13a");
        hit(
            "依次尝试完整标签、主语言、en、首个非空值、默认名称。",
            "R13a",
        );
    }

    #[test]
    fn r13_parallel_sentences() {
        // 同一副骨架，只换了填进去的词
        hit(
            "它降低了部署的成本，提升了团队的效率。它缩短了交付的周期，提升了客户的信心。",
            "R13b",
        );
        hit("如果你喜欢安静的环境，那么图书馆可能是更好的选择。如果你喜欢热闹的环境，那么咖啡馆可能是更好的选择。", "R13b");
        // 换行分开的两句也比
        hit(
            "红队现在用的是旧版本，新的那版还没发\n蓝队现在用的是旧版本，新的那版明天发",
            "R13b",
        );
        // 逗号数和长度碰巧一样
        miss(
            "后面都在这个群里说，别私聊，方便留记录。每做完一项回一句，带上时间，截图里别露出姓名",
            "R13b",
        );
        miss(
            "打印机我已经报修了，下午有人来。会议室的椅子还缺五把，得去仓库搬",
            "R13b",
        );
        // 编号清单各项并列是正常写法
        miss(
            "今天要处理：\n1. 打印机，彩印和复印要先停\n2. 会议室，有 5 把椅子的坐垫要换\n3. 食堂",
            "R13b",
        );
        miss(
            "分工：\n1. 红队负责前半段的路线，明天交\n2. 蓝队负责后半段的路线，明天交",
            "R13b",
        );
        hit("红队负责前半段的路线，今天要交。蓝队负责后半段的路线，今天要交。白队负责中间段的路线，今天要交。", "R13c");
        let doc = crate::Doc::parse(
            "t.md",
            "先说别的事\n红队负责前半段的路线，明天交\n蓝队负责后半段的路线，明天交",
        );
        let r = crate::rules::detect(&[doc], 5);
        let item = r.items.iter().find(|i| i.id == "R13b").unwrap();
        assert_eq!(item.hits[0].line, 2);
    }

    #[test]
    fn f_and_x() {
        hit("答案其实很简单——专注。", "F1");
        hit("# 一、背景", "X1");
        hit("这意味着成本会上升。", "X2");
        hit("你为什么这么做？", "X4");
        hit("它像一位不知疲倦的导师。", "H1");
    }

    #[test]
    fn quotes_tables_code_skipped() {
        miss("> 不是技术，而是认知。", "R2");
        miss("| 不是技术，而是认知 |", "R2");
        miss("`不是技术，而是认知`", "R2");
    }

    #[test]
    fn shots_map_hits_to_shot_ids() {
        let src = r##"[{"id":"hook","text":"你看这辆车。"},{"id":"empty","text":"  "},{"id":"rule","text":"# 这不是技术，\n而是认知。"}]"##;
        let (doc, starts) = crate::shots_doc(src).unwrap();
        let r = crate::rules::detect(&[doc], usize::MAX);
        let item = r.items.iter().find(|i| i.id == "R2").unwrap();
        assert_eq!(item.count, 1);
        assert_eq!(
            crate::shot_of(&starts, item.hits[0].line).as_deref(),
            Some("rule")
        );
        assert_eq!(starts.len(), 2);
        assert!(crate::shots_doc("{}").is_err());
    }

    #[test]
    fn shot_of_handles_boundaries() {
        let starts = vec![(1, "a".to_string()), (3, "b".to_string())];
        assert_eq!(crate::shot_of(&starts, 0), None);
        assert_eq!(crate::shot_of(&starts, 2).as_deref(), Some("a"));
        assert_eq!(crate::shot_of(&starts, 3).as_deref(), Some("b"));
    }
}
