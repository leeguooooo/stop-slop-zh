//! 文本报告与前后对比表。

use crate::rules::{Item, Level, Report};
use std::fmt::Write;

const LEVELS: [Level; 6] = [Level::A, Level::B, Level::F, Level::C, Level::X, Level::H];

fn refs(i: &Item) -> String {
    match (&i.human_ref, &i.ai_ref) {
        (Some(h), Some(a)) => format!("（人类≈{h}，AI≈{a}/{}）", i.unit),
        (Some(h), None) => format!("（人类≈{h}/{}）", i.unit),
        (None, Some(a)) => format!("（AI≈{a}/{}）", i.unit),
        _ => String::new(),
    }
}

pub fn text(r: &Report) -> String {
    let mut o = String::new();
    let m = &r.meta;
    let _ = writeln!(o, "stop-slop {} 检测报告（只检测，不改写）", r.version);
    let _ = writeln!(
        o,
        "样本：{} 个文件 / 汉字 {} / 正文段 {} / 句 {} / 小标题 {}",
        m.files, m.han, m.paragraphs, m.sentences, m.headings
    );
    if m.small_sample {
        let _ = writeln!(o, "⚠ 汉字少于 300，密度数字波动大，只看具体命中");
    }
    let _ = writeln!(
        o,
        "说明：命中是候选，逐条复核后再改。人类 / AI 参考值出自 lieflat-less-ai-tone 公开实测，只用来排序，不能据此判定作者是 AI。"
    );

    let mut quiet: Vec<String> = Vec::new();
    let mut unchecked: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut unused: Vec<&str> = Vec::new();
    for lv in LEVELS {
        if lv == Level::C {
            let s = &r.structure;
            let _ = writeln!(o, "\n[C] {}", lv.title());
            let f = |x: Option<f64>| x.map_or("—".to_string(), |v| v.to_string());
            let _ = writeln!(
                o,
                "  句长 CV {}（人类中位 0.54 / AI 0.46）· 节长 CV {}（人类 0.83 / AI 0.31）· 小标题 {}/千字（人类 0.32 / AI 1.26）· 标题句式整齐度 {}",
                f(s.sentence_cv),
                f(s.section_cv),
                s.headings_per_k,
                f(s.heading_pattern_ratio)
            );
            for n in &s.notes {
                let _ = writeln!(o, "  ⚠ {n}");
            }
            continue;
        }
        let items: Vec<&Item> = r.items.iter().filter(|i| i.level == lv).collect();
        let shown: Vec<&&Item> = items.iter().filter(|i| i.count > 0).collect();
        for i in items.iter().filter(|i| i.count == 0) {
            if let Some(what) = &i.unchecked {
                match unchecked.iter_mut().find(|(w, _)| w == what) {
                    Some((_, names)) => names.push(&i.name),
                    None => unchecked.push((what, vec![&i.name])),
                }
            } else if i.not_applicable {
                unused.push(&i.name);
            } else {
                quiet.push(i.name.clone());
            }
        }
        if shown.is_empty() {
            continue;
        }
        let _ = writeln!(o, "\n[{:?}] {}", lv, lv.title());
        for i in shown {
            let rule = if i.rule.chars().all(|c| c.is_ascii_digit()) {
                format!("规则 {}", i.rule)
            } else {
                i.rule.clone()
            };
            let mark = if i.flagged {
                ""
            } else {
                "（未到提示线）"
            };
            let _ = writeln!(
                o,
                "  {} {}：{} 处，{}/{}{}{}",
                rule,
                i.name,
                i.count,
                i.density,
                i.unit,
                refs(i),
                if matches!(lv, Level::X | Level::H) {
                    ""
                } else {
                    mark
                }
            );
            let _ = writeln!(o, "    改法：{}", i.advice);
            if let Some(e) = &i.evidence {
                let _ = writeln!(o, "    依据：{e}");
            }
            if let Some([h, a]) = i.hc3 {
                if i.flagged && h >= 5.0 {
                    let _ = writeln!(
                        o,
                        "    误报参考：HC3 人类回答里 {h:.1}% 的篇目也到了这条线（GPT-3.5 {a:.1}%），命中不代表是 AI 写的"
                    );
                }
            }
            for h in &i.hits {
                if h.whole {
                    let _ = writeln!(o, "    · {}（整条）  {}", h.file, h.excerpt);
                } else {
                    let _ = writeln!(o, "    · {}:{}  {}", h.file, h.line, h.excerpt);
                }
            }
            if i.count > i.hits.len() {
                let _ = writeln!(
                    o,
                    "    …… 另 {} 处（--max-hits 调整）",
                    i.count - i.hits.len()
                );
            }
        }
    }
    if !unchecked.is_empty() {
        let _ = writeln!(o, "\n没检查（缺上下文，不代表没问题）：");
        for (what, names) in &unchecked {
            let _ = writeln!(o, "  缺 {what}：{}", names.join("；"));
        }
    }
    if !unused.is_empty() {
        let _ = writeln!(
            o,
            "\n不适用（和指定的 audience 不符）：{}",
            unused.join("、")
        );
    }
    if !quiet.is_empty() {
        let _ = writeln!(o, "\n无命中：{}", quiet.join("、"));
    }
    let _ = writeln!(
        o,
        "\n处理顺序：先 A 后 B，F 逐处看；C 只报告；X 不要改；H 交给人。"
    );
    o
}

