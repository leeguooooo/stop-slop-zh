//! 偏好文件「读过没有」：看 Claude Code 会话记录里最近一次请求实际带了哪些消息。
//!
//! 会话记录逐次写下 api-request：这次发给模型的消息清单，每条用内容哈希表示。偏好正文所在的
//! 那条消息还在清单里，模型就还看得到；压缩、回退、清掉旧的工具结果以后，它会从清单里消失。
//! 只在脚本里读了、没有返回给模型的不算。判断不了一律不算读过。
use regex::{bytes, Regex};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const USAGE: &str = "用法：stop-slop prefs check (--hook | --transcript 会话记录 | --session 会话ID) [--text 正文] <偏好文件>...";
/// 只看会话记录的最后这么多；更早的消息当作不知道内容
const WINDOW: u64 = 256 * 1024 * 1024;
/// 一次请求新增的消息里，没存正文的超过这个数就不猜哪条对应哪段记录
const MAX_UNSTORED: usize = 3;

type Span = (u64, usize);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Read,
    Changed,
    Unread,
}

#[derive(Debug, Serialize)]
struct FileState {
    path: String,
    state: State,
    /// 从哪次请求起模型看得到当前版本；更早写的草稿要重拟
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<String>,
}

#[derive(Debug, Serialize)]
struct Verdict {
    ready: bool,
    /// 正文只是应声，不用先读
    ack: bool,
    files: Vec<FileState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// 只说去看一眼、不带事实和承诺的应声。「在处理」是事实，「马上弄」是承诺，都不算。
fn is_ack(text: &str) -> bool {
    Regex::new(r"^(?:我|我先|我来|先|稍等[，, ]?我?)?(?:看|查)(?:一?下|一看|看)哈?[。.～~]?$|^稍等(?:一?下)?[。.～~]?$")
        .unwrap()
        .is_match(text.trim())
}

fn normalize(s: &str) -> String {
    s.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .trim_end()
        .to_string()
}

fn version(s: &str) -> String {
    let h = s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{h:016x}")
}

// ---------- 差异 ----------

/// 按行比较，返回 (旧起点, 旧行数, 新起点, 新行数)
fn hunks(a: &[&str], b: &[&str]) -> Vec<(usize, usize, usize, usize)> {
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        let (x, y) = (i, j);
        while (i < a.len() || j < b.len()) && !(i < a.len() && j < b.len() && a[i] == b[j]) {
            if j == b.len() || (i < a.len() && lcs[i + 1][j] >= lcs[i][j + 1]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        out.push((x, i - x, y, j - y));
    }
    out
}

/// 写给模型看的差异；改动太大就返回 None，让它重读全文
fn diff(old: &str, new: &str) -> Option<String> {
    let (a, b): (Vec<_>, Vec<_>) = (old.split('\n').collect(), new.split('\n').collect());
    if a.len() * b.len() > 4_000_000 {
        return None;
    }
    let mut body = String::new();
    for (x, n, y, m) in hunks(&a, &b) {
        body += &format!("@@ 旧 {},{n} 新 {},{m}\n", x + 1, y + 1);
        for l in &a[x..x + n] {
            body += &format!("-{l}\n");
        }
        for l in &b[y..y + m] {
            body += &format!("+{l}\n");
        }
    }
    (body.len() * 3 <= new.len() * 2).then(|| {
        format!(
            "[stop-slop 偏好变化 旧={} 新={}]\n{body}[stop-slop 偏好变化结束]",
            version(old),
            version(new)
        )
    })
}

/// 把上下文里看到的差异套到旧版本上；对不上返回 None
fn apply(old: &str, body: &str) -> Option<String> {
    let head = Regex::new(r"^@@ 旧 (\d+),(\d+) 新 \d+,(\d+)$").unwrap();
    let old: Vec<&str> = old.split('\n').collect();
    let (mut out, mut at) = (Vec::new(), 0);
    let mut lines = body.split('\n');
    while let Some(l) = lines.next() {
        if l.is_empty() {
            continue;
        }
        let c = head.captures(l)?;
        let n = |i: usize| c[i].parse::<usize>().ok();
        let (x, del, add) = (n(1)?.checked_sub(1)?, n(2)?, n(3)?);
        out.extend_from_slice(old.get(at..x)?);
        for o in old.get(x..x.checked_add(del)?)? {
            (lines.next()?.strip_prefix('-')? == *o).then_some(())?;
        }
        for _ in 0..add {
            out.push(lines.next()?.strip_prefix('+')?);
        }
        at = x + del;
    }
    out.extend_from_slice(old.get(at..)?);
    Some(out.join("\n"))
}

// ---------- 会话记录 ----------

#[derive(Clone)]
enum Body {
    Unknown,
    /// 请求日志里存了正文
    Stored(Span),
    /// 没存正文，就是这次请求前新写的那几行记录；同批没存正文的消息要一起还在才算
    Lines(Rc<Vec<Span>>, Rc<Vec<usize>>),
}

struct Message {
    first: String,
    body: Body,
}

#[derive(Clone, Default)]
struct Request {
    time: String,
    /// None 表示不知道是哪条消息
    list: Vec<Option<usize>>,
    /// 服务端可能清掉旧的工具结果，只认这次新增的消息
    clears: bool,
}

struct Log {
    file: File,
    messages: Vec<Message>,
    request: Option<Request>,
    /// 提到过偏好文件名的读取记录
    reads: Vec<Span>,
    agent: bool,
}

fn quoted<'a>(line: &'a [u8], key: &str) -> Option<&'a str> {
    let head = &line[..line.len().min(400)];
    let at = head.windows(key.len()).position(|w| w == key.as_bytes())? + key.len();
    let end = line[at..].iter().position(|&c| c == b'"')?;
    std::str::from_utf8(&line[at..at + end]).ok()
}

