//! A local writing hint, never an authorization, a send decision or an instruction
//! to ignore a pending task. Only fixed strings may leave the detector.
use regex::Regex;
use serde::Deserialize;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    Owner,
    Peer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    role: Speaker,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Conversation {
    messages: Vec<Turn>,
    #[serde(default)]
    proactive: bool,
    #[serde(default)]
    group: bool,
}

fn matches(s: &str, pattern: &str) -> bool {
    Regex::new(pattern).unwrap().is_match(s)
}

fn question(s: &str) -> bool {
    matches(s, "怎么|什么|能否|能不能|要不要|多少|哪[个些里]|多久|是否|什么时候|[?？吗么]|好了没|有进展|到哪了|弄完没")
}

fn ack(s: &str) -> bool {
    matches(
        s,
        r"^(行|好|嗯|收到|我来|我先|我看|我查|我去|我在|正在|已经开始|开始处理)",
    )
}

fn confirmed(s: &str) -> bool {
    s.chars().count() <= 26
        && !question(s)
        && matches(
            s,
            r"^(?:好[的吧]?|可以|同意|对[的]?|没错|嗯+|行|都要|也要|也一起|一起[吧啊]?|都[做加算]|就这样|照旧|按.{1,10}来)[\s，,。！!]*(?:也?按.{1,12}来|都要|也?一起|就这样|可以|都算上)?[\s，,。！!]*$",
        )
}

const VERIFY: &str = "先核对刚才说的进度。说早了就更正实际状态，别用沉默掩盖误解。状态没变且没新问题、风险或待协助事项，就继续做。";
const CONTINUE: &str =
    "对方刚确认范围。继续办，不用再应声报进度。还有问题、风险或要他处理的阻碍才说。";
const ACKED: &str =
    "已经应过，后续只说新结果、必要风险或待确认的事。准备做别写成已经动手，前面说早了要更正。";
const DONE: &str = "对方说这件事已解决。核对还有没有未答的问题，没有就不回。";
const TASK: &str =
    "新任务费时且没人接手时先简短应声。能直接答就答，必要的确认尽量一起问，保留风险。";
const RESULT: &str = "对方在追问，直答进度或卡点。需要他做什么就说清，别编时间或结果。";
const OFFER: &str = "对方还没说具体需求，先问要做什么，别先承诺。";
const GROUP: &str = "先看谁已接手、谁还等你回答。没新内容可不回，别重复分工或替别人答应。";

pub fn brief_json(input: &str) -> Result<&'static str, String> {
    let c: Conversation = serde_json::from_str(input)
        .map_err(|_| "请按时间顺序传入 messages，每条包含 role（owner 或 peer）和 text")?;
    let turns: Vec<_> = c
        .messages
        .iter()
        .rev()
        .filter(|t| !t.text.trim().is_empty())
        .take(32)
        .collect();
    let last = turns.first().ok_or("messages 不能为空")?;
    let own: Vec<_> = turns
        .iter()
        .filter(|t| t.role == Speaker::Owner)
        .take(5)
        .map(|t| t.text.trim())
        .collect();
    let q = last.text.trim();
    let previous = own.first().copied().unwrap_or("");
    let incoming = turns
        .iter()
        .take_while(|t| t.role == Speaker::Peer)
        .map(|t| t.text.trim())
        .collect::<Vec<_>>();
    let prompt = incoming
        .iter()
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let hint = if c.proactive || last.role == Speaker::Owner {
        if ack(previous) { ACKED } else { crate::chat::PROACTIVE }
    } else if c.group {
        // An answer by a different member must never settle a group question.
        if question(q) || matches(q,"麻烦|请你|帮我") { crate::chat::brief(q) } else { GROUP }
    } else if matches(q, "找到[了啦]|解决了|不用了|不用查了|不用弄了|我自己搞定了") && !question(&prompt) {
        DONE
    } else if matches(&prompt,"进度|怎么样了|到哪了|还要多久|卡在哪|好[了没][吗么]?|做完没|搞定没|处理完没|有结果|什么情况") && question(&prompt) {
        RESULT
    } else if matches(&prompt, "还有|另外|再帮|通知我|告诉我|跟我说|回我|需要确认|别忘|等你|确认一下|记得|发给我|发我|请回复") {
        crate::chat::brief(&prompt)
    } else if incoming.iter().all(|s| confirmed(s)) && matches(previous, "开始.{0,8}了|已经|已发|已提交|已上线|已完成|在做了|在跑了|正在|做好了|弄好了|发过了") {
        VERIFY
    } else if confirmed(q) && incoming.iter().all(|s| confirmed(s)) && question(previous) {
        CONTINUE
    } else if question(&prompt) && matches(q,"干个活|帮个忙|问个事|帮我个忙|接个活") && q.chars().count()<22 && incoming.len()==1 {
        OFFER
    } else if question(&prompt) {
        crate::chat::brief(&prompt)
    } else if matches(q,"帮我|麻烦|能帮|请你|复制到|迁移到|查一下|处理下|导出|整理一下|改一下") {
        TASK
    } else if !previous.is_empty() && ack(previous) && confirmed(q) {
        ACKED
    } else {
        crate::chat::brief(&prompt)
    };
    Ok(hint)
}

