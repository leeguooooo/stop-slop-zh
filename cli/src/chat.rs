//! Compare claims within a reply, never across unrelated threads.
use regex::Regex;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Context {
    pub question: String,
    pub previous: String,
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

pub fn findings(ctx: &Context, draft: &str, n: usize) -> Vec<&'static str> {
    let hedge = Regex::new(HEDGES).unwrap();
    let mut ids = Vec::new();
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

#[cfg(test)]
mod tests {
    use super::*;
    fn check(q: &str, old: &str, new: &str) -> Vec<&'static str> {
        findings(
            &Context {
                question: q.into(),
                previous: old.into(),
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
}