/// 主会话和子 agent 的上下文是分开的
fn same_thread(source: &str, agent: bool) -> bool {
    if agent {
        source.starts_with("agent:")
    } else {
        source.starts_with("repl_main_thread") || source == "sdk"
    }
}

impl Log {
    fn open(path: &Path, agent: bool, tool: &str, names: &[String]) -> std::io::Result<Log> {
        let mut file = File::open(path)?;
        let skip = file.metadata()?.len().saturating_sub(WINDOW);
        file.seek(SeekFrom::Start(skip))?;
        let mut input = BufReader::with_capacity(1 << 20, file);
        let any = |words: Vec<String>| {
            let alt: Vec<_> = words.iter().map(|w| regex::escape(w)).collect();
            bytes::Regex::new(&alt.join("|")).unwrap()
        };
        let named = any(names.to_vec());
        let compact = any(vec![r#""subtype":"compact_boundary""#.into()]);
        // REPL 里发起的调用没有自己的请求，按写下那段脚本的请求算
        let repl = tool.starts_with("repl_");
        let call = any(vec![if repl {
            r#""name":"REPL""#.into()
        } else {
            format!(r#""id":"{tool}""#)
        }]);
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut messages: Vec<Message> = Vec::new();
        let mut recent: Vec<(String, Request)> = Vec::new();
        let mut pending: Vec<Span> = Vec::new();
        let mut reads = Vec::new();
        let mut drafted = None;
        let (mut at, mut line) = (skip, Vec::new());
        loop {
            line.clear();
            let n = input.read_until(b'\n', &mut line)?;
            if n == 0 {
                break;
            }
            let span = (at, n);
            at += n as u64;
            if line.starts_with(br#"{"type":"api-request-blob""#) {
                if let Some(h) = quoted(&line, r#""hash":""#) {
                    let i = *ids.entry(h.into()).or_insert_with(|| {
                        messages.push(Message {
                            first: String::new(),
                            body: Body::Unknown,
                        });
                        messages.len() - 1
                    });
                    messages[i].body = Body::Stored(span);
                }
                continue;
            }
            if line.starts_with(br#"{"type":"api-request","#) {
                let Ok(v) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                if !same_thread(v["querySource"].as_str().unwrap_or(""), agent) {
                    continue;
                }
                let time = v["timestamp"].as_str().unwrap_or("").to_string();
                let keep = v["keep"].as_u64().unwrap_or(0) as usize;
                let mut list = recent
                    .iter()
                    .find(|(id, _)| Some(id.as_str()) == v["base"].as_str())
                    .map(|(_, r)| r.list.clone())
                    .unwrap_or_default();
                list.resize(keep, None);
                let mut unstored = Vec::new();
                for h in v["tail"].as_array().into_iter().flatten() {
                    let Some(h) = h.as_str() else {
                        list.push(None);
                        continue;
                    };
                    let i = *ids.entry(h.into()).or_insert_with(|| {
                        messages.push(Message {
                            first: String::new(),
                            body: Body::Unknown,
                        });
                        messages.len() - 1
                    });
                    if messages[i].first.is_empty() {
                        messages[i].first = time.clone();
                        if matches!(messages[i].body, Body::Unknown) {
                            unstored.push(i);
                        }
                    }
                    list.push(Some(i));
                }
                if (1..=MAX_UNSTORED).contains(&unstored.len()) {
                    let (lines, all) = (Rc::new(std::mem::take(&mut pending)), Rc::new(unstored));
                    for &i in all.iter() {
                        messages[i].body = Body::Lines(lines.clone(), all.clone());
                    }
                }
                pending.clear();
                let clears = v["params"]["context_management"]["edits"]
                    .as_array()
                    .is_some_and(|e| e.iter().any(|e| e["type"] != "clear_thinking_20251015"));
                if recent.len() == 8 {
                    recent.remove(0);
                }
                let id = v["id"].as_str().unwrap_or("").to_string();
                recent.push((id, Request { time, list, clears }));
                continue;
            }
            pending.push(span);
            if named.is_match(&line) {
                reads.push(span);
            }
            if compact.is_match(&line[..line.len().min(400)]) {
                // 压缩以后还没发过请求，不知道留下了什么
                recent.clear();
                pending.clear();
            } else if !tool.is_empty() && call.is_match(&line) {
                let v: Value = serde_json::from_slice(&line).unwrap_or_default();
                let hit = |b: &Value| {
                    b["type"] == "tool_use" && (b["id"] == tool || repl && b["name"] == "REPL")
                };
                if v["type"] == "assistant"
                    && (v["isVirtual"] != true || !repl)
                    && v["message"]["content"]
                        .as_array()
                        .is_some_and(|c| c.iter().any(hit))
                {
                    drafted = recent.last().map(|(_, r)| r.clone());
                }
            }
        }
        let last = recent.pop().map(|(_, r)| r);
        Ok(Log {
            file: input.into_inner(),
            messages,
            request: drafted.or(last),
            reads,
            agent,
        })
    }

    fn json(&mut self, (at, n): Span) -> Option<Value> {
        let mut b = vec![0; n];
        self.file.seek(SeekFrom::Start(at)).ok()?;
        self.file.read_exact(&mut b).ok()?;
        serde_json::from_slice(&b).ok()
    }

    /// 清单里这条消息的正文；助手自己写的不算
    fn text(&mut self, i: usize, present: &HashSet<usize>) -> Vec<String> {
        match self.messages[i].body.clone() {
            Body::Unknown => Vec::new(),
            Body::Stored(span) => {
                let v = self.json(span).unwrap_or_default();
                if v["message"]["role"] == "assistant" {
                    return Vec::new();
                }
                strings(&v["message"]["content"])
            }
            Body::Lines(lines, all) => {
                if all[0] != i || !all.iter().all(|i| present.contains(i)) {
                    return Vec::new();
                }
                let mut out = Vec::new();
                for &span in lines.iter() {
                    let v = self.json(span).unwrap_or_default();
                    if v["isVirtual"] == true || (v["isSidechain"] == true && !self.agent) {
                        continue;
                    }
                    if v["type"] == "user" {
                        out.extend(strings(&v["message"]["content"]));
                    } else if v["type"] == "attachment" {
                        for r in v["rendered"].as_array().into_iter().flatten() {
                            out.extend(strings(&r["content"]));
                        }
                    }
                }
                out
            }
        }
    }

    /// 读取工具完整读到过的各个版本
    fn versions(&mut self, path: &Path) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for span in self.reads.clone() {
            let v = self.json(span).unwrap_or_default();
            let f = &v["toolUseResult"]["file"];
            let (Some(p), Some(text)) = (f["filePath"].as_str(), f["content"].as_str()) else {
                continue;
            };
            let whole = f["startLine"] == 1 && f["numLines"] == f["totalLines"];
            let text = normalize(text);
            if whole && real(&expand(p)) == real(path) && !text.is_empty() && !out.contains(&text) {
                out.push(text);
            }
        }
        out
    }
}

/// 消息里模型看得到的文字
fn strings(content: &Value) -> Vec<String> {
    match content {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .flat_map(|b| match b["type"].as_str() {
                Some("tool_result") => strings(&b["content"]),
                _ => b["text"].as_str().map(String::from).into_iter().collect(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// 同一段文字在上下文里可能的几种样子：原样、转义过的、带行号的
fn forms(s: &str) -> Vec<String> {
    let html = |s: &str| {
        s.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    };
    let json = |s: &str| {
        let mut out = String::with_capacity(s.len());
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => {}
            }
        }
        out
    };
    let s = s.replace("\r\n", "\n");
    let plain = html(&s);
    let numbered = Regex::new(r"(?m)^ *\d+[\t→]").unwrap();
    let bare = numbered.replace_all(&s, "").into_owned();
    let mut out = vec![json(&s), json(&plain), plain, bare, s];
    out.dedup();
    out
}

/// 从消息里依次找出偏好的版本，返回模型最后看到的版本和从哪次请求起看得到
fn known(
    log: &mut Log,
    path: &Path,
    current: &str,
    changed_at: Option<i64>,
) -> Option<(String, String)> {
    let request = log.request.clone()?;
    let seen = log.versions(path);
    let block = Regex::new(
        r"(?s)\[stop-slop 偏好变化 旧=(\w{16}) 新=(\w{16})\]\n(.*?)\[stop-slop 偏好变化结束\]",
    )
    .unwrap();
    let present: HashSet<usize> = request.list.iter().flatten().copied().collect();
    let mut last: Option<(String, String)> = None;
    for i in request.list.iter().flatten().copied() {
        let first = log.messages[i].first.clone();
        if request.clears && first != request.time {
            continue;
        }
        // 没有完整读取记录时，只有文件在那之后没动过，才能断定看到的就是当前版本
        let untouched = matches!((changed_at, seconds(&first)), (Some(m), Some(t)) if m <= t);
        for text in log.text(i, &present) {
            let forms = forms(&text);
            let found = seen
                .iter()
                .map(String::as_str)
                .chain(untouched.then_some(current))
                .filter(|v| forms.iter().any(|f| f.contains(v)))
                .max_by_key(|v| v.len());
            if let Some(v) = found {
                if last.as_ref().is_none_or(|(k, _)| k != v) {
                    last = Some((v.to_string(), first.clone()));
                }
            }
            for f in &forms {
                for c in block.captures_iter(f) {
                    let next = last
                        .as_ref()
                        .filter(|(k, _)| version(k) == c[1])
                        .and_then(|(k, _)| apply(k, &c[3]))
                        .filter(|n| version(n) == c[2]);
                    if let Some(n) = next {
                        last = Some((n, first.clone()));
                    }
                }
            }
        }
    }
    last
}

/// 2026-01-02T03:04:05.678Z → 秒
fn seconds(t: &str) -> Option<i64> {
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    Some(days * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

// ---------- 命令 ----------

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn expand(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), home()) {
        (Some(rest), Some(h)) => h.join(rest),
        _ => p.into(),
    }
}

fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.into())
}

fn check(
    transcript: &Path,
    agent: bool,
    tool: &str,
    text: Option<&str>,
    files: &[String],
) -> Result<Verdict, String> {
    if text.is_some_and(is_ack) {
        return Ok(Verdict {
            ready: true,
            ack: true,
            files: Vec::new(),
            reason: None,
        });
    }
    let names: Vec<String> = files
        .iter()
        .filter_map(|f| Path::new(f).file_name()?.to_str().map(String::from))
        .collect();
    let mut log = Log::open(transcript, agent, tool, &names)
        .map_err(|e| format!("读不了会话记录，按没读过处理：{e}"))?;
    if log.request.is_none() {
        return Err("会话记录里没有可用的请求日志，判断不了，按没读过处理".into());
    }
    let (mut states, mut changes, mut unread) = (Vec::new(), String::new(), Vec::new());
    for f in files {
        let path = expand(f);
        let bad = |e: String| format!("读不了偏好文件 {f}：{e}");
        let current = normalize(&std::fs::read_to_string(&path).map_err(|e| bad(e.to_string()))?);
        if current.is_empty() {
            return Err(bad("内容是空的".into()));
        }
        let changed_at = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let (state, since) = match known(&mut log, &path, &current, changed_at) {
            Some((v, since)) if v == current => (State::Read, Some(since)),
            Some((v, _)) => match diff(&v, &current) {
                Some(d) => {
                    changes += &format!("\n{f}\n{d}");
                    (State::Changed, None)
                }
                None => (State::Unread, None),
            },
            None => (State::Unread, None),
        };
        if state == State::Unread {
            unread.push(f.as_str());
        }
        states.push(FileState {
            path: f.clone(),
            state,
            since,
        });
    }
    let mut reason = String::new();
    if !unread.is_empty() {
        reason += &format!(
            "先完整读一遍 {}，在脚本里读的要把正文原样返回出来，没返回不算读过。",
            unread.join(" 和 ")
        );
    }
    if !changes.is_empty() {
        reason += "偏好改过，只看下面的变化就行，不用重读全文。";
    }
    if !reason.is_empty() {
        reason += "看完另起一次调用重新拟稿，不要直接重发旧稿。";
        reason += &changes;
    }
    Ok(Verdict {
        ready: reason.is_empty(),
        ack: false,
        files: states,
        reason: (!reason.is_empty()).then_some(reason),
    })
}

fn plain_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn find_session(id: &str) -> Result<PathBuf, String> {
    if !plain_id(id) {
        return Err("会话 ID 格式不对".into());
    }
    let root = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".claude")))
        .ok_or("找不到用户目录")?
        .join("projects");
    std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .filter_map(|d| Some(d.ok()?.path().join(format!("{id}.jsonl"))))
        .find(|p| p.is_file())
        .ok_or_else(|| "找不到这个会话的记录，按没读过处理".into())
}