fn arrow(a: f64, b: f64) -> &'static str {
    if (a - b).abs() < 1e-9 {
        "="
    } else if b < a {
        "↓"
    } else {
        "↑"
    }
}

pub fn compare_md(before: &Report, after: &Report) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "| 指标 | 改前 | 改后 | 人类参考 | 变化 |");
    let _ = writeln!(o, "|---|---|---|---|---|");
    for b in &before.items {
        let a = after.items.iter().find(|x| x.id == b.id);
        let Some(a) = a else { continue };
        if b.count == 0 && a.count == 0 {
            continue;
        }
        let href = b
            .human_ref
            .as_ref()
            .map_or("—".to_string(), |h| format!("{h}/{}", b.unit));
        let _ = writeln!(
            o,
            "| [{:?}] {} | {} 处（{}/{}） | {} 处（{}/{}） | {} | {} |",
            b.level,
            b.name,
            b.count,
            b.density,
            b.unit,
            a.count,
            a.density,
            a.unit,
            href,
            arrow(b.count as f64, a.count as f64)
        );
    }
    let sb = &before.structure;
    let sa = &after.structure;
    let rows: [(&str, Option<f64>, Option<f64>, &str); 4] = [
        ("[C] 句长 CV", sb.sentence_cv, sa.sentence_cv, "0.54"),
        ("[C] 节长 CV", sb.section_cv, sa.section_cv, "0.83"),
        (
            "[C] 小标题/千字",
            Some(sb.headings_per_k),
            Some(sa.headings_per_k),
            "0.32",
        ),
        (
            "[C] 标题句式整齐度",
            sb.heading_pattern_ratio,
            sa.heading_pattern_ratio,
            "—",
        ),
    ];
    for (n, x, y, h) in rows {
        let f = |v: Option<f64>| v.map_or("—".to_string(), |v| v.to_string());
        let ar = match (x, y) {
            (Some(x), Some(y)) => arrow(x, y),
            _ => "—",
        };
        let _ = writeln!(o, "| {n} | {} | {} | {h} | {ar} |", f(x), f(y));
    }
    let _ = writeln!(
        o,
        "\n改前汉字 {}，改后汉字 {}。A / B 级看是否清零或有逐处保留理由；结构类指标（句长 CV 等）只看有没有大幅摆动，不追求推到参考值，机械制造长短句比不改更糟。X 级数字变化说明误改了不该改的写法。",
        before.meta.han, after.meta.han
    );
    o
}

#[cfg(test)]
mod tests {
    use crate::chat::Context;
    use crate::rules::{detect_context, Level};
    use crate::text::Doc;

    fn run(draft: &str, chat: bool, ctx: &Context) -> crate::rules::Report {
        detect_context(&[Doc::parse("m", draft)], 5, chat, &[], ctx)
    }
    fn after<'a>(text: &'a str, head: &str) -> &'a str {
        text.lines()
            .find(|l| l.trim_start().starts_with(head))
            .unwrap_or("")
    }

    #[test]
    fn unchecked_rules_are_not_reported_clean() {
        let name = "比群里的人长出几倍";
        let r = run("行 我看下", true, &Context::default());
        let out = super::text(&r);
        assert!(after(&out, "缺 others（至少 5 条，现在 0 条）").contains(name));
        let clean = after(&out, "无命中");
        for i in r.items.iter().filter(|i| i.unchecked.is_some()) {
            assert!(!clean.contains(&i.name), "{}", i.id);
        }
        let json = serde_json::to_value(&r).unwrap();
        let of = |id: &str| {
            json["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["id"] == id)
                .unwrap()
                .clone()
        };
        assert!(of("IM9")["unchecked"].is_string());
        assert!(of("IM8").get("unchecked").is_none());

        let ctx = Context {
            others: vec!["好的".into(); 5],
            ..Context::default()
        };
        let out = super::text(&run("行 我看下", true, &ctx));
        assert!(after(&out, "无命中").contains(name));
        assert!(!out.contains("缺 others"));
        // 有命中就照常报，不列进没检查
        let long = run(&"字".repeat(61), true, &ctx);
        assert!(long
            .items
            .iter()
            .any(|i| i.id == "IM9" && i.flagged && i.unchecked.is_none()));

        // 文章模式没有这一栏
        let out = super::text(&run("行 我看下", false, &Context::default()));
        assert!(!out.contains("没检查"));
    }

    #[test]
    fn point_lines_never_block() {
        let draft = "主要是先弄清楚读者是谁，再决定这句话要不要说\n模型默认会把知道的都讲一遍，所以看着像在上课\n词表只能挡住一部分套话，挡不住整段的节奏\n真正有用的是拿自己以前写的东西当参照\n每次改完都要跟原稿对一遍，免得把意思改没了\n语气词加得再多也没用，结构不变还是那个味道\n检测工具只负责提醒，最后改不改还是人来定\n用的时间长了，偏好记得越细，出来的东西就越像本人";
        let r = run(draft, true, &Context::default());
        let i = r.items.iter().find(|i| i.id == "IM30").unwrap();
        assert_eq!((i.count, i.flagged, i.level), (1, false, Level::H));
        let r = run(draft, false, &Context::default());
        assert!(r.items.iter().all(|i| i.id != "IM30"));
    }
}