pub fn advise(own: &[String], draft: &str) -> bool {
    let repeated = own.iter().rev().take(4).filter(|s| ack(s.trim())).count() >= 2;
    (repeated
        && ack(draft.trim())
        && !question(draft)
        && matches(
            draft,
            "在处理|开始|先看|先查|还没|等下|弄完|做好|搞完|跟你说|告诉你|通知你",
        ))
        || (matches(draft, "卡在|卡了|卡着|还没|没弄完")
            && matches(draft, "完.{0,5}(跟你说|告诉你|通知你|回你|联系你)"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hint(turns: &[(&str, &str)], group: bool) -> &'static str {
        brief_json(&serde_json::json!({"group":group,"messages":turns.iter().map(|(role,text)|serde_json::json!({"role":role,"text":text})).collect::<Vec<_>>()}).to_string()).unwrap()
    }
    #[test]
    fn a_confirmation_is_not_a_new_task() {
        let history = [
            ("peer", "帮我整理一下文件"),
            ("owner", "旧的也要吗"),
            ("peer", "也一起"),
        ];
        assert_eq!(hint(&history, false), CONTINUE);
        assert_ne!(hint(&history, true), CONTINUE);
        assert_eq!(
            hint(
                &[("owner", "开始导入了，周末也算吗"), ("peer", "也要")],
                false
            ),
            VERIFY
        );
        assert_eq!(
            hint(&[("owner", "已经提交"), ("peer", "好")], false),
            VERIFY
        );
        assert_ne!(
            hint(&[("owner", "已经提交"), ("peer", "提交了么？")], false),
            VERIFY
        );
        assert_ne!(hint(&history[2..], false), CONTINUE);
        assert_eq!(hint(&[("owner", "我先看下"), ("peer", "好")], false), ACKED);
        for text in [
            "好，改好通知我",
            "嗯，另外新表也加上",
            "可以，多久能好？",
            "能再确认下吗",
        ] {
            assert_ne!(hint(&[history[1], ("peer", text)], false), CONTINUE);
        }
        assert_ne!(
            hint(&[history[1], ("peer", "价格多少？"), history[2]], false),
            CONTINUE
        );
        assert_eq!(hint(&[("peer", "帮个忙么")], false), OFFER);
        assert_eq!(hint(&[("peer", "帮我导出")], false), TASK);
        assert_eq!(hint(&[("peer", "不用查了")], false), DONE);
        assert_eq!(hint(&[("peer", "进度怎么样了？")], false), RESULT);
    }
    #[test]
    fn advice_is_not_a_veto() {
        let own = vec!["行 我查下".into(), "好 开始了".into()];
        assert!(advise(&own, "行 正在处理"));
        assert!(advise(&[], "卡在审批，弄完通知你"));
        assert!(!advise(&own, "行，这一项也一起做吗？"));
        assert!(!advise(&own, "导出失败，需要你开通访问权限"));
        assert!(brief_json(r#"{"messages":[]}"#).is_err());
    }
}
