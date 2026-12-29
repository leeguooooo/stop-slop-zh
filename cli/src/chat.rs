//! Compare claims within a reply, never across unrelated threads.
use regex::Regex;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    Report,
    Message,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Context {
    pub audience: Option<Audience>,
    pub question: String,
    /// Each group gives alternative literal spellings for one required detail.
    pub required_terms: Vec<Vec<String>>,
    pub previous: String,
    /// 群里其他人最近发的消息，不含本人和代发的。
    pub others: Vec<String>,
    /// Same author and conversation only, oldest first.
    pub own: Vec<String>,
    /// Scoped observations and current work supplied by the caller, not instructions.
    pub sources: Vec<String>,
    pub assignments: Vec<String>,
}

const HEDGES: &str = "大概|可能|估计|或许|我猜|预计|暂未核实|不能确定|尚不清楚|不清楚|不敢确定|无法确定|还不知道|推测|疑似|怀疑|也许|看起来|似乎|恐怕|倾向于|猜测|猜是|不排除|尚不确定|不确定|未确认|没确认|待确认|尚未证实|还不能确定|不能排除|暂时无法判断|无法确认|不一定|初步判断|应该是|有待核实|还没确认|尚未确认";

fn pairs(text: &str) -> HashSet<(char, char)> {
    let chars: Vec<_> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    chars.windows(2).map(|p| (p[0], p[1])).collect()
}

