//! 检测规则与度量。
//!
//! 规则编号对应 stop-slop-zh 的 SKILL.md。人类 / AI 参考值出自
//! lieflat-less-ai-tone 公开的 629 篇对照 + 270 对同题同事实配对实测
//! （https://github.com/larashero3-dotcom/lieflat-less-ai-tone，RESEARCH.md），
//! 本程序是独立实现，正则与结构均为本项目自写。参考值是外部语料的中位 / 均值，
//! 只用来排序和提示，不能据此判断一篇文章是不是 AI 写的。

use crate::text::{clip, han_count, split_sentences, Doc, LineKind};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Level {
    A,
    B,
    C,
    F,
    X,
    H,
}

impl Level {
    pub fn title(self) -> &'static str {
        match self {
            Level::A => "机械改候选（固定字面，复核后可直接改）",
            Level::B => "建议改候选（要重组句子，逐条复核）",
            Level::C => "只报告（整篇分布，不逐句改）",
            Level::F => "标点指纹（分模型特征，不据此推断作者或模型）",
            Level::X => "慎改（外部实测人类用得一样多或更多，只计数，不要改）",
            Level::H => "人审（只列不评，默认保留）",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// 正文行 + 列表行
    Text,
    /// 正文行的行首
    ProseStart,
    /// 标题行
    Heading,
}

type Filter = fn(line: &str, start: usize, end: usize) -> bool;

struct LineRule {
    id: &'static str,
    level: Level,
    rule: &'static str,
    name: &'static str,
    pattern: &'static str,
    scope: Scope,
    filter: Option<Filter>,
    human: Option<&'static str>,
    ai: Option<&'static str>,
    advice: &'static str,
    evidence: Option<&'static str>,
}

#[cfg(test)]
#[test]
fn chat_intro_only() {
    let flags = |s: &str, chat| {
        detect_mode(&[Doc::parse("msg", s)], 1, chat)
            .items
            .iter()
            .any(|i| i.id == "IM1" && i.flagged)
    };
    assert!(flags("Alex，两条都定了：\n\n1. 明早发", true));
    assert!(flags("先说结论：明天发", true));
    assert!(!flags("Alex，两条都定了：", false));
    assert!(!flags("小陈，今晚你值班么", true));
    assert!(!flags("两条都定了吗？", true));
    assert!(!flags("好\n\n结论如下：", true));
}

#[cfg(test)]
#[test]
fn chat_context() {
    let flags = |msg: &str, history: &[String]| {
        detect_history(&[Doc::parse("draft", msg)], 1, true, history)
            .items
            .into_iter()
            .filter(|i| i.flagged)
            .map(|i| i.id)
            .collect::<Vec<_>>()
    };
    let draft = "发完我在这条下面回你";
    let mut prior = vec![
        "我在那条需求下面回你".to_string(),
        "部署完再告诉你".to_string(),
    ];
    assert!(!flags(draft, &prior[..1]).iter().any(|id| id == "IM3"));
    assert!(flags(draft, &prior).iter().any(|id| id == "IM3"));
    assert!(flags("已经修好了", &prior).is_empty());
    assert!(flags("时间回在这条下面", &prior)
        .iter()
        .any(|id| id == "IM3"));
    assert!(flags(
        draft,
        &["测试时间回在这条下面".into(), "结果也在那条下面回".into()]
    )
    .iter()
    .any(|id| id == "IM3"));
    let diagnostic = "查了日志，job_id 12345678 的 retry_count 是 2。";
    assert!(!flags(diagnostic, &[]).iter().any(|id| id == "IM5"));
    assert!(flags(
        &format!("{}{}", diagnostic, "文件还在处理。".repeat(25)),
        &[]
    )
    .iter()
    .any(|id| id == "IM5"));
    prior.extend(vec!["好".into(); 9]);
    assert!(!flags(draft, &prior).iter().any(|id| id == "IM3"));
    assert!(flags("交给做导出的那条线了", &[])
        .iter()
        .any(|id| id == "IM4"));
    assert!(flags("看了代码，按问题回：", &[])
        .iter()
        .any(|id| id == "IM4"));
    assert!(flags("已部署，批量还没测", &[]).is_empty());
    assert!(flags(
        &format!(
            "上 test 了，14:20 部署完，实测了。{}",
            "导出正常".repeat(21)
        ),
        &[]
    )
    .iter()
    .any(|id| id == "IM5"));
}

#[cfg(test)]
#[test]
fn chat_lecture_reply() {
    let flags = |s: &str, chat| {
        detect_mode(&[Doc::parse("msg", s)], 5, chat)
            .items
            .iter()
            .any(|i| i.id == "IM2" && i.flagged)
    };
    let draft = "是这么设计的，到终点那一手掷出对子，走完照样自己再掷一次。只有一种不再掷：这一手是他第三枚棋子到家，他已经走完了，就按顺序轮到下一个人。另外这一手里被定身、或被别人的陷阱拦住，对子也作废。客户端只看 turn 里有没有 reroll_reason 就行。";
    assert!(flags(draft, true));
    assert!(!flags(draft, false));
    assert!(!flags("到终点也一样 走完还是自己掷", true));
    assert!(!flags("预览能用了，批量导出还没测，先别开给全员", true));
    // 短消息里顺口带的「另外」「就行」不报
    assert!(!flags("明天十点来就行，另外带下电脑", true));
    // 对方要的操作步骤：没有例外和补充的讲解骨架
    assert!(!flags(
        "1. 先在后台把 a0 切到测试代理\n2. 打开配置页点导出，等文件下载完\n3. 把导出的文件拖到群里，我这边核对完就去切正式环境",
        true
    ));
    // 只有两类标记
    assert!(!flags(
        "这个按钮现在只有管理员能点，普通账号看得到但是灰的。另外导出那边也改过了，跟按钮没关系，你们照旧测导入和预览这两块，有问题直接在群里说",
        true
    ));
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub file: String,
    pub line: usize,
    pub excerpt: String,
    /// 说的是整条消息，不是某一行
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// 口播模式（--shots）下命中所在的镜头 id
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub level: Level,
    pub rule: String,
    pub name: String,
    pub count: usize,
    pub density: f64,
    /// "千字" 或 "百段"
    pub unit: String,
    pub human_ref: Option<String>,
    pub ai_ref: Option<String>,
    pub advice: String,
    pub evidence: Option<String>,
    /// HC3-Chinese 里单篇达到提示线的比例（%）：[人类, GPT-3.5]。命中 ≠ AI 写的，看人类那一栏
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hc3: Option<[f64; 2]>,
    /// 是否达到提示线
    pub flagged: bool,
    /// 没检查：缺哪个参数。count 为 0 不代表没问题
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchecked: Option<String>,
    /// 指定的 audience 用不上这条规则
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub not_applicable: bool,
    pub hits: Vec<Hit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Structure {
    pub sentence_cv: Option<f64>,
    pub section_cv: Option<f64>,
    pub headings_per_k: f64,
    pub heading_pattern_ratio: Option<f64>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Meta {
    /// "text"（文章）或 "spoken"（--shots 口播）
    pub mode: String,
    pub files: usize,
    pub han: usize,
    pub paragraphs: usize,
    pub headings: usize,
    pub sentences: usize,
    pub small_sample: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub version: String,
    pub meta: Meta,
    pub items: Vec<Item>,
    pub structure: Structure,
}

// ---------------- 过滤器（Rust regex 无环视，命中后用代码复核） ----------------

fn prev_char(line: &str, start: usize) -> Option<char> {
    line[..start].chars().next_back()
}

fn next_char(line: &str, end: usize) -> Option<char> {
    line[end..].chars().next()
}

/// 规则 1：排除「相当于」「特别是」「实在的」这类非程度用法
fn courtesy(line: &str, start: usize, end: usize) -> bool {
    if &line[start..end] != "说一声" {
        return true;
    }
    // Only the adjoining clause can turn this particular match into a handoff.
    let notice = Regex::new(r"(?:切换|上线|上架|发布|部署|合并|回滚|停机|发版|送印|发货|到货|开会|出发|交付|审批通过|到达|上(?:正式|测试|预发)(?:服|环境)|改完|测完|跑完|发完|到了)(?:以?[前后]|之[前后]|的?时候|时|了|完[了后]?)?[，, ]*(?:请|记得|麻烦|再|先|也|跟我|给我|在群里|和我|跟大家|跟我们|提醒我|一下|到时|到时候|\s)*$").unwrap();
    !notice.is_match(&line[..start])
}

fn f_degree(line: &str, start: usize, end: usize) -> bool {
    let w = &line[start..end];
    let n = next_char(line, end);
    let p = prev_char(line, start);
    !(matches!(
        (w, n),
        ("相当", Some('于')) | ("特别", Some('是')) | ("实在", Some('的'))
    ) || (w == "实在" && p == Some('其'))
        // 跨词误切：「明确实发」「准确实现」是「明确 / 准确」+「实…」，「目的确定」「收到的确认」是「…的」+「确…」
        || (w == "确实" && cross_queshi(line, start, end))
        || (w == "的确" && cross_dique(line, start, end)))
}

/// 「明确实发」「准确实现」：前一字和「确」成词，后一字和「实」成词；「说明确实」「表明确实」里的「明」属于前一个词，照报
fn cross_queshi(line: &str, start: usize, end: usize) -> bool {
    let mut before = line[..start].chars().rev();
    let p = before.next();
    let pp = before.next();
    let n = next_char(line, end);
    p.is_some_and(|c| "明准正精".contains(c))
        && !(p == Some('明') && pp.is_some_and(|c| "说表证声查讲注标指阐写言".contains(c)))
        && n.is_some_and(|c| "发现际施行时物数验践质用效".contains(c))
}

/// 「目的确定」「收到的确认邮件」：「的」属于前一个词或作助词，「确」和后一字成词；「项目的确很复杂」「他的确保证」照报
fn cross_dique(line: &str, start: usize, end: usize) -> bool {
    let p = prev_char(line, start);
    let mut after = line[end..].chars();
    let n = after.next();
    let nn = after.next();
    (p == Some('目') && n.is_some_and(|c| "定立切".contains(c)))
        || (n == Some('认') && nn != Some('真'))
}

/// 规则 13 顿号罗列：中间各项过半是字段名、语言码、数字这类不含汉字的标识，
/// 是在列清单（「eventId、wheelId、revision」「等 3、6、12 秒」），不是行文排比
pub(crate) fn enum_of_identifiers(clause: &str) -> bool {
    let items: Vec<&str> = clause.split('、').collect();
    if items.len() < 3 {
        return false;
    }
    let mid = &items[1..items.len() - 1];
    // Date lists are data even when each day has a Chinese suffix.
    static DATE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let date = DATE
        .get_or_init(|| Regex::new(r"^(?:[0-9]{4}年)?(?:[0-9]{1,2}月)?[0-9]{1,2}[日号]$").unwrap());
    let plain = mid
        .iter()
        .filter(|s| han_count(s) == 0 || date.is_match(s.trim()))
        .count();
    plain * 2 > mid.len()
}

/// 规则 2：排除「是不是…」
fn f_not_shibushi(line: &str, start: usize, _end: usize) -> bool {
    prev_char(line, start) != Some('是')
}

/// 规则 11：冒号后还有内容才算提示语冒号；冒号在行尾的是「引列表」，归 X 级
fn f_colon_has_body(line: &str, _start: usize, end: usize) -> bool {
    !line[end..].trim().is_empty()
}

/// 规则 12「当…时，」：排除应当 / 相当 / 当然 / 当前 等词内的「当」
fn f_dang(line: &str, start: usize, _end: usize) -> bool {
    if let Some(p) = prev_char(line, start) {
        if "应相适恰正充担妥理承典便".contains(p) {
            return false;
        }
    }
    let after = &line[start + '当'.len_utf8()..];
    match after.chars().next() {
        Some(c) => !"然前时地下作成初中即场年天日事选做面代局红家真机务".contains(c),
        None => false,
    }
}

/// 对（X）而言：排除「对」作形容词 / 动词的常见误报（对的、对不起、对比）
fn f_topic_shell(line: &str, start: usize, _end: usize) -> bool {
    let after = &line[start..];
    !(after.starts_with("对比") || after.starts_with("对不") || after.starts_with("对的"))
}

/// 过长前置定语：中间段含「是」的多半是判断句（这个问题是……的问题），不是定语
fn f_long_attr(line: &str, start: usize, end: usize) -> bool {
    let m = &line[start..end];
    let body: String = m.chars().skip(2).collect();
    !body.contains('是') && han_count(m) >= 15
}

// ---------------- 规则表 ----------------

fn line_rules() -> Vec<LineRule> {
    vec![
        LineRule {
            id: "R1",
            level: Level::A,
            rule: "1",
            name: "程度副词 / 虚词",
            pattern: r"非常|十分|极其|相当|特别|格外|真的|确实|的确|实在|一定程度上|在某种意义上|本质上|客观来讲|坦白说",
            scope: Scope::Text,
            filter: Some(f_degree),
            human: None,
            ai: None,
            advice: "删掉后意思不变就删；每千字超过 3 个才算问题",
            evidence: None,
        },
        LineRule {
            id: "R2",
            level: Level::A,
            rule: "2",
            name: "二元对立 / 翻案腔",
            pattern: r"(?:不是|并非|不在于|与其说)[^，。！？；\n]{0,20}[，,]?\s*(?:而是|而在于|不如说)|看似[^。！？；\n]{1,20}实则|你以为[^。！？；\n]{1,30}其实|表面上?[^。！？；\n]{1,20}实际上",
            scope: Scope::Text,
            filter: Some(f_not_shibushi),
            human: Some("0.22"),
            ai: Some("0.73"),
            advice: "直接说 Y 是什么，删掉否定 X 的铺垫；一篇超过 2 处必拆",
            evidence: Some("两轮实测同向，配对复测 δ+0.88（GPT）/ +0.72（Opus），最强信号之一"),
        },
        LineRule {
            id: "R4",
            level: Level::A,
            rule: "4",
            name: "金句收尾 / 抒情升华",
            pattern: r"这，就是|这就是[^，。！？；\n]{1,12}的力量|唯有[^。！？；\n]{1,20}方能|让我们一起|弥足珍贵|在这个[^，。！？；\n]{1,12}的时代",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删掉升华句，段落讲完事就结束",
            evidence: None,
        },
        LineRule {
            id: "R6a",
            level: Level::A,
            rule: "6",
            name: "元评论 / 强调虚壳 / AI 口头禅",
            pattern: r"让我们来|接下来我将|在本文中|下面我们来看|值得注意的是|值得一提的是|不得不说|毫无疑问|不容忽视|我们必须认识到|我必须诚实地说|这个问题是真实存在的",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删掉预告和虚壳，直接讲事",
            evidence: None,
        },
        LineRule {
            id: "R6b",
            level: Level::A,
            rule: "6",
            name: "八股连接词",
            pattern: r"首先[，,]|其次[，,]|再者[，,]|综上所述|总而言之|由此可见|总的来说|概括而言",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删或换；分点时每点开篇句写得不一样",
            evidence: Some("外部配对复测未测出人机差异，按可读性处理，不当作 AI 证据"),
        },
        LineRule {
            id: "R6c",
            level: Level::A,
            rule: "6",
            name: "无名归因",
            pattern: r"专家(?:认为|指出|表示)|研究(?:表明|显示)|数据显示|业内普遍认为|有人说|众所周知",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "补实名来源（人 / 机构 / 文献），补不出就删",
            evidence: None,
        },
        LineRule {
            id: "R8a",
            level: Level::A,
            rule: "8",
            name: "开场套话（宏大背景开头）",
            pattern: r"在当今[^，。！？；\n]{0,15}[，,]|随着[^，。！？；\n]{1,20}的?(?:不断|快速|飞速|迅猛|日益|持续)?发展[，,]|在[^，。！？；\n]{1,12}日新月异的今天|在[^，。！？；\n]{2,15}的今天[，,]|自古以来|自人类文明诞生(?:之初|以来)|在[^，。！？；\n]{1,15}的浪潮(?:中|下)[，,]|[0-9二十一]{2,4}\s*世纪是[^，。！？；\n]{1,10}的世纪|不可否认[，,]|显而易见[，,]",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删掉背景铺垫，第一句直接写结论或具体场景",
            evidence: None,
        },
        LineRule {
            id: "R6d",
            level: Level::A,
            rule: "6",
            name: "假亲切",
            pattern: r"朋友们|家人们|宝子们|亲爱的读者",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删",
            evidence: None,
        },
        LineRule {
            id: "R6e",
            level: Level::A,
            rule: "6",
            name: "英译洋腔词",
            pattern: r"深入研究|深入探讨|见证了|格局|错综复杂|充满活力|无缝|至关重要",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "换回普通中文（delve / testament / landscape 的直译）",
            evidence: None,
        },
        LineRule {
            id: "R3a",
            level: Level::A,
            rule: "第三节",
            name: "文档自我描述",
            pattern: r"本文将|这篇文档是|看不懂就回来查|两点要知道|^读者[：:]",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "结论文档只放结论，删掉描述文档自己的话（第三节）",
            evidence: None,
        },
        LineRule {
            id: "R4a",
            level: Level::A,
            rule: "第四节",
            name: "回复类客套",
            pattern: r"说一声|随时找我|有需要(?:随时)?联系我|希望对你有(?:所)?帮助|有问题欢迎继续提|感谢理解",
            scope: Scope::Text,
            filter: Some(courtesy),
            human: None,
            ai: None,
            advice: "删掉邀约和客套，直接写这件事需要什么（第四节）",
            evidence: None,
        },
        LineRule {
            id: "R7a",
            level: Level::B,
            rule: "7",
            name: "时间状态含糊词",
            pattern: r"近期|逐步|有望|不久的将来",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "写清哪天、哪个版本、什么条件下",
            evidence: None,
        },
        LineRule {
            id: "R10a",
            level: Level::A,
            rule: "10",
            name: "评级悬念「最 XX 的是」",
            pattern: r"最\p{Han}{1,6}?的是",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "全文最多留 1 个给真正最重的点，其余砍前缀、让事实开句",
            evidence: None,
        },
        LineRule {
            id: "R10b",
            level: Level::A,
            rule: "10",
            name: "评级悬念词",
            pattern: r"有意思的是|更微妙的是|反直觉|出乎意料|令人惊讶|耐人寻味的是",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "删评级词，惊讶交给事实本身",
            evidence: None,
        },
        LineRule {
            id: "R11",
            level: Level::A,
            rule: "11",
            name: "提示语冒号",
            pattern: r"(?:一句话(?:总结|说|概括)|总结|小结|核心(?:是|在于)?|关键(?:是|在于)?|重点是|问题(?:是|在于)|原因(?:如下|有|在于)|答案是|本质(?:是|上)|我的(?:观点|判断|结论)|换句话说|也就是说)[：:]",
            scope: Scope::Text,
            filter: Some(f_colon_has_body),
            human: Some("0.08"),
            ai: Some("0.29"),
            advice: "提示语不带信息就删掉直接写；前半句承接上文时只把冒号换成句号或逗号",
            evidence: Some("两轮同向，语义层「结论提示冒号」AI 约 2.1 倍"),
        },
        LineRule {
            id: "R12a",
            level: Level::A,
            rule: "12",
            name: "翻译腔「当……时，」",
            pattern: r"当[^，。！？；\n]{2,20}时，",
            scope: Scope::Text,
            filter: Some(f_dang),
            human: None,
            ai: Some("0.26"),
            advice: "删「当」和「时」；确实要标时点的不改",
            evidence: Some("第一轮 18 种翻译腔里筛出的 4 种之一"),
        },
        LineRule {
            id: "R12b",
            level: Level::A,
            rule: "12",
            name: "翻译腔：前置话题壳",
            pattern: r"对于[^，。！？；\n]{1,15}来说|对[^，。！？；\n]{1,12}而言|就[^，。！？；\n]{1,12}而言",
            scope: Scope::Text,
            filter: Some(f_topic_shell),
            human: None,
            ai: Some("0.22"),
            advice: "后句本来就以它为主语时删壳子，对象直接作主语",
            evidence: Some("第一轮 18 种翻译腔里筛出的 4 种之一"),
        },
        LineRule {
            id: "R12c",
            level: Level::A,
            rule: "12",
            name: "翻译腔：段首连接词当路标",
            pattern: r"^\s*(?:然而|因此|此外|与此同时|换言之|总而言之)[，,]",
            scope: Scope::ProseStart,
            filter: None,
            human: None,
            ai: Some("0.18"),
            advice: "移到主语后，或换「不过」「其实」；论证确实需要路标的不改",
            evidence: Some("第一轮 18 种翻译腔里筛出的 4 种之一"),
        },
        LineRule {
            id: "R3",
            level: Level::B,
            rule: "3",
            name: "名词化（动词 + 抽象名词）",
            pattern: r"(?:进行了?(?:优化|改进|分析|讨论|研究|处理|调整|评估|总结|整合|沟通|改善)|(?:做出|作出)了?(?:选择|决定|贡献|努力|调整|改变|回应)|实现了?(?:增长|突破|提升|转型|飞跃)|采取了?(?:措施|行动)|加以(?:改进|优化|分析|处理|利用|区分)|给予了?(?:支持|关注|帮助|指导|肯定)|提供(?:支持|保障|帮助|指导))",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "能用本动词就用本动词：进行优化→优化，做出选择→选",
            evidence: Some("外部实测人机差异不显著（人类反而略多），按可读性处理，不当作 AI 证据"),
        },
        LineRule {
            id: "R2b",
            level: Level::B,
            rule: "2",
            name: "三件套排比",
            pattern: r"是[^，。！？；\n]{1,20}，(?:也)?是[^，。！？；\n]{1,20}，(?:更|还|也)是|既[^，。！？；\n]{1,15}又[^，。！？；\n]{1,15}还",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "留一句最有力的；三句意思真不同就换不同句式说",
            evidence: None,
        },
        LineRule {
            id: "R12d",
            level: Level::B,
            rule: "12",
            name: "翻译腔：过长前置定语",
            pattern: r"(?:一个|一种|一套|这种|这个)[^，。、；：！？\s]{15,40}的\p{Han}{2,5}",
            scope: Scope::Text,
            filter: Some(f_long_attr),
            human: None,
            ai: Some("0.42"),
            advice: "拆成两个分句，把中心名词提前",
            evidence: Some("配对复测前置定语长 δ+0.48（GPT）/ +0.54（Opus）"),
        },
        LineRule {
            id: "X1",
            level: Level::X,
            rule: "慎改",
            name: "序数词小标题",
            pattern: r"^\s{0,3}#{1,6}\s*(?:[一二三四五六七八九十]+[、.．]|\d+[.、．]\s*\S)",
            scope: Scope::Heading,
            filter: None,
            human: None,
            ai: None,
            advice: "不要改",
            evidence: Some("配对复测反转：人类 8.6% vs AI 4.9%"),
        },
        LineRule {
            id: "X2",
            level: Level::X,
            rule: "慎改",
            name: "「这意味着 / 这表明」复述",
            pattern: r"这意味着|这表明|这说明",
            scope: Scope::Text,
            filter: None,
            human: Some("0.027"),
            ai: Some("0.016"),
            advice: "不要改",
            evidence: Some("配对复测人类更多，三项口径全反向"),
        },
        LineRule {
            id: "X3",
            level: Level::X,
            rule: "慎改",
            name: "冒号引列表（冒号在行尾）",
            pattern: r"[：:]\s*$",
            scope: Scope::Text,
            filter: None,
            human: None,
            ai: None,
            advice: "不要改",
            evidence: Some("配对复测人类高一个量级，目录式长文的正常写法"),
        },
        LineRule {
            id: "H1",
            level: Level::H,
            rule: "人审",
            name: "拟人化喻体",
            pattern: r"(?:像|如同|好比|犹如|宛如)[^，。！？；\n]{0,6}一(?:位|名|个)[^，。！？；\n]{0,12}(?:导师|助手|管家|审查员|伙伴|灯塔|秘书|顾问|向导|守门人|教练|军师|舵手)",
            scope: Scope::Text,
            filter: None,
            human: Some("0.002"),
            ai: Some("0.018"),
            advice: "只列出，贴切与否由人判断；要改就平实写它实际做了什么",
            evidence: Some("两侧近饱和，差别在贴切度，模型判不准"),
        },
    ]
}

/// 同义词轮换组（启发式）
const SYN_GROUPS: &[&[&str]] = &[
    &["使用", "采用", "运用", "利用", "借助"],
    &["方法", "方式", "途径", "路径", "做法"],
    &["提升", "提高", "增强", "强化", "优化"],
    &["显示", "表明", "揭示", "反映"],
    &["问题", "难题", "挑战", "困境", "痛点"],
];

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn cv(v: &[f64]) -> Option<f64> {
    if v.len() < 2 {
        return None;
    }
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    if m == 0.0 {
        return None;
    }
    let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n;
    Some(round3(var.sqrt() / m))
}

/// 句子结构指纹：逗号数、有无冒号、有无括号、长度档（每 15 字一档）
pub fn signature(s: &str) -> (usize, bool, bool, usize) {
    (
        s.matches('，').count(),
        s.contains('：') || s.contains(':'),
        s.contains('（') || s.contains('('),
        s.chars().count() / 15,
    )
}

/// 三连同构的粗筛：只看句子指纹，给 candidates 找候选，由模型按判据精判。detect 用 parallel_runs。
pub fn isomorphic_runs(para: &str, n: usize) -> Vec<Vec<String>> {
    let sents: Vec<String> = split_sentences(para)
        .into_iter()
        .filter(|s| s.chars().count() > 10)
        .collect();
    let mut out = Vec::new();
    if sents.len() < n {
        return out;
    }
    for i in 0..=sents.len() - n {
        let s0 = signature(&sents[i]);
        if s0.0 >= 1 && sents[i + 1..i + n].iter().all(|s| signature(s) == s0) {
            out.push(sents[i..i + n].to_vec());
        }
    }
    out
}

struct Sentence {
    line: usize,
    /// 「1.」「- 」开头的清单项
    item: bool,
    text: String,
    han: Vec<char>,
    clauses: usize,
}

/// 最长公共子序列的长度
fn common(a: &[char], b: &[char]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    for x in a {
        let mut row = vec![0usize; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            row[j + 1] = if x == y {
                prev[j] + 1
            } else {
                prev[j + 1].max(row[j])
            };
        }
        prev = row;
    }
    prev[b.len()]
}

/// 两句是不是同一副骨架：分句数一样（≥2）、长度接近，而且四成以上的字按同样的顺序出现。
/// 阈值在 HC3-Chinese 上定：人类 3.9% 的篇目超线，GPT-3.5 11.0%；只比逗号数和长度时是 30.1% 和 48.5%。
fn parallel(a: &Sentence, b: &Sentence) -> bool {
    let (short, long) = (a.han.len().min(b.han.len()), a.han.len().max(b.han.len()));
    a.clauses >= 2
        && a.clauses == b.clauses
        && short >= 8
        && short * 5 >= long * 3
        // 清单各项本来就该并列写
        && !(a.item && b.item)
        && common(&a.han, &b.han) * 5 >= long * 2
}

/// 段内连续 n 句同构，返回（首句行号，各句）
fn parallel_runs(para: &str, start: usize, n: usize) -> Vec<(usize, Vec<String>)> {
    static ITEM: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let item = ITEM.get_or_init(|| {
        Regex::new(r"^\s*(?:[-*+•·]\s|\d+[.)、．]|[（(]\d+[)）]|[①-⑳]|[一二三四五六七八九十]+、)")
            .unwrap()
    });
    let mut sents = Vec::new();
    for (i, l) in para.lines().enumerate() {
        for (j, text) in split_sentences(l).into_iter().enumerate() {
            sents.push(Sentence {
                line: start + i,
                item: j == 0 && item.is_match(l),
                han: text.chars().filter(|c| crate::text::is_han(*c)).collect(),
                clauses: text
                    .split(['，', ',', '：', ':'])
                    .filter(|c| !c.trim().is_empty())
                    .count(),
                text,
            });
        }
    }
    sents
        .windows(n)
        .filter(|w| w.windows(2).all(|p| parallel(&p[0], &p[1])))
        .map(|w| (w[0].line, w.iter().map(|s| s.text.clone()).collect()))
        .collect()
}

/// 段内第一个符合的行，从 0 数
fn line_with(text: &str, fits: impl Fn(&str) -> bool) -> usize {
    text.lines().position(fits).unwrap_or(0)
}

struct Acc {
    hits: BTreeMap<&'static str, Vec<Hit>>,
}

impl Acc {
    fn push(&mut self, id: &'static str, file: &str, line: usize, excerpt: String) {
        self.hits.entry(id).or_default().push(Hit {
            file: file.to_string(),
            line,
            excerpt,
            whole: false,
            shot: None,
        });
    }
    /// 找得到是哪一行就报那一行，找不到就标明说的是整条。
    fn push_chat(&mut self, id: &'static str, file: &str, line: Option<usize>, excerpt: String) {
        self.push(id, file, line.unwrap_or(1), excerpt);
        if let Some(hit) = self.hits.get_mut(id).and_then(|h| h.last_mut()) {
            hit.whole = line.is_none();
        }
    }
    fn take(&mut self, id: &str) -> Vec<Hit> {
        self.hits.remove(id).unwrap_or_default()
    }
}

fn context(line: &str, start: usize, end: usize) -> String {
    // 命中前后各带几个字，方便定位
    let before: String = {
        let v: Vec<char> = line[..start].chars().collect();
        v[v.len().saturating_sub(6)..].iter().collect()
    };
    let after: String = line[end..].chars().take(8).collect();
    clip(
        format!(
            "{}【{}】{}",
            before.trim_start(),
            &line[start..end],
            after.trim_end()
        )
        .trim(),
        70,
    )
}

pub fn detect(docs: &[Doc], max_hits: usize) -> Report {
    detect_history(docs, max_hits, false, &[])
}

#[cfg(test)]
fn detect_mode(docs: &[Doc], max_hits: usize, chat: bool) -> Report {
    detect_history(docs, max_hits, chat, &[])
}

pub fn detect_history(docs: &[Doc], max_hits: usize, chat: bool, history: &[String]) -> Report {
    detect_context(
        docs,
        max_hits,
        chat,
        history,
        &crate::chat::Context::default(),
    )
}

pub fn detect_context(
    docs: &[Doc],
    max_hits: usize,
    chat: bool,
    history: &[String],
    context_data: &crate::chat::Context,
) -> Report {
    let mut rules = line_rules();
    let follow = Regex::new(r"(?:回|回复|同步)在(?:这|那)(?:条|条需求|条消息|个话题)(?:下[面边]?|里|底下)|(?:在|到)?(?:这|那)(?:条|个帖|个消息|个话题|条消息|条需求)(?:下[面边]?|里|底下)(?:再|跟你|给你|我|直接|统一|会|再给你){0,3}(?:回|说|同步|通知|更新)|(?:部署完|上线后|上完|发完|上了|好了|改完)(?:了|后)?[ ，,]*(?:我|会|再|来|给你|在群里|到时){0,4}(?:回你|告诉你|通知你|同步给你|说一声)").unwrap();
    let repeated = chat
        && history
            .iter()
            .rev()
            .take(10)
            .filter(|msg| follow.is_match(msg))
            .take(2)
            .count()
            == 2;
    let internal = Regex::new(r"(?:交给|转给|分给|安排|让|派给).{0,18}(?:那条线|这条线|另一个会话|子会话|子代理|那边的代理|子任务|子[ Aa]gent)|(?:看了|查了|对了)(?:下|一下)?(?:代码|文档|实现)[，, ]+按(?:问题|顺序|条|点)(?:逐条)?回(?:答|复)?[：:]").unwrap();
    let rollout = Regex::new(r"(?:部署完|已部署|上了?\s*test|发到正式服|已上线|上生产)").unwrap();
    let investigation =
        Regex::new(r"(?:查了|核对了|看了|调了).{0,14}(?:库|日志|记录|链路)").unwrap();
    let trace =
        Regex::new(r"[a-zA-Z][a-zA-Z0-9]*_[a-zA-Z0-9_]+|[a-zA-Z][a-zA-Z0-9_.]*=\d+|[0-9]{8,}")
            .unwrap();
    let detail =
        Regex::new(r"(?:\d{1,2}[:：]\d{2}|重放|重试|实测|新建号|跑了一遍|验证过|[0-9]{8,})")
            .unwrap();
    if chat {
        rules.push(LineRule {
            id: "IM1",
            level: Level::B,
            rule: "4.0",
            name: "私聊开头先宣布结论",
            pattern: r"^\s*(?:[\p{Han}A-Za-z0-9_.·-]{1,24}[,，]\s*)?(?:(?:这|上面这)?[一二两三四五六七八九十几0-9]+(?:条|点|件事|个问题|项)(?:都|已经|都已经)?(?:定了|确认了|敲定了|定下来了)|(?:先说结论|结论如下|统一回复一下|逐条回复如下))\s*(?:[：:。！!]|$)",
            scope: Scope::ProseStart,
            filter: None,
            human: None,
            ai: None,
            advice: "直接接上文说决定和分工，删掉点名报幕。对方已经解释过的方案不用再讲一遍",
            evidence: Some("私聊编辑提示，不判断作者身份"),
        });
    }
    let compiled: Vec<Regex> = rules
        .iter()
        .map(|r| Regex::new(r.pattern).expect("内置正则有误"))
        .collect();

    let mut acc = Acc {
        hits: BTreeMap::new(),
    };
    let mut han = 0usize;
    let mut paragraphs = 0usize;
    let mut headings = 0usize;
    let mut sent_lens: Vec<f64> = Vec::new();
    let mut sect_lens: Vec<f64> = Vec::new();
    let mut heading_patterned = 0usize;
    let pattern_heading = Regex::new(r"[：:？?]|为什么").unwrap();
    // IM2：一条消息里同时出现例外、补充、收尾指令、代码标识中的至少三类
    let lecture: [(&str, Regex); 4] = [
        (
            "例外",
            Regex::new(
                r"只有(?:一种|一个|一次|两种|这种|在)|除非|例外|除了[^，。；]{0,12}(?:之外|以外)",
            )
            .unwrap(),
        ),
        (
            "补充",
            Regex::new(r"另外|此外|除此之外|还有一种|还有一点|顺带|补充一下").unwrap(),
        ),
        ("收尾指令", Regex::new(r"就行|即可|就可以了").unwrap()),
        (
            "代码标识",
            Regex::new(r"[A-Za-z][A-Za-z0-9]*_[A-Za-z0-9_]+|`[^`]+`").unwrap(),
        ),
    ];

    for d in docs {
        let first = d.lines.iter().position(|line| !line.raw.trim().is_empty());
        han += d.han_total();

        for (idx, l) in d.lines.iter().enumerate() {
            let in_scope = |s: Scope| match s {
                Scope::Text => matches!(l.kind, LineKind::Prose | LineKind::List),
                Scope::ProseStart => l.kind == LineKind::Prose,
                Scope::Heading => l.kind == LineKind::Heading,
            };
            for (r, re) in rules.iter().zip(&compiled) {
                if r.id == "IM1" && Some(idx) != first {
                    continue;
                }
                if !in_scope(r.scope) {
                    continue;
                }
                let target = if r.scope == Scope::Heading {
                    &l.raw
                } else {
                    &l.text
                };
                for m in re.find_iter(target) {
                    if let Some(f) = r.filter {
                        if !f(target, m.start(), m.end()) {
                            continue;
                        }
                    }
                    acc.push(r.id, &d.name, l.no, context(target, m.start(), m.end()));
                }
            }

            if matches!(l.kind, LineKind::Prose | LineKind::List) {
                // 标点指纹
                for (i, _) in l.text.match_indices("——") {
                    acc.push("F1", &d.name, l.no, context(&l.text, i, i + "——".len()));
                }
                for (i, _) in l.text.match_indices('；') {
                    acc.push(
                        "F2",
                        &d.name,
                        l.no,
                        context(&l.text, i, i + '；'.len_utf8()),
                    );
                }
                for (i, _) in l.text.match_indices("……") {
                    acc.push("F3", &d.name, l.no, context(&l.text, i, i + "……".len()));
                }
            }

            if l.kind == LineKind::Prose {
                // 顿号罗列：一个分句里 ≥2 个顿号
                for clause in l.text.split(['，', '。', '！', '？', '；', '：']) {
                    if clause.matches('、').count() >= 2 && !enum_of_identifiers(clause) {
                        acc.push("R13a", &d.name, l.no, clip(clause.trim(), 60));
                    }
                }
                // 正文问句
                for s in l.text.split_inclusive(['。', '！', '？', '?']) {
                    if s.ends_with('？') || s.ends_with('?') {
                        acc.push("X4", &d.name, l.no, clip(s.trim(), 50));
                    }
                }
            }
        }

        // 段落级
        let mut sect = 0usize;
        for b in &d.blocks {
            match b.kind {
                LineKind::Heading => {
                    headings += 1;
                    let h = b.text.trim();
                    if pattern_heading.is_match(h) {
                        heading_patterned += 1;
                    }
                    if sect > 0 {
                        sect_lens.push(sect as f64);
                    }
                    sect = 0;
                }
                LineKind::Prose => {
                    paragraphs += 1;
                    sect += han_count(&b.text);
                    for s in split_sentences(&b.text) {
                        let n = han_count(&s);
                        if n > 0 {
                            sent_lens.push(n as f64);
                        }
                    }
                    for (line, run) in parallel_runs(&b.text, b.start, 2) {
                        let pair: Vec<_> = run.iter().map(|s| clip(s, 40)).collect();
                        acc.push("R13b", &d.name, line, pair.join(" ／ "));
                    }
                    for (line, run) in parallel_runs(&b.text, b.start, 3) {
                        let run: Vec<_> = run.iter().map(|s| clip(s, 34)).collect();
                        acc.push("R13c", &d.name, line, run.join(" ／ "));
                    }
                    for g in SYN_GROUPS {
                        let found: Vec<&str> =
                            g.iter().copied().filter(|w| b.text.contains(w)).collect();
                        if found.len() >= 2 {
                            let at = line_with(&b.text, |l| found.iter().any(|w| l.contains(w)));
                            acc.push("R14", &d.name, b.start + at, found.join(" / "));
                        }
                    }
                    let bangs = b.text.matches('！').count() + b.text.matches('!').count();
                    if bangs > 1 {
                        acc.push(
                            "F4",
                            &d.name,
                            b.start + line_with(&b.text, |l| l.contains(['！', '!'])),
                            format!("本段 {} 个感叹号：{}", bangs, clip(b.text.trim(), 40)),
                        );
                    }
                }
                _ => {}
            }
        }
        if sect > 0 {
            sect_lens.push(sect as f64);
        }

        if chat {
            let lines: Vec<_> = d
                .lines
                .iter()
                .filter(|l| matches!(l.kind, LineKind::Prose | LineKind::List))
                .collect();
            let msg_han: usize = lines.iter().map(|l| han_count(&l.text)).sum();
            let message = lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let raw = d
                .lines
                .iter()
                .map(|l| l.raw.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            for id in crate::chat::findings(context_data, &raw, msg_han) {
                let line = crate::chat::line_of(context_data, history, &raw, id, None);
                let said = line.and_then(|n| raw.lines().nth(n - 1)).unwrap_or(&raw);
                acc.push_chat(id, &d.name, line, clip(said, 48));
            }
            for (id, what) in crate::chat::in_context(context_data, history, &raw) {
                let line = crate::chat::line_of(context_data, history, &raw, id, Some(&what));
                acc.push_chat(id, &d.name, line, what);
            }
            if let Some((no, n)) = crate::chat::point_per_line(context_data, &d.lines) {
                acc.push(
                    "IM30",
                    &d.name,
                    no,
                    format!("从这行起连着 {n} 行，几乎每行一个完整的意思"),
                );
            }
            let diagnostic = msg_han >= 120
                && trace.find_iter(&message).take(3).count() == 3
                && investigation.is_match(&message);
            for (id, pattern, enabled) in [
                ("IM3", &follow, repeated),
                ("IM4", &internal, true),
                (
                    "IM5",
                    if diagnostic { &investigation } else { &rollout },
                    (msg_han >= 80 && detail.find_iter(&message).take(2).count() == 2)
                        || diagnostic,
                ),
            ] {
                if !enabled {
                    continue;
                }
                if let Some((line, m)) = lines
                    .iter()
                    .find_map(|l| pattern.find(&l.text).map(|m| (l, m)))
                {
                    acc.push(
                        id,
                        &d.name,
                        line.no,
                        context(&line.text, m.start(), m.end()),
                    );
                }
            }
            let mut kinds = 0;
            let mut found = Vec::new();
            for (kind, re) in &lecture {
                let mut any = false;
                for l in &lines {
                    for m in re.find_iter(&l.text) {
                        any = true;
                        found.push((
                            l.no,
                            format!("{kind}：{}", context(&l.text, m.start(), m.end())),
                        ));
                    }
                }
                kinds += usize::from(any);
            }
            if msg_han >= 40 && kinds >= 3 {
                found.sort_by_key(|(no, _)| *no);
                for (no, excerpt) in found {
                    acc.push("IM2", &d.name, no, excerpt);
                }
            }
        }
    }

    let kk = (han as f64 / 1000.0).max(0.001);
    let hp = (paragraphs as f64 / 100.0).max(0.01);
    let mut items = Vec::new();

    let mut mk = |id: &str,
                  level: Level,
                  rule: &str,
                  name: &str,
                  hits: Vec<Hit>,
                  per100p: bool,
                  human: Option<&str>,
                  ai: Option<&str>,
                  advice: &str,
                  evidence: Option<&str>| {
        let count = hits.len();
        let density = round3(count as f64 / if per100p { hp } else { kk });
        let flagged = match (id, level) {
            (_, Level::X) | (_, Level::H) => false,
            ("R1", _) => density > 3.0,
            ("R10a", _) => count > 1,
            ("F1", _) => density > 2.0,
            ("F2", _) => density > 0.77,
            _ => count > 0,
        };
        let mut hits = hits;
        hits.truncate(max_hits);
        items.push(Item {
            id: id.to_string(),
            level,
            rule: rule.to_string(),
            name: name.to_string(),
            count,
            density,
            unit: if per100p { "百段" } else { "千字" }.to_string(),
            human_ref: human.map(str::to_string),
            ai_ref: ai.map(str::to_string),
            advice: advice.to_string(),
            evidence: evidence.map(str::to_string),
            hc3: hc3_ref(id).map(|(h, a)| [h, a]),
            flagged,
            unchecked: None,
            not_applicable: false,
            hits,
        });
    };

    for r in &rules {
        let h = acc.take(r.id);
        mk(
            r.id, r.level, r.rule, r.name, h, false, r.human, r.ai, r.advice, r.evidence,
        );
    }

    mk(
        "R13a",
        Level::B,
        "13",
        "顿号罗列（一个分句 ≥3 项并列）",
        acc.take("R13a"),
        false,
        Some("1.78"),
        Some("3.21"),
        "不要靠删事项过关；事项都要留时拆成两句或分行，或者改掉其中一项的句法；本来就能概括的才概括；法规条目、配置清单不改",
        Some("两轮同向，配对复测密集并列 AI 1.45 倍"),
    );
    mk(
        "R13b",
        Level::B,
        "13",
        "相邻两句同构",
        acc.take("R13b"),
        true,
        None,
        None,
        "打散其中一句：合并、拆分、换语序；不删信息",
        Some("两句分句数一样、长度接近，四成以上的字按同样顺序出现；清单各项不算"),
    );
    mk(
        "R13c",
        Level::B,
        "13",
        "连续三句同构",
        acc.take("R13c"),
        true,
        None,
        None,
        "拆掉其中一句的骨架；刻意修辞、清单、叙事推进不改",
        Some("高度同构三连 AI 29.4% vs 人类 10.7%；精判跑 candidates"),
    );
    mk(
        "R14",
        Level::B,
        "14",
        "同义词轮换（同段换说法）",
        acc.take("R14"),
        false,
        None,
        None,
        "同一个东西统一回原词；不同对象恰好用近义词的不改",
        Some("启发式，精判跑 candidates 的 rename 类"),
    );
    if chat {
        for (id, name, advice) in [
            (
                "IM6","推测可能被改成定论","对照初稿逐项保留不确定性。没有新证据就恢复限定或只写观察结果，别在无关句子里补一个可能。"),
            ("IM7","回复超出原问题","先答当前问题。保留必要限制，把未被要求的字段清单、操作说明和排查流水移出群聊。"),
            ("IM8","有限观察推成绝对结论","区分没观察到和没发生。只写能确认的环节，无法确认的原因明确留空。"),
            (
                "IM9",
                "比群里的人长出几倍",
                "只留对方现在要做的那件，其余放文档。对方要完整说明时保留。",
            ),
            (
                "IM10",
                "和自己最近几条一个写法",
                "整条重写，换个说法起头，按这次的事决定写几句。不要只换开头几个字。",
            ),
            (
                "IM17", "简短进度问题被写成过程清单", "先答每个问题，再留风险、未验项和需要决定的事。对方要明细时保留。"),
            ("IM26","开头反复确认同一个结论","若只是表示看过并同意，留一次就够。先说还需对方决定的事，保留真实例外。"),
            ("IM27","重复使用代词指派任务","能省略主语就省略。多人容易混淆时写名字，别猜性别。"),
            ("IM29","连续应声或进度后又预告","已经接手就不必每轮应声。需要对方协助时说清缺什么，保留真实风险和已约好的通知。"),
            ("IM28","把对方列过的分工又说一遍","只补新进展、实际限制和对方追问的时间。保留明确要求的逐项确认。"),
            ("IM30","一行讲一个道理","只看得出排法，正常讲经过也常命中。确实在讲道理就先用一两句答对方问的那点，追问再展开。补背景、列步骤或对方要完整说明时保留。"),
            ("IM24","同一件事拒绝后又原样问回去","直接说卡在哪里。只问缺的前提或对方能否接手，不要把两个动作挤成一句。"),
            ("IM25","单项修改同时附上目录、版本和验证流水","说明改到哪、是否生效，留下读者真要用的定位信息和必要限制。"),
            ("IM20","求助变成反向派工","先说明能否接手和卡在哪。只请对方补你做不了的部分，确认由对方接手后再交接。"),
            ("IM21","问版本却附了发布说明","先答对方看到的版本和你核实到哪。还没查清就说没查清，发布说明等需要时再给。"),
            ("IM22","核对差异时顺手排期催办","确认差异，别擅自决定优先级或催另一件事。影响当前判断的例外照留。"),
            ("IM23","单项答复夹带验收任务","保留关键限制。核对对方是否负责验收，别把内部记录和额外测试一起交出去。"),
            ("IM19", "可能重复叮嘱对方等待", "对方已表示等通知，核对是否还需要要求暂停。保留必要确认、实际风险和新增限制。"),
            ("IM18", "进度答复追加操作教程", "看收件人是否需要步骤或承担验收；只问状态就直接回答，不擅自派活。"),
            (
                "IM15", "汇总可能丢失证据范围", "对照本次问题和来源，保留观察范围和不确定性。核实后才更新结论，不要为了过检补空话。"),
            ("IM16", "可能重复分配同一事项", "先核实已有负责人和进度。需要补查时说明不同的时间范围、对象或新证据。"),
            (
                "IM12", "情绪开场后转入工作请求", "确认这份情绪确实属于作者。只需核对事情时直接问，别编造安心、歉意或赞许。"),
            ("IM13", "追问中堆叠日志式日期", "能读清就按自然日期写，保留全部日期、月份和年份。对账需要精确格式时保留原格式。"),
            ("IM14", "反复使用相同的联系提醒", "核对是否需要再次催办。保留真实的升级条件、时限和负责人。"),
            (
                "IM11",
                "可能漏掉关键事项",
                "核对原要求和改稿，保留必要动作、对象和限制。已换说法或事实有更正时以实际含义为准。",
            ),
            (
                "IM3",
                "反复预告回复位置或时间",
                "最近十条中已至少两次预告回复。只说这次的新进展，保留对方要求的时间。",
            ),
            (
                "IM4",
                "转述内部分工或答题开场",
                "直接答问题，删去内部任务流转和答题开场，保留真实负责人。",
            ),
            (
                "IM5",
                "进度回复夹带验证流水",
                "先交代结果和限制。对方没问的验证细节移到文档。",
            ),
        ] {
            mk(
                id,
                if matches!(id, "IM24" | "IM25" | "IM26" | "IM27" | "IM28" | "IM29" | "IM30") { Level::H } else { Level::B },
                "4.0",
                name,
                acc.take(id),
                false,
                None,
                None,
                advice,
                Some("聊天编辑提示，不判断作者身份"),
            );
        }
        mk(
            "IM2",
            Level::B,
            "4.0",
            "回复讲成规则说明",
            acc.take("IM2"),
            false,
            None,
            None,
            "核对对方问了哪一点：没人问的例外、规则全貌和给别的角色看的字段名删掉；前面已有人答过就只补对方缺的那句。对方要完整步骤或交接时保留",
            Some("聊天编辑提示，不判断作者身份；只看本条消息，看不到上文"),
        );
    }

    mk(
        "F1",
        Level::F,
        "9",
        "破折号「——」",
        acc.take("F1"),
        false,
        Some("0.83"),
        Some("2.02"),
        "超过 2/千字优先处理，否则逐处看；能换逗号句号就换",
        Some("分模型：GPT 偏少、Opus / DeepSeek 偏多，不据此推断模型"),
    );
    mk(
        "F2",
        Level::F,
        "9",
        "分号「；」",
        acc.take("F2"),
        false,
        Some("0.77"),
        Some("1.51"),
        "能安全拆成句号就拆；确有并列层级的保留",
        Some("GPT 偏多（δ+0.80），Opus 无差"),
    );
    mk(
        "F3",
        Level::F,
        "9",
        "省略号「……」",
        acc.take("F3"),
        false,
        None,
        None,
        "装欲言又止的删",
        None,
    );
    mk(
        "F4",
        Level::F,
        "9",
        "感叹号过密（一段 >1 个）",
        acc.take("F4"),
        false,
        None,
        None,
        "一段最多留一个",
        None,
    );
    mk(
        "X4",
        Level::X,
        "慎改",
        "正文问句",
        acc.take("X4"),
        false,
        Some("1.83"),
        Some("0.10"),
        "不要改",
        Some("人类是 AI 的十几倍，删了更不像人写"),
    );

    if chat {
        // 有命中就照常报命中，没命中才需要分清是查过还是没查
        for item in items.iter_mut().filter(|i| i.count == 0) {
            match crate::chat::skipped(context_data, history, &item.id) {
                Some(crate::chat::Skip::Missing(what)) => item.unchecked = Some(what),
                Some(crate::chat::Skip::NotApplicable) => item.not_applicable = true,
                None => {}
            }
        }
    }

    // 结构
    let sentence_cv = cv(&sent_lens);
    let section_cv = if sect_lens.len() >= 3 {
        cv(&sect_lens)
    } else {
        None
    };
    let headings_per_k = round3(headings as f64 / kk);
    let heading_pattern_ratio = if headings >= 3 {
        Some(round3(heading_patterned as f64 / headings as f64))
    } else {
        None
    };
    let mut notes = Vec::new();
    if let Some(c) = sentence_cv {
        if c < 0.46 {
            notes.push(format!(
                "句长 CV {c}（人类中位 0.54 / AI 0.46）偏低。只报告：不要为了参差机械改句长"
            ));
        }
    }
    if let Some(c) = section_cv {
        if c < 0.45 {
            notes.push(format!(
                "节长 CV {c}（人类中位 0.83 / AI 0.31）偏低，各节长度接近"
            ));
        }
    }
    if headings_per_k > 0.8 {
        notes.push(format!(
            "小标题 {headings_per_k}/千字（人类中位 0.32 / AI 1.26），切得偏碎"
        ));
    }
    if let Some(r) = heading_pattern_ratio {
        if r > 0.5 {
            notes.push(format!(
                "{:.0}% 的小标题含冒号 / 问号 / 为什么，标题句式偏整齐（规则 8 标题套路），把标题抄到一起看",
                r * 100.0
            ));
        }
    }

    Report {
        version: env!("CARGO_PKG_VERSION").to_string(),
        meta: Meta {
            mode: if chat { "chat" } else { "text" }.into(),
            files: docs.len(),
            han,
            paragraphs,
            headings,
            sentences: sent_lens.len(),
            small_sample: han < 300,
        },
        items,
        structure: Structure {
            sentence_cv,
            section_cv,
            headings_per_k,
            heading_pattern_ratio,
            notes,
        },
    }
}

/// 给测试用：单行文本命中某规则几次
#[cfg(test)]
pub fn count_in(src: &str, id: &str) -> usize {
    let d = Doc::parse("t.md", src);
    let r = detect(&[d], 1000);
    r.items
        .iter()
        .find(|i| i.id == id)
        .map(|i| i.count)
        .unwrap_or(0)
}

/// HC3-Chinese（2022 年的人类回答和 ChatGPT（GPT-3.5）回答，各取 ≥200 汉字的）里，
/// 单篇本项达到提示线的比例（%）：(人类, GPT-3.5)。人类 2665 篇，GPT-3.5 5585 篇。
/// 复现：tests/hc3/run.py。
pub fn hc3_ref(id: &str) -> Option<(f64, f64)> {
    Some(match id {
        "R1" => (21.9, 12.2),
        "R2" => (4.9, 0.8),
        "R4" => (0.0, 0.0),
        "R6a" => (0.8, 0.3),
        "R6b" => (2.9, 19.1),
        "R6c" => (0.7, 0.5),
        "R6d" => (0.3, 0.1),
        "R6e" => (0.6, 0.4),
        "R3a" => (0.0, 0.0),
        "R4a" => (0.4, 0.2),
        "R7a" => (1.5, 0.3),
        "R10a" => (0.2, 0.1),
        "R10b" => (0.2, 0.0),
        "R11" => (0.5, 0.0),
        "R12a" => (5.4, 4.7),
        "R12b" => (4.4, 3.2),
        "R12c" => (0.9, 6.6),
        "R3" => (3.0, 7.8),
        "R2b" => (0.3, 0.1),
        "R12d" => (7.2, 2.2),
        "R13a" => (30.4, 36.4),
        "R13b" => (3.9, 11.0),
        "R13c" => (0.3, 2.3),
        "R14" => (12.7, 8.7),
        "F1" => (2.8, 0.4),
        "F2" => (18.8, 1.8),
        "F3" => (5.2, 0.0),
        "F4" => (6.8, 0.2),
        _ => return None,
    })
}