/// 退出码：0 读过，1 没读过或变了，2 判断不了
pub fn run(args: &[String]) -> Result<bool, String> {
    if args.first().map(String::as_str) != Some("check") {
        return Err(USAGE.into());
    }
    let (mut hook, mut transcript, mut session, mut text) = (false, None, None, None);
    let mut files = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{a} 后面缺内容"));
        match a.as_str() {
            "--hook" => hook = true,
            "--transcript" => transcript = Some(PathBuf::from(value()?)),
            "--session" => session = Some(value()?),
            "--text" => text = Some(value()?),
            s if s.starts_with("--") => return Err(format!("未知参数：{s}\n{USAGE}")),
            _ => files.push(a.clone()),
        }
    }
    let sources = [hook, transcript.is_some(), session.is_some()];
    if files.is_empty() || sources.iter().filter(|s| **s).count() != 1 {
        return Err(USAGE.into());
    }
    let (mut agent, mut tool) = (false, String::new());
    let transcript = if hook {
        let v: Value = serde_json::from_reader(std::io::stdin())
            .map_err(|_| "钩子输入不是合法 JSON，按没读过处理")?;
        tool = v["tool_use_id"].as_str().unwrap_or("").into();
        let main = PathBuf::from(v["transcript_path"].as_str().unwrap_or(""));
        match v["agent_id"].as_str() {
            Some(id) if plain_id(id) => {
                agent = true;
                main.with_extension("")
                    .join(format!("subagents/agent-{id}.jsonl"))
            }
            Some(_) => return Err("子 agent 的 ID 格式不对，按没读过处理".into()),
            None => main,
        }
    } else if let Some(id) = session {
        find_session(&id)?
    } else {
        transcript.unwrap()
    };
    let v = check(&transcript, agent, &tool, text.as_deref(), &files)?;
    println!("{}", serde_json::to_string(&v).unwrap());
    Ok(v.ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OLD: &str = "# 写法\n\n- 先说结果。\n- 熟人省称呼。\n- 链接单独一行。\n- 说完就停。\n- 不写套话。\n- 数字照抄。\n- 有例外写明。\n- 同事问进度先答做到哪，再说卡在什么地方。\n- 没验证的部分单独说清楚，不混在结果里。\n- 要对方操作时写清环境和版本。";

    /// 编出来的会话记录：每次 ask 是一次请求，带上到目前为止的消息
    struct Fake {
        dir: PathBuf,
        lines: Vec<String>,
        list: Vec<String>,
        sent: usize,
        n: usize,
        edits: Value,
    }

    impl Fake {
        fn new(name: &str) -> Fake {
            let dir = std::env::temp_dir().join(format!("stop-slop-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let f = Fake {
                dir,
                lines: Vec::new(),
                list: Vec::new(),
                sent: 0,
                n: 0,
                edits: json!([{"type": "clear_thinking_20251015", "keep": "all"}]),
            };
            f.pref(OLD);
            f
        }
        /// 写偏好文件，修改时间定在所有请求之前
        fn pref(&self, text: &str) {
            self.pref_at(text, 1_000_000_000);
        }
        fn pref_at(&self, text: &str, secs: u64) {
            std::fs::write(self.path(), text).unwrap();
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
            let f = File::options().write(true).open(self.path()).unwrap();
            f.set_modified(t).unwrap();
        }
        fn path(&self) -> PathBuf {
            self.dir.join("style.md")
        }
        fn log(&self) -> PathBuf {
            self.dir.join("log.jsonl")
        }
        fn push(&mut self, v: Value) {
            self.lines.push(v.to_string());
        }
        fn blob(&mut self, role: &str, content: Value) {
            self.n += 1;
            let hash = format!("h{}", self.n);
            self.lines.push(format!(
                r#"{{"type":"api-request-blob","sessionId":"s","hash":"{hash}","message":{}}}"#,
                json!({"role": role, "content": content})
            ));
            self.list.push(hash);
        }
        /// 不存正文的消息：只有会话记录里的一行
        fn record(&mut self, text: &str) {
            self.n += 1;
            self.push(
                json!({"parentUuid": null, "type": "user", "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": "t", "content": text}]}}),
            );
            self.list.push(format!("h{}", self.n));
        }
        fn ask(&mut self) {
            self.n += 1;
            let keep = self.sent.min(self.list.len());
            let base = if keep > 0 {
                format!(r#""base":"r{}","#, self.lines.len())
            } else {
                String::new()
            };
            let prior =
                self.lines.iter().rev().find_map(|l| {
                    Some(l.split(r#""id":"r"#).nth(1)?.split('"').next()?.to_string())
                });
            let base = match prior {
                Some(p) if keep > 0 => format!(r#""base":"r{p}","#),
                _ => base,
            };
            self.lines.push(format!(
                r#"{{"type":"api-request","sessionId":"s","id":"r{}","timestamp":"2026-01-02T03:{:02}:00.000Z","querySource":"repl_main_thread",{base}"keep":{keep},"tail":{},"params":{}}}"#,
                self.n,
                self.n,
                json!(self.list[keep..]),
                json!({"context_management": {"edits": self.edits}})
            ));
            self.sent = self.list.len();
        }
        /// 模型写下一次调用
        fn call(&mut self, id: &str, name: &str) {
            self.push(
                json!({"parentUuid": null, "type": "assistant", "message": {"role": "assistant",
                "content": [{"type": "tool_use", "id": id, "name": name, "input": {}}]}}),
            );
            self.blob("assistant", json!([{"type": "tool_use", "id": id}]));
        }
        /// 读取工具的记录；脚本里的读取不会直接进上下文
        fn read_record(&mut self, text: &str) {
            let n = text.split('\n').count();
            let path = self.path();
            self.push(
                json!({"parentUuid": null, "type": "user", "isVirtual": true,
                "message": {"role": "user", "content": [{"type": "tool_result", "content": ""}]},
                "toolUseResult": {"type": "text", "file": {"filePath": path, "content": text,
                    "startLine": 1, "numLines": n, "totalLines": n}}}),
            );
        }
        /// 读一遍并把正文返回给模型
        fn read(&mut self, text: &str) {
            self.read_record(text);
            self.blob("user", json!([{"type": "tool_result", "content": text}]));
            self.ask();
        }
        fn check(&self, tool: &str) -> Verdict {
            std::fs::write(self.log(), self.lines.join("\n") + "\n").unwrap();
            let files = [self.path().display().to_string()];
            check(&self.log(), false, tool, None, &files).unwrap()
        }
        fn state(&self) -> State {
            self.check("").files[0].state
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn one_read_survives_other_messages() {
        let mut f = Fake::new("prefs-once");
        f.blob("user", json!("帮我回一下"));
        f.ask();
        assert_eq!(f.state(), State::Unread);
        f.read(OLD);
        let since = f.check("").files[0].since.clone();
        for i in 0..20 {
            f.blob("user", json!(format!("新消息 {i}")));
            f.ask();
        }
        let v = f.check("");
        assert!(v.ready, "{v:?}");
        assert_eq!(v.files[0].since, since, "起点是第一次看到的那次请求");
    }

    #[test]
    fn read_inside_a_script_needs_the_text_returned() {
        let mut f = Fake::new("prefs-silent");
        f.read_record(OLD);
        f.blob("user", json!([{"type": "tool_result", "content": "ok"}]));
        f.ask();
        assert_eq!(f.state(), State::Unread);
        f.blob("user", json!("# 写法\n\n- 先说结果。\n…（中间省略）"));
        f.ask();
        assert_eq!(f.state(), State::Unread, "截断的不算");
    }

    #[test]
    fn compaction_rewind_and_clearing_drop_the_read() {
        let mut f = Fake::new("prefs-compact");
        f.read(OLD);
        assert_eq!(f.state(), State::Read);
        let before = (f.lines.clone(), f.list.clone());
        f.push(json!({"parentUuid": null, "type": "system", "subtype": "compact_boundary"}));
        std::fs::write(f.log(), f.lines.join("\n")).unwrap();
        let files = [f.path().display().to_string()];
        assert!(
            check(&f.log(), false, "", None, &files).is_err(),
            "压缩后还没有新请求"
        );
        f.list.clear();
        f.sent = 0;
        f.blob("user", json!("前文摘要：已经读过写法"));
        f.ask();
        assert_eq!(f.state(), State::Unread);
        // 没有压缩标记，但那条消息从清单里没了
        (f.lines, f.list) = before;
        f.list.clear();
        f.sent = 0;
        f.blob(
            "user",
            json!([{"type": "tool_result", "content": "[Old tool result content cleared]"}]),
        );
        f.ask();
        assert_eq!(f.state(), State::Unread);
    }

    #[test]
    fn server_side_clearing_only_trusts_the_newest_messages() {
        let mut f = Fake::new("prefs-server");
        f.edits = json!([{"type": "clear_tool_uses_20250919"}]);
        f.read(OLD);
        assert_eq!(f.state(), State::Read);
        f.blob("user", json!("下一条"));
        f.ask();
        assert_eq!(f.state(), State::Unread);
    }

    #[test]
    fn changed_file_needs_only_the_difference() {
        let mut f = Fake::new("prefs-diff");
        f.read(OLD);
        let new = OLD
            .replace("- 熟人省称呼。\n", "")
            .replace("说完就停", "说完就停，不追问");
        f.pref(&new);
        let v = f.check("");
        assert_eq!(v.files[0].state, State::Changed);
        let reason = v.reason.unwrap();
        assert!(reason.contains("-- 熟人省称呼。") && !reason.contains("链接单独一行"));
        f.blob(
            "user",
            json!([{"type": "tool_result", "content": "改了一处"}]),
        );
        f.ask();
        assert_eq!(f.state(), State::Changed, "没看到差异不算");
        let shown = reason.replace('<', "&lt;").replace('>', "&gt;");
        f.blob("user", json!([{"type": "tool_result", "content": shown}]));
        f.ask();
        assert_eq!(f.state(), State::Read);
        f.pref(OLD);
        assert_eq!(f.state(), State::Changed, "改回旧版也要再说一次");
        f.pref("# 全换了\n\n- 另一套写法。\n- 每条都不一样。");
        assert_eq!(f.state(), State::Unread, "改动太大就重读");
    }

    #[test]
    fn text_seen_before_the_last_change_is_not_enough() {
        let mut f = Fake::new("prefs-mtime");
        f.blob("user", json!(format!("{OLD}\n- 后来删掉的一条。")));
        f.ask();
        f.pref_at(OLD, 4_000_000_000);
        assert_eq!(f.state(), State::Unread);
        f.pref(OLD);
        assert_eq!(f.state(), State::Read);
    }

    #[test]
    fn draft_in_the_same_batch_as_the_read_is_not_ready() {
        let mut f = Fake::new("prefs-batch");
        f.blob("user", json!("帮我回一下"));
        f.ask();
        f.call("toolu_early", "Bash");
        f.read(OLD);
        f.call("toolu_late", "Bash");
        assert!(!f.check("toolu_early").ready);
        assert!(f.check("toolu_late").ready);
        // 脚本里的发送按写下脚本的那次请求算
        let mut f = Fake::new("prefs-repl");
        f.blob("user", json!("帮我回一下"));
        f.ask();
        f.call("toolu_script", "REPL");
        f.read(OLD);
        assert!(!f.check("repl_x").ready);
        f.call("toolu_next", "REPL");
        assert!(f.check("repl_x").ready);
    }

    #[test]
    fn unstored_messages_come_from_the_record_lines() {
        let mut f = Fake::new("prefs-lines");
        f.blob("user", json!("帮我回一下"));
        f.ask();
        let numbered: String = OLD
            .split('\n')
            .enumerate()
            .map(|(i, l)| format!("{}\t{l}\n", i + 1))
            .collect();
        f.record(&numbered);
        f.ask();
        assert_eq!(f.state(), State::Read);
        f.list.pop();
        f.sent = 0;
        f.blob("user", json!("换掉了"));
        f.ask();
        assert_eq!(f.state(), State::Unread);
    }

    #[test]
    fn unknown_records_count_as_unread() {
        let f = Fake::new("prefs-none");
        std::fs::write(f.log(), "{}\n不是 JSON\n").unwrap();
        let files = [f.path().display().to_string()];
        assert!(check(&f.log(), false, "", None, &files).is_err());
        assert!(check(&f.dir.join("none"), false, "", None, &files).is_err());
        f.pref(" \n");
        let mut f = f;
        f.ask();
        std::fs::write(f.log(), f.lines.join("\n")).unwrap();
        assert!(check(&f.log(), false, "", None, &files).is_err(), "空文件");
    }

    #[test]
    fn only_bare_acks_skip_reading() {
        for s in [
            "我看下",
            "我看下哈",
            "我先看看",
            "我查一下。",
            "稍等",
            "稍等，我看下",
        ] {
            assert!(is_ack(s), "{s}");
        }
        for s in [
            "好",
            "可以",
            "收到",
            "修好了",
            "在处理",
            "马上弄",
            "我看下 今天给你",
            "我看了",
            "我来改",
            "",
        ] {
            assert!(!is_ack(s), "{s}");
        }
    }

    #[test]
    fn diff_round_trips() {
        let long: Vec<String> = (0..40).map(|i| format!("- 第 {i} 条")).collect();
        let old = long.join("\n");
        for new in [
            old.replace("- 第 3 条\n", ""),
            format!("开头\n{old}"),
            format!("{old}\n结尾\n\n再一条"),
            old.replace("第 0 条", "头").replace("第 39 条", "尾"),
        ] {
            let d = diff(&old, &new).unwrap();
            let body = d.split_once('\n').unwrap().1;
            let body = body.strip_suffix("[stop-slop 偏好变化结束]").unwrap();
            assert_eq!(apply(&old, body).as_deref(), Some(new.as_str()));
            assert!(apply(&new, body).is_none_or(|x| x != new));
        }
    }

    #[test]
    fn dates() {
        assert_eq!(seconds("1970-01-02T00:00:01.000Z"), Some(86401));
        assert_eq!(seconds("2026-01-02T03:04:05Z"), Some(1_767_323_045));
        assert_eq!(seconds("bad"), None);
    }
}