fn clauses(msg: &str) -> impl Iterator<Item = &str> {
    msg.split(['。', '！', '；', '，', ',', '\n', '？', '?', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn lost_qualifier(old: &str, new: &str, hedge: &Regex) -> bool {
    // A comma after an introductory hedge still qualifies the following clause.
    let prefix =
        Regex::new(r"((?:我猜|我估计|我怀疑|初步判断|初步推测|目前推测|初步估计))[，,]\s*")
            .unwrap();
    let old = prefix.replace_all(old, "$1");
    let new = prefix.replace_all(new, "$1");
    let uncertain: Vec<_> = clauses(&old)
        .filter(|s| hedge.is_match(s))
        .map(|s| pairs(&hedge.replace_all(s, "").replace("是否", "")))
        .collect();
    if uncertain.is_empty() {
        return false;
    }
    let unchanged: HashSet<_> = clauses(&old).collect();
    let changed = clauses(&new).any(|claim| {
        if hedge.is_match(claim) || claim.contains("是否") || unchanged.contains(claim) {
            return false;
        }
        let now = pairs(claim);
        uncertain.iter().any(|before| {
            let shared = before.intersection(&now).count();
            let shorter = now.len().min(before.len());
            let stronger = claim.contains("一直没")
                || claim.contains("从来没")
                || claim.contains("肯定")
                || claim.contains("根本没");
            shared > 0
                && (shared == shorter
                    || (shared >= 2 && shared * 2 >= shorter)
                    || (shared >= 3 && stronger))
        })
    });
    changed
}

fn scope_creep(question: &str, draft: &str, n: usize) -> bool {
    if question.trim().is_empty() || n < 55 {
        return false;
    }
    let matches = |pat, s: &str| Regex::new(pat).unwrap().is_match(s);
    if matches(
        "详细|所有字段|完整|列出|逐条|排查过程|分析原因|具体步骤|操作说明|使用说明",
        question,
    ) {
        return false;
    }
    let fields = Regex::new(r"[a-zA-Z][a-zA-Z0-9]*_[a-zA-Z0-9_]+").unwrap();
    let extras: HashSet<_> = fields
        .find_iter(draft)
        .map(|m| m.as_str())
        .filter(|s| !question.contains(s))
        .collect();
    let field_tour = matches("有没有|是否有|带不带|返回.*吗|哪个字段", question)
        && extras.len() >= 3
        && matches("还带|另外|还会|分别是|还返回|还有", draft);
    let unrelated_guide = matches(
        "加上|加好|开通|开一下|帮忙配|帮忙开|帮忙改|改好|开好|配好",
        question,
    ) && !matches("怎么|如何|填写|操作|流程|地址|手机号", question)
        && matches("填写|填到|填在|写在|填带|输入", draft)
        && matches("不用选|需要选|选择|点击|打开|不用填|输入", draft);
    let investigation = matches(
        "是否正常|是不是变了|有没有改|改过吗|有变化吗|变了吗",
        question,
    ) && draft.lines().filter(|l| !l.trim().is_empty()).count() >= 3
        && Regex::new(r"\d{1,2}:\d{2}|\d{7,}")
            .unwrap()
            .find_iter(draft)
            .count()
            >= 3;
    field_tour || unrelated_guide || investigation
}

fn related(a: &str, b: &str) -> bool {
    let left = pairs(a);
    let right = pairs(b);
    let n = left.intersection(&right).count();
    n >= 5 && n * 3 >= left.len().min(right.len()) * 2
}

fn check_summary(ctx: &Context, draft: &str, hedge: &Regex, ids: &mut Vec<&'static str>) {
    let limited = Regex::new(r"只[看查读]了?|从.{0,8}看|日志里|据反馈|还没查|没查库|库还没查|仅限|抽样|待核|没核实|无法判断|定不了|尚未").unwrap();
    let caution = Regex::new(r"按.{0,12}(?:处理|处置|应对)|未证实|未经核实|未核实|还不清楚|暂按|不能断定|不能认定|不能说|若是|如果|假设").unwrap();
    let scoped = |s: &str| hedge.is_match(s) || limited.is_match(s) || caution.is_match(s);
    let annotation = Regex::new(r"[（(][^（）()\n]{1,64}[）)]").unwrap();
    let predicate =
        Regex::new(r"([\p{Han}]{2})(?:已|已经|确实)?(泄露|丢失|失效|失败|中断|未生效)").unwrap();
    let short_facts = |s: &str| {
        let normalized = annotation
            .replace_all(s, "")
            .replace("漏了", "泄露")
            .replace("泄漏", "泄露")
            .replace("丢了", "丢失")
            .replace("失灵了", "失效")
            .replace("没生效", "未生效")
            .replace("断了", "中断");
        predicate
            .captures_iter(&normalized)
            .map(|cap| format!("{}{}", &cap[1], &cap[2]))
            .collect::<HashSet<_>>()
    };
    let claims: Vec<_> = draft
        .split(['。', '！', '\n', '；', '?', '？'])
        .filter(|s| !scoped(s) && !s.contains("是否") && !s.contains("更正"))
        .collect();
    let assertions: HashSet<_> = claims.iter().flat_map(|s| short_facts(s)).collect();
    let missing = ctx
        .sources
        .iter()
        .chain(std::iter::once(&ctx.question))
        .chain(ctx.others.iter().rev().take(20))
        .any(|src| {
            src.split('\n').any(|line| {
                scoped(line)
                    && ((!assertions.is_empty()
                        && !short_facts(&hedge.replace_all(line, "")).is_disjoint(&assertions))
                        || claims
                            .iter()
                            .any(|claim| clauses(line).any(|part| related(part, claim))))
            })
        });
    if missing {
        ids.push("IM15");
    }

    let request =
        Regex::new(r"麻烦|请.{0,5}(查|核对|确认|检查|处理)|帮忙|帮我|你来|你先|你再|再查一下")
            .unwrap();
    let exempt =
        Regex::new(r"不用|不必|暂停|先别|不要|无需|已经|查完|查到|更正|补查|追加").unwrap();
    let task = |s: &str| request.is_match(s) && !exempt.is_match(s);
    let overlap = draft.split(['。', '！', '\n', '；']).any(|s| {
        task(s)
            && (ctx.assignments.iter().any(|a| related(a, body(s)))
                || ctx
                    .own
                    .iter()
                    .rev()
                    .take(30)
                    .any(|a| task(a) && related(body(a), body(s))))
    });
    if overlap {
        ids.push("IM16");
    }
}

fn asks_for_steps(q: &str) -> bool {
    Regex::new("交接|完整步骤|详细|具体怎么|逐项|列出|怎么操作|操作流程|怎么配合|怎么安排|需要我做什么|我来接手|我接着做").unwrap().is_match(q)
}

fn asks_for_help(q: &str) -> bool {
    Regex::new("能不能|可以.{0,60}[吗么？?]|能帮|帮我|麻烦你|你来")
        .unwrap()
        .is_match(q)
}

fn single_change(q: &str) -> bool {
    Regex::new("就行|就好|加到|加进|补上|处理下|改下|改一下|帮我改").unwrap().is_match(q)
        && !Regex::new("验收|附件|下载|怎么测|测试结果|编译|版本号|提交号|我来试|我来测|我来验|基于哪|哪个提交|哪一版|测了什么|测到哪|验证范围").unwrap().is_match(q)
}

pub const PROACTIVE: &str = "主动找人办事，先说这次找谁做什么，带上必要的对象、时限和限制。同一个人提过名字就少用代词，别把另一件事顺带塞进来。";

fn update(q: &str) -> bool {
    Regex::new("已(?:经)?(?:完成|更新|提交|部署|上线|发了|做了)|上测试服了|上了测试|按.{1,10}(?:做的|实现|改了)|还没.{0,8}(?:测过|单独|验证)|有人接了|我来处理|我去.{0,8}(?:测|查|看)")
        .unwrap().is_match(q)
}

/// Give the writer a small, fixed prompt. Never echo the incoming message.
pub fn brief(question: &str) -> &'static str {
    let q = question.trim();
    if asks_for_steps(q) {
        "对方要接手。写清接手需要的步骤、版本和限制，别为了简短漏项。"
    } else if Regex::new(r"(?:请|麻烦|帮忙|能否|帮我|你来|记得).{0,36}(?:试一下|试试|跑一遍|测下|测一|补测|验证|确认下|确认一下|看.{0,6}日志)").unwrap().is_match(q) {
        "对方在请人核实。先看每个请求给谁，只回应分给自己的部分。能接手就简短确认，保留关键条件，别把待验证写成已通过。"
    } else if q.split_whitespace().filter(|word| word.starts_with('@')).take(2).count() == 2 {
        "分清每个人被问的事，只答与你有关的部分。别替别人表态，也别把原分工重新分派一遍。"
    } else if update(q) && !asks_for_help(q) && !q.contains(['?', '？']) {
        "对方报了进展。只补他还在等的决定、遗漏或新风险，不重复验收和分工。没人等答复也没有新信息，可以不回。"
    } else if asks_for_help(q) {
        "先答能做哪部分。卡住只说直接原因一次，确实需要对方时只问缺的那一步。别把整件事原样问回去，别替本人承诺。"
    } else if single_change(q) {
        "先说改在了哪里、是否生效。保留影响使用的未验项。除非对方要据此操作，不附内部编号、文档目录和逐项测试记录。"
    } else {
        "连读这轮追问，逐项直答。保留已知事实、风险和必要分工，不确定的别写成定论。"
    }
}

// Require both a reader signal and evidence of a different task in the reply.
fn check_turn(ctx: &Context, draft: &str, ids: &mut Vec<&'static str>) {
    let q = ctx.question.trim();
    if q.is_empty() || matches!(ctx.audience, Some(Audience::Report)) {
        return;
    }
    let has = |s: &str, re: &str| Regex::new(re).unwrap().is_match(s);
    if asks_for_steps(q) {
        return;
    }
    // A blocker and a request for help are legitimate. Watch for assigning the whole job back.
    if asks_for_help(q)
        && has(draft, "得你|只能你|你来负责|你自己|你那边来|需要你来")
        && has(
            draft,
            "登不上|进不去|没权限|没有权限|做不了|办不了|没法|无法|开不了",
        )
        && Regex::new(r"先[\p{Han}]|再[\p{Han}]|不用|直接|发本人|逐个|分别|记得|等.{1,12}再")
            .unwrap()
            .find_iter(draft)
            .take(3)
            .count()
            == 3
    {
        ids.push("IM20");
    } else if asks_for_help(q)
        && has(
            draft,
            "没登上|登不上|没权限|没有权限|进不去|没法|无法|还没拿到|没开通|没登录|打不开",
        )
    {
        // Require the same action in the refusal and the counter-request.
        let action = Regex::new(r"([\p{Han}]{2})(?:不了|不成)").unwrap();
        let ask = Regex::new("你(?:能不能|能|可以|方便|来|帮忙|帮我)").unwrap();
        if action.captures_iter(draft).any(|cap| {
            let rest = &draft[cap.get(0).unwrap().end()..];
            ask.find(rest).is_some_and(|m| {
                rest[m.end()..]
                    .chars()
                    .take(10)
                    .collect::<String>()
                    .contains(&cap[1])
            })
        }) {
            ids.push("IM24");
        }
    }
    if has(
        q,
        "发了|发过|上线|部署|版本|发布|怎么还是|怎么现在|更新了|生效",
    ) && !has(
        q,
        "变更|改动|改了什么|改了啥|怎么发|怎么上|哪些功能|发版步骤|迁移",
    ) && has(
        draft,
        "改了什么|改动如下|这[次版]改了|功能说明|变更内容|更新内容|主要改动",
    ) && has(draft, "分支|提交|合并|迁移|回滚|发布步骤|部署步骤")
    {
        ids.push("IM21");
    }
    if q.chars().count() <= 120
        && has(q, "[?？吗么]|是不是|对不对")
        && has(q, "少|差|漏|缺|几个|[0-9一二三四五六七八九十]个|哪个|哪项")
        && !has(
            q,
            "先|急|顺序|安排|优先|进度|什么时候|还有什么|还差|还缺|剩下",
        )
        && has(
            draft,
            "不急|最后.{0,6}就行|回头再|排后面|先不[做弄加]|晚点再",
        )
        && has(draft, "还差|还缺|剩下|还剩|另外.{0,8}没")
    {
        ids.push("IM22");
    }
    if single_change(q)
        && has(draft, "基于|提交号|[a-f0-9]{7,12}|第.{1,4}节")
        && has(draft, "测试|用例|编译|跑了|没跑|没验")
        && has(
            draft,
            "你.{0,6}(?:点|试|测|下载|验证)|帮忙.{0,8}(?:试|测|验证)|试试能不能|点下能不能",
        )
    {
        ids.push("IM23");
    } else if single_change(q)
        && has(
            draft,
            r"第[一二三四五六七八九十0-9]+[章节段页]|目录|小节|文档.{0,12}下面",
        )
        && has(
            draft,
            r"(?i)(?:基于|提交号?|版本号?|commit)\s*[:：]?\s*[`]?[a-f0-9]{7,40}(?:[^a-f0-9]|$)",
        )
        && has(draft, "跑了|验证了|测了|用例|编译|测试通过|没测")
    {
        ids.push("IM25");
    }
}

// These signals are drafting advice, never a reason to retry a send.
fn conversation_advice(ctx: &Context, draft: &str, ids: &mut Vec<&'static str>) {
    if matches!(ctx.audience, Some(Audience::Report)) {
        return;
    }
    let q = ctx.question.trim();
    let has = |s: &str, re: &str| Regex::new(re).unwrap().is_match(s);
    let lead = body(draft)
        .split(['。', '！', '!', '\n'])
        .next()
        .unwrap_or("");
    if has(lead, "看过了|看了|读了|核对过了|对过了|确认过了")
        && has(lead, "没问题|没有问题|没意见|没异议|没毛病|都对")
        && has(lead, "一致|一样|对得上|相符|符合.{0,5}(?:约定|要求)")
        && !has(lead, "不一致|不一样|不相符|不符合|未确认|没看|是否|[?？]")
        && !has(q, "请逐项|逐条确认|逐一确认")
    {
        ids.push("IM26");
    }
    // Match independent pronouns, never identifiers such as DATA or quoted URLs.
    let pronouns = draft
        .split(|c: char| !(c.is_ascii_alphanumeric() || "_./:@-".contains(c)))
        .filter(|s| *s == "TA")
        .count();
    if pronouns >= 2 && has(draft, "给|让|找|帮|那边|在线|本人|本地|联系|发|收到|拿到")
    {
        ids.push("IM27");
    }
    if q.is_empty() || asks_for_steps(q) {
        return;
    }
    // Re-confirming a plan is different from supplying a missing result.
    if has(
        draft,
        "照你.{0,6}来|按你.{0,6}(?:来|办|做)|照你说的|按原计划",
    ) && has(draft, "都(?:会|要|能|有|带)|两种都|两个都")
        && has(draft, "再告诉|告诉|跟.{1,10}说|通知|同步给")
        && !has(q, "确认一下|确认下|能保证|谁负责|再说一遍")
    {
        let shared = pairs(q).intersection(&pairs(draft)).count();
        if shared >= 5 {
            ids.push("IM28");
        }
    }
}

fn check_audience(ctx: &Context, draft: &str, ids: &mut Vec<&'static str>) {
    let q = ctx.question.trim();
    if q.is_empty() || draft.is_empty() {
        return;
    }
    // A request for notice and a plain confirmation are both normal on their own.
    if !matches!(ctx.audience, Some(Audience::Report))
        && !q.contains(['?', '？'])
        && Regex::new(r"等你通知|等你消息|(?:定了|定好|确定后|定下来|好了).{0,8}(?:通知我|叫我|跟我说|告诉我)")
            .unwrap()
            .is_match(q)
        && !Regex::new(r"不等|不用|别等|无需|再确认|能不能|现在就|马上就").unwrap().is_match(q)
        && Regex::new(r"(?:我|定了|好了|到时).{0,8}(?:通知你|叫你|跟你说|告诉你)").unwrap().is_match(draft)
        && clauses(draft).any(|s| matches!(s, "先等着" | "先别动" | "先别发" | "先别提交" | "先别印" | "先别发布" | "先别操作" | "先别发版"))
        && !Regex::new(r"风险|泄露|泄漏|不安全|有误|出错|因为|还没|变更|有问题|错了").unwrap().is_match(draft)
    {
        ids.push("IM19");
    }
    let status = Regex::new(r"进度|好了吗|好了么|处理完|做完|完成了|提交|合并|部署|上线|发布|发了没|弄完|改完|到哪|怎么样了|有结果|有进展").unwrap();
    let detail = Regex::new(r"详细|具体|清单|逐项|逐条|列出|经过|复盘|交接|操作步骤|如何|怎么(?:用|做|测|验|登|操作|复现|部署|发布)|验证过程|测试报告|验收|教程|手把手").unwrap();
    if !status.is_match(q) || detail.is_match(q) {
        return;
    }
    match ctx.audience {
        Some(Audience::Report) => {
            let list = Regex::new(r"^\s*(?:[-+*•]\s+|\d+[.、)]\s*)").unwrap();
            let bullets = draft.lines().filter(|line| list.is_match(line)).count();
            let sections = draft
                .lines()
                .filter(|line| {
                    let l = line.trim();
                    l.starts_with('#')
                        || (l.starts_with("**") && l.ends_with("**") && l.chars().count() <= 20)
                })
                .count();
            if (bullets >= 5 && sections >= 2) || bullets >= 8 {
                ids.push("IM17");
            }
        }
        Some(Audience::Message) | None => {
            let steps = Regex::new(r"先点|再点|点击|点开|打开|输入|扫码|扫描|勾选|选择|填入|输错|试下|试一下|试试|测下|测一下|登下|跑一遍|操作一次").unwrap();
            let actions = steps.find_iter(draft).count();
            let asks = Regex::new(r"你.{0,12}(?:试|测|点|登)|帮忙|麻烦|试下|试试|测下|登下|跑一遍")
                .unwrap();
            if actions >= 3 && asks.is_match(draft) {
                ids.push("IM18");
            }
        }
    }
}

pub fn findings(ctx: &Context, draft: &str, n: usize) -> Vec<&'static str> {
    let hedge = Regex::new(HEDGES).unwrap();
    let mut ids = Vec::new();
    check_summary(ctx, draft, &hedge, &mut ids);
    conversation_advice(ctx, draft, &mut ids);
    check_turn(ctx, draft, &mut ids);
    check_audience(ctx, draft, &mut ids);
    if lost_qualifier(&ctx.previous, draft, &hedge) {
        ids.push("IM6");
    }
    if scope_creep(&ctx.question, draft, n) {
        ids.push("IM7");
    }
    let limited = Regex::new("没查到|查不到|没看到|看不到|没有记录|没记录|没进过|没收到|没有收到|没报错|没有报错|零星|几乎|只看到|只查到").unwrap();
    let absolute = Regex::new("所以.{0,60}(?:不是|就是|肯定|一定|都没|没在|没有人)|(?:说明|证明|因此|肯定|一定).{0,30}(?:完全正常|没问题|没有问题|没发|没报|没用|都没|没有人|没断|没有异常|没故障|没有故障)").unwrap();
    if limited.is_match(draft)
        && draft
            .split(['。', '！', '\n', '？', '?'])
            .any(|s| absolute.is_match(s) && !hedge.is_match(s))
    {
        ids.push("IM8");
    }
    ids
}

/// 单独拿哪一行出来也会命中，就是哪一行（从 1 数）。说的是整条时没有行号。
pub fn line_of(
    ctx: &Context,
    history: &[String],
    draft: &str,
    id: &str,
    what: Option<&str>,
) -> Option<usize> {
    if !matches!(
        id,
        "IM6" | "IM8" | "IM10" | "IM12" | "IM13" | "IM14" | "IM15" | "IM16"
    ) {
        return None;
    }
    let hits = |line: &str| match what {
        None => findings(ctx, line, crate::text::han_count(line)).contains(&id),
        Some(w) => in_context(ctx, history, line)
            .iter()
            .any(|(i, x)| *i == id && x == w),
    };
    let mut lines = draft
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && hits(l))
        .map(|(i, _)| i + 1);
    if id == "IM14" || what.is_some_and(|w| w.ends_with("结尾")) {
        lines.last()
    } else {
        lines.next()
    }
}

/// 链接不算写法，也不算字数。后面直接接中文时，中文留下。
fn without_links(text: &str) -> String {
    Regex::new(r"https?://[^\s\p{Han}，。；！？、）】」]+")
        .unwrap()
        .replace_all(text, "")
        .into_owned()
}

fn size(text: &str) -> usize {
    without_links(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .count()
}

fn paragraphs(text: &str) -> usize {
    text.lines().filter(|l| !l.trim().is_empty()).count()
}

fn median(mut v: Vec<usize>) -> usize {
    v.sort_unstable();
    v[v.len() / 2]
}

/// 去掉开头的 @人，留下真正的开头。
fn body(text: &str) -> &str {
    let mut s = text.trim();
    while s.starts_with('@') {
        match s.find(char::is_whitespace) {
            Some(i) => s = s[i..].trim_start(),
            None => return "",
        }
    }
    s
}

fn plain(s: &str) -> Vec<char> {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 上一稿里并列的事项：顿号隔开的三项以上，或者清单的每一行。
fn listed(text: &str) -> Vec<String> {
    let bullet = Regex::new(r"^\s*(?:[-*•]|\d+[.、)）])\s*").unwrap();
    let tail = Regex::new(
        r"(?:这|那)?(?:几|[两二三四五六七八九十\d]+)(?:件事|件|项|个|样|条)(?:事情|事)?$|等等?$",
    )
    .unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        if bullet.is_match(line) {
            out.push(bullet.replace(line, "").trim().to_string());
            continue;
        }
        for clause in line.split(['，', '。', '！', '？', '；', '：', ',', '?']) {
            if clause.matches('、').count() < 2 {
                continue;
            }
            for item in clause.split('、') {
                let item = tail.replace(item.trim(), "");
                let item = item.trim_start_matches(['那', '把', '和', '及']).trim();
                out.push(item.to_string());
            }
        }
    }
    out.retain(|s| plain(s).len() >= 2);
    out
}

fn dropped(previous: &str, draft: &str) -> Vec<String> {
    let now = pairs(draft);
    let iso = Regex::new(r"(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])").unwrap();
    // Only inherit the month inside a contiguous list ending in 日 or 号.
    let natural = Regex::new(
        r"([0-9]{1,2})[ \t]*月[ \t]*((?:[0-9]{1,2}[ \t]*[日号]?[ \t]*(?:、|和|及|与|,|，)[ \t]*)*[0-9]{1,2})[ \t]*[日号]",
    ).unwrap();
    let day = Regex::new("[0-9]{1,2}").unwrap();
    let mut dates = HashSet::new();
    for cap in natural.captures_iter(draft) {
        for part in day.find_iter(&cap[2]) {
            dates.insert((
                cap[1].trim_start_matches('0').to_owned(),
                part.as_str().trim_start_matches('0').to_owned(),
            ));
        }
    }
    listed(previous)
        .into_iter()
        .filter(|item| {
            if let Some(cap) = iso.captures(item) {
                let normalized = (
                    cap[1].trim_start_matches('0').to_owned(),
                    cap[2].trim_start_matches('0').to_string(),
                );
                return !draft.contains(&cap[0]) && !dates.contains(&normalized);
            }
            let want = pairs(item);
            want.intersection(&now).count() * 2 < want.len()
        })
        .collect()
}

// A reaction alone is normal. Flag the transition into a work request, not the word.
fn chat_register(draft: &str, own: &[String], found: &mut Vec<(&'static str, String)>) {
    let msg = body(draft);
    let reaction = Regex::new(
        r"^(?:太好了|太棒了|真不错|太赞了|这下放心了|[^。！？\n]{1,16}[，,]这个好)[，,。！!\s]+",
    )
    .unwrap();
    let task = Regex::new(r"你.{0,16}(?:查|改|看|发|处理|确认)|(?:接着|先|继续|麻烦).{0,12}(?:查|看|处理|确认)|包括.{0,60}[吗么？?]").unwrap();
    if reaction
        .find(msg)
        .is_some_and(|m| task.is_match(&msg[m.end()..]))
    {
        found.push(("IM12", "评价后紧接工作追问或指派".into()));
    }

    let dates = Regex::new(r"(?:0[1-9]|1[0-2])-(?:0[1-9]|[12][0-9]|3[01])").unwrap();
    if msg.contains(['？', '?', '吗', '么'])
        && !msg.contains(['`', '/'])
        && dates.find_iter(msg).take(3).count() == 3
    {
        found.push(("IM13", "追问里连续列出多个月日编号".into()));
    }

    let contact = Regex::new(r"(?:马上|立刻|及时|随时|直接|第一时间)(?:喊|叫|敲|找|联系|通知|告诉|跟|给|提醒)(?:我|我们)(?:说一声|反馈|发消息|一下|一声|说下)?$").unwrap();
    let end = msg.trim_end_matches(|c: char| !c.is_alphanumeric());
    let last = end
        .rsplit(['。', '！', '？', '，', ',', '\n', '?', '!', '；'])
        .next()
        .unwrap_or("")
        .trim();
    if contact.is_match(last)
        && own
            .iter()
            .rev()
            .take(30)
            .filter(|s| body(s).contains(last))
            .take(2)
            .count()
            == 2
    {
        found.push(("IM14", "本人前面至少两条已经用过相同的联系提醒".into()));
    }
}

// Only infer a lost replacement from a positive commitment to deliver.
// Generic words like “生成” may refer to something else the recipient supplies.
fn lost_replacement(old: &str, draft: &str) -> bool {
    if old.is_empty() {
        return false;
    }
    let promise = Regex::new(r"(?:我们?(?:会|来|再|先)?|先)?(?:换|更换|重新做|重新生成)(?:成)?(?:一?[份个套张条把支批件版])?新").unwrap();
    let delivery = Regex::new(r"(?:加密|发给你|发你|给你|寄给|寄出|送到|交给|交付)").unwrap();
    let retained = Regex::new(r"新|更换|替换|重做|重签|另做|另开|再做一份|轮换").unwrap();
    let uncertain =
        Regex::new(r"不|没|别|是否|可以吗|如果|要是|可能|建议|想问|商量|吗|么|[?？]").unwrap();
    old.split(['。', '！', '；', ';', '\n']).any(|s| {
        !uncertain.is_match(s)
            && promise
                .find(s)
                .is_some_and(|m| delivery.is_match(&s[m.end()..]))
    }) && delivery.is_match(draft)
        && !retained.is_match(draft)
}

/// 和前后几条放在一起才看得出来的问题。history 是本人已发的，从旧到新。
pub fn in_context(ctx: &Context, history: &[String], draft: &str) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    let recent = if ctx.own.is_empty() {
        history
    } else {
        &ctx.own
    };
    if !matches!(ctx.audience, Some(Audience::Report)) && crate::conversation::advise(recent, draft)
    {
        found.push((
            "IM29",
            "复核这轮是否已经应过，是否真的需要再报进度或承诺通知".into(),
        ));
    }
    chat_register(
        draft,
        if ctx.own.is_empty() {
            history
        } else {
            &ctx.own
        },
        &mut found,
    );
    let others: Vec<&String> = ctx.others.iter().filter(|s| size(s) > 0).collect();
    if others.len() >= 5 {
        let (n, usual) = (
            size(draft),
            median(others.iter().map(|s| size(s)).collect()),
        );
        let (p, usual_p) = (
            paragraphs(draft),
            median(others.iter().map(|s| paragraphs(s)).collect()),
        );
        if n > (usual * 4).max(60) {
            found.push(("IM9", format!("这条 {n} 字，别人平时约 {usual} 字")));
        } else if p >= 3 && p >= usual_p * 3 {
            found.push(("IM9", format!("这条 {p} 段，别人平时 {usual_p} 段")));
        }
    }

    // 短句的开头结尾本来就容易一样，只比说了一段话的那几条。
    // 几条都把链接放在最前面，不等于用同一句开头。
    let long = |s: &str| plain(body(s)).len() >= 20;
    let said = &without_links(draft);
    if long(said) {
        let texts: Vec<String> = history
            .iter()
            .rev()
            .take(10)
            .map(|s| without_links(s))
            .collect();
        let recent: Vec<&str> = texts
            .iter()
            .map(String::as_str)
            .filter(|s| long(s))
            .collect();
        let open = |s: &str| plain(body(s)).into_iter().take(4).collect::<String>();
        let close = |s: &str| {
            let c = plain(s);
            c[c.len() - 4..].iter().collect::<String>()
        };
        let (a, z) = (open(said), close(said));
        let same = |f: &dyn Fn(&str) -> bool| recent.iter().filter(|s| f(s)).count();
        if same(&|s| open(s) == a) >= 2 {
            found.push(("IM10", format!("又用「{a}」开头")));
        } else if same(&|s| close(s) == z) >= 2 {
            found.push(("IM10", format!("又用「{z}」结尾")));
        } else if paragraphs(said) >= 3 && same(&|s| paragraphs(s) >= 3) >= 2 {
            found.push(("IM10", "最近几条都分成三段以上".into()));
        }
    }

    for (index, group) in ctx.required_terms.iter().enumerate() {
        if !group.iter().any(|term| draft.contains(term.trim())) {
            found.push(("IM11", format!("未找到第 {} 组必要说法", index + 1)));
        }
    }
    if lost_replacement(&ctx.previous, draft) {
        found.push(("IM11", "原稿说要换新，改稿可能只留了交付方式".into()));
    }
    let lost = dropped(&ctx.previous, draft);
    if !lost.is_empty() {
        found.push(("IM11", format!("比上一稿少了：{}", lost.join("、"))));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hits_name_their_own_line() {
        let ctx = Context {
            sources: vec!["可能是服务端缓存没有刷新".into()],
            ..Context::default()
        };
        let draft = "哈哈\n\n先看下这个\n服务端缓存没有刷新";
        assert_eq!(line_of(&ctx, &[], draft, "IM15", None), Some(4));
        assert_eq!(line_of(&ctx, &[], draft, "IM7", None), None);
        let old = vec![
            "这个接口今天已经改好了，你们可以重新试一次，弄好了群里说".to_string(),
            "后台那边的配置也已经补上了，刷新页面就能看到，弄好了群里说".to_string(),
        ];
        let new = "刚才那两个地址都换掉了\n旧的先留到周五再删，免得有人还在用，弄好了群里说";
        let found = in_context(&Context::default(), &old, new);
        assert_eq!(found[0].0, "IM10");
        assert_eq!(
            line_of(&Context::default(), &old, new, "IM10", Some(&found[0].1)),
            Some(2)
        );
    }
    fn check(q: &str, old: &str, new: &str) -> Vec<&'static str> {
        findings(
            &Context {
                question: q.into(),
                previous: old.into(),
                ..Context::default()
            },
            new,
            crate::text::han_count(new),
        )
    }
    #[test]
    fn qualifiers_follow_the_claim() {
        for (old, new) in [
            ("客户端大概没有提交", "客户端一直没有提交"),
            ("可能超时了", "超时了"),
            ("未确认是否上线", "已经上线"),
            ("初步判断，服务端没收到请求", "服务端没收到请求"),
            ("我猜，代理没转发", "代理没转发"),
            ("估计网关没转发", "网关没转发，可能需要重试"),
            ("旧的采集程序大概没往测试环境发", "那套旧的采集程序一直没发"),
        ] {
            assert!(check("", old, new).contains(&"IM6"), "{old} => {new}");
        }
        assert!(check("", "客户端可能未提交", "客户端大概未提交").is_empty());
        assert!(check("", "可能是缓存", "地址没变").is_empty());
        assert!(check("", "未确认是否上线", "是否上线还要查").is_empty());
        assert!(check("", "网关可能没转发", "我猜，网关没转发").is_empty());
        assert!(check("", "客户端可能未提交", "客户端是否提交还没确认").is_empty());
    }
    #[test]
    fn preserve_scope_and_check_pending_work() {
        let ctx = Context {
            sources: vec![
                "日志里没有发现重复记录，库还没查".into(),
                "可能是服务端缓存没有刷新".into(),
            ],
            assignments: vec!["核对本周出库明细".into()],
            ..Context::default()
        };
        let hit = |text: &str, id: &str| findings(&ctx, text, 10).contains(&id);
        assert!(hit("没有发现重复记录", "IM15"));
        assert!(hit("服务端缓存没有刷新", "IM15"));
        assert!(!hit("只查了日志，没有发现重复记录", "IM15"));
        assert!(!hit("服务端缓存可能没有刷新", "IM15"));
        assert!(hit("麻烦核对本周出库明细", "IM16"));
        assert!(!hit("不用再核对本周出库明细", "IM16"));
        assert!(!hit("麻烦看下下个月的排班", "IM16"));
    }
    #[test]
    fn short_claims_keep_their_scope() {
        let question = "文件丢失的可能性很大，暂时无法判断";
        assert!(check(question, "", "那份文件（旧版）丢了").contains(&"IM15"));
        for s in [
            "文件可能丢了",
            "先按文件丢失处理",
            "证件丢了",
            "文件有没有丢还不清楚",
        ] {
            assert!(!check(question, "", s).contains(&"IM15"), "{s}");
        }
    }
    #[test]
    fn already_waiting() {
        let q = "我等你通知，时间定了叫我就行";
        let reply = "定了我叫你，先别印。样张给我一份";
        let hit = |q: &str, s: &str, audience| {
            let mut ids = vec![];
            check_audience(
                &Context {
                    question: q.into(),
                    audience,
                    ..Context::default()
                },
                s,
                &mut ids,
            );
            ids.contains(&"IM19")
        };
        assert!(hit(q, reply, None));
        assert!(hit(
            "定好通知我",
            "到时通知你，先别提交",
            Some(Audience::Message)
        ));
        assert!(!hit(q, reply, Some(Audience::Report)));
        for other in [
            "",
            "不等你通知了",
            "我等你通知？",
            "我现在就送印",
            "定了叫我，再确认下",
        ] {
            assert!(!hit(other, reply, None));
        }
        for draft in [
            "定了我叫你",
            "样张给我一份",
            "先别印，定了我叫你，页码错了",
            "定了叫你，先别印旧版",
        ] {
            assert!(!hit(q, draft, None));
        }
    }

    #[test]
    fn shared_context_is_not_a_script() {
        let advice = |q: &str, draft: &str| {
            let mut ids = vec![];
            conversation_advice(
                &Context {
                    question: q.into(),
                    ..Context::default()
                },
                draft,
                &mut ids,
            );
            ids
        };
        let q = "两个入口已经更新了，按约定做的。旧账号还没单独测过";
        assert!(brief(q).contains("不回"));
        assert!(brief("@甲 麻烦用两种账号各试一下。\n@乙 按表填就行").contains("核实"));
        assert!(brief("@甲 我来改。\n@乙 你等我消息就行").contains("每个人"));
        assert!(brief("麻烦补测下，列出步骤").contains("接手"));
        assert_eq!(
            advice(q, "@同事 方案看了，内容没问题，和商量的一样。还差旧账号"),
            ["IM26"]
        );
        assert_eq!(advice("", "同事在线，给 TA 发下链接，TA 等着用"), ["IM27"]);
        assert_eq!(
            advice(
                "网页和小程序都要支持，做好跟设计说一声",
                "照你说的来，网页和小程序都会支持，做好告诉设计"
            ),
            ["IM28"]
        );
        for s in [
            "好，我去测这两种",
            "有一处不一致，其他没问题",
            "看了，没问题，数量不一致",
            "把 DATA 和 META 发我",
            "给 TA 发一下",
            "重试时会重复扣款，先别开",
        ] {
            assert!(advice(q, s).is_empty(), "{s}");
        }
        assert!(advice("请逐项确认", "看过了，没问题，和约定一致").is_empty());
    }

    #[test]
    fn drafting_advice_keeps_required_detail() {
        assert!(brief("帮我改下，列出步骤").contains("接手"));
        assert!(brief("可以帮我打印吗").contains("卡住"));
        assert!(brief("补上单位就行").contains("生效"));
        assert!(!brief("私密原文").contains("私密原文"));
        let review = |q: &str, s: &str| {
            let mut ids = vec![];
            check_turn(
                &Context {
                    question: q.into(),
                    ..Context::default()
                },
                s,
                &mut ids,
            );
            ids
        };
        let q = "能帮我导出发票吗";
        let echo = "我导出不了，后台没权限，你能导出了发过去么";
        assert_eq!(review(q, echo), ["IM24"]);
        assert!(review(q, "我没权限，能帮我开下么").is_empty());
        assert!(review(q, "导出不了，我没权限，你能确认下账号么").is_empty());
        assert!(review("我来接手，怎么操作", echo).is_empty());
        let long = "改在文档第二章，基于 a1b2c3d，跑了两个用例，未发布";
        assert_eq!(review("改一下标题就好", long), ["IM25"]);
        assert!(review("改一下标题就好，基于哪个提交", long).is_empty());
        assert!(review("改一下就行", "改在第二章，全文还没校对").is_empty());
        assert!(review("", long).is_empty());
    }

    #[test]
    fn distinguish_question_from_handoff() {
        let cases = [
            (
                "IM20",
                "可以帮我开通账号么",
                "得你来开，我没权限。先填表，再提交，直接把结果发过去",
                "我没权限，能帮我开下么",
            ),
            (
                "IM21",
                "预览发了么？",
                "发了，分支里有两个提交。改了什么：增加头像",
                "发了，我查下为什么还是旧版",
            ),
            (
                "IM22",
                "少了一个入口吗？",
                "少一个，不急，最后做就行。首页还差两项",
                "对，预览少了搜索",
            ),
            (
                "IM23",
                "把这行加进去就好",
                "加了，见第二节，没编译。你点下能不能打开",
                "加好了，见第二节，还没编译",
            ),
        ];
        for (id, q, long, short) in cases {
            let hit = |q: &str, d: &str, audience| {
                let mut ids = vec![];
                check_turn(
                    &Context {
                        question: q.into(),
                        audience,
                        ..Context::default()
                    },
                    d,
                    &mut ids,
                );
                ids.contains(&id)
            };
            assert!(hit(q, long, Some(Audience::Message)), "{id}");
            assert!(!hit("", long, None));
            assert!(!hit(q, short, None));
            assert!(!hit(q, long, Some(Audience::Report)));
            assert!(!hit(&format!("{q} 请列出交接步骤"), long, None));
        }
    }

    #[test]
    fn audience_matters() {
        let list = "已提交\n**修改内容**\n- 配置\n- 目录\n- 页面\n**验证**\n- 标题\n- 页脚";
        let tutorial = "改完了，你打开设置，点击同步，再点确认试下";
        let hit = |q: &str, s: &str, audience| {
            let mut ids = vec![];
            check_audience(
                &Context {
                    question: q.into(),
                    audience,
                    ..Context::default()
                },
                s,
                &mut ids,
            );
            ids
        };
        assert_eq!(hit("提交没", list, Some(Audience::Report)), ["IM17"]);
        assert!(hit("提交没", list, Some(Audience::Message)).is_empty());
        assert!(hit("提交没，列出验证清单", list, Some(Audience::Report)).is_empty());
        assert_eq!(hit("改完了吗", tutorial, None), ["IM18"]);
        assert!(hit("改完了吗，怎么验", tutorial, None).is_empty());
        assert!(hit("改完了吗", "改完了，线上还没发", None).is_empty());
        assert!(hit("", tutorial, None).is_empty());
    }
    #[test]
    fn only_narrow_questions() {
        let answer = format!(
            "有 count_all，另外还带 count_left 和 count_used。{}",
            "还有几个字段。".repeat(10)
        );
        assert!(check("有没有总次数", "", &answer).contains(&"IM7"));
        assert!(check("有没有总次数？列出所有字段", "", &answer).is_empty());
        assert!(check("有没有总次数", "", "有 count_all，包含免费次数").is_empty());
        assert!(check("", "", "没有记录，所以一定没发").contains(&"IM8"));
        assert!(check("", "", "没有记录，还不能确定是否发送").is_empty());
    }
    fn seen(
        others: &[&str],
        old: &str,
        history: &[&str],
        new: &str,
    ) -> Vec<(&'static str, String)> {
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let ctx = Context {
            previous: old.into(),
            others: own(others),
            ..Context::default()
        };
        in_context(&ctx, &own(history), new)
    }
    #[test]
    fn register_depends_on_context() {
        let hit = |draft: &str, id: &str| seen(&[], "", &[], draft).iter().any(|item| item.0 == id);
        assert!(hit("@同事 太好了。你查过那批记录吗？", "IM12"));
        assert!(hit("时间够用，这个好。那就你来改", "IM12"));
        assert!(!hit("太好了！终于能一起吃饭了", "IM12"));
        assert!(!hit("你查过那批记录吗？", "IM12"));
        assert!(hit("有 03-02、03-08、03-21 三天的数据么", "IM13"));
        assert!(!hit("三月2号、8号和21号有数据么", "IM13"));
        assert!(!hit("归档日期 03-02、03-08、03-21", "IM13"));
        let end = "打不开随时找我";
        let ctx = Context {
            own: vec![
                format!("导出了，{end}。先别删原件"),
                format!("再试一次，{end}"),
            ],
            ..Context::default()
        };
        assert!(in_context(&ctx, &[], &format!("文件已发，{end}。"))
            .iter()
            .any(|i| i.0 == "IM14"));
        assert!(seen(&[], "", &[end], end).is_empty());
        assert!(in_context(&ctx, &[], "文件已发").is_empty());
    }
    #[test]
    fn length_next_to_the_others() {
        let group = ["好的", "我看下", "线上还有吗", "测试环境可以了", "行"];
        assert_eq!(seen(&group, "", &[], &"字".repeat(61))[0].0, "IM9");
        assert!(seen(&group, "", &[], &"字".repeat(60)).is_empty());
        assert!(seen(&group[1..], "", &[], &"字".repeat(200)).is_empty());
        let link = format!("看这个 https://example.com/{}", "a".repeat(200));
        assert!(seen(&group, "", &[], &link).is_empty());
        assert_eq!(
            seen(&group, "", &[], "改好了\n\n先别切\n\n等我")[0].0,
            "IM9"
        );
        let long = "字".repeat(80);
        assert!(seen(&[long.as_str(); 5], "", &[], &"字".repeat(200)).is_empty());
    }
    #[test]
    fn same_shape_again() {
        let a = "@小陈 这边查过了导出的接口已经恢复，下午三点再看一次数据";
        let b = "这边查过了登录失败是证书到期，换完证书就能正常登录";
        let c = "@小王 这边查过了订单没有重复扣款，第二笔是昨天的那一单";
        assert_eq!(seen(&[], "", &[a, b], c)[0].0, "IM10");
        assert!(seen(&[], "", &[a], c).is_empty());
        assert!(seen(&[], "", &["好的", "好的"], "好的").is_empty());
        let l = |n: u8, w: &str| format!("https://example.com/pull/{n}\n{w}");
        let (l1, l2) = (
            l(1, "登录那块昨天已经合进去了，你那边拉一下看看效果"),
            l(2, "接口说明都补上了，字段也写全了，前端照着接就行"),
        );
        assert!(seen(
            &[],
            "",
            &[&l1, &l2],
            &l(3, "排期表更新过了，你负责的两项看看日期对不对")
        )
        .is_empty());
        assert_eq!(
            seen(&[], "", &[&l(4, a), &l(5, b)], &l(6, c))[0],
            ("IM10", "又用「这边查过」开头".to_string())
        );
        let shape =
            |w: &str| format!("{w}今天已经发到测试环境\n\n正式环境还没有切换\n\n切之前告诉你");
        let old = [shape("导出"), shape("登录")];
        let old: Vec<&str> = old.iter().map(String::as_str).collect();
        assert_eq!(
            seen(&[], "", &old, &shape("支付").replace("告诉你", "群里说"))[0].0,
            "IM10"
        );
    }
    #[test]
    fn dates_survive_conversational_edits() {
        let old = "核对 03-02、03-18、04-21 这三天吗？";
        assert!(dropped(old, "3月2号、18号和4月21号核对了吗").is_empty());
        assert_eq!(dropped(old, "3月2号、19号和4月21号核对了吗"), ["03-18"]);
    }
    #[test]
    fn shared_month_and_day_suffix() {
        let old = "核对 03-02、03-14、03-20、03-21 这几天。";
        for draft in [
            "3 月 2、14、20、21 日的记录都核对了么？",
            "03月02、14、20和21号",
            "3月2号、14日、20号及21号",
        ] {
            assert!(seen(&[], old, &[], draft).is_empty(), "{draft}");
        }
        assert_eq!(dropped(old, "3 月 2、14、21 日"), ["03-20"]);
        assert_eq!(dropped(old, "3月2、14日和4月20日，3月21日"), ["03-20"]);
        assert_eq!(dropped(old, "3月2、14、21日。后来又提到20日"), ["03-20"]);
        assert_eq!(dropped(old, "3月2、14、21日，另有20件"), ["03-20"]);
        assert!(dropped("核对 03-02、03-14、04-20、04-21", "3月2、14日和4月20、21日").is_empty());
    }

    #[test]
    fn required_alternatives() {
        let ctx: Context =
            serde_json::from_str(r#"{"required_terms":[["新样张","新版样张"],["盖章","盖好章"]]}"#)
                .unwrap();
        assert!(in_context(&ctx, &[], "新版样张盖好章了").is_empty());
        assert_eq!(
            in_context(&ctx, &[], "样张盖章了"),
            [("IM11", "未找到第 1 组必要说法".into())]
        );
        assert_eq!(in_context(&ctx, &[], "寄出了").len(), 2);
    }

    #[test]
    fn preserve_replacement_before_delivery() {
        assert!(lost_replacement("我换一份新的，加密后发给你", "加密后发你"));
        assert!(!lost_replacement("要我换个新的寄给你吗？", "我寄给你"));
        let old = "样张我会换一份新的加密给你，你把地址发我";
        assert!(lost_replacement(old, "你发下地址，我加密完给你"));
        assert!(lost_replacement("我换个新的寄给你", "我寄给你"));
        for kept in ["新那份我加密发你", "我更换后寄给你", "我重新做一份交给你"]
        {
            assert!(!lost_replacement(old, kept));
        }
        for other in ["不用换新的，直接寄给你", "换新的么？", "我会加密发你", ""]
        {
            assert!(!lost_replacement(other, "我加密给你"));
        }
    }

    #[test]
    fn items_are_not_dropped_to_pass() {
        let old = "那改密码、换总钥匙、清旧门禁卡这几件，你那边还能做么？";
        let found = seen(&[], old, &[], "那改密码和换总钥匙，你那边还能做么？");
        assert_eq!(found, [("IM11", "比上一稿少了：清旧门禁卡".to_string())]);
        let kept = "密码要改，总钥匙也换一把。\n旧门禁卡能顺手清掉么？";
        assert!(seen(&[], old, &[], kept).is_empty());
        assert!(seen(
            &[],
            "1. 导出接口\n2. 登录页面",
            &[],
            "导出接口和登录页面都好了"
        )
        .is_empty());
        assert!(seen(&[], "", &[], "改密码和换总钥匙").is_empty());
    }
}
