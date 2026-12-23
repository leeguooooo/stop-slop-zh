//! Claude Code 的 PreToolUse 钩子：本次会话还没加载 stop-slop-zh 就要发中文时，拦一次提醒先加载。
//! 每个会话最多拦一次；读不懂输入、读不到文件时一律放行。
use crate::text::is_han;
use regex::Regex;
use serde_json::{json, Value};
use std::io::BufRead;
use std::path::{Path, PathBuf};

const COMMAND: &str = "stop-slop hook";

const REASON: &str = "这条命令会把中文发给别人，但本次会话还没有加载 stop-slop-zh。先加载这个 skill，按它检查一遍正文，再重新执行。只提醒这一次。";

/// 会把正文发给别人看的命令
fn publishes(command: &str) -> bool {
    Regex::new(r"(?:^|[\s;&|(/])(?:lark-cli\s+(?:docs\s+\+(?:create|update)|im\s+\+messages-(?:send|reply))|shikigami\s+lark\s+(?:party\s+send|send|reply)|gh\s+(?:pr|issue)\s+(?:create|comment|edit|review)|gh\s+release\s+(?:create|edit))(?:\s|$)")
        .unwrap()
        .is_match(command)
}

/// 命令里直接有中文，或者用 @文件、--body-file 带了中文
fn chinese(command: &str, cwd: &Path) -> bool {
    if command.chars().any(is_han) {
        return true;
    }
    Regex::new(r#"(?:[\s"'=]@|(?:--body-file|--notes-file|-F)[\s=])["']?([^\s"']+)"#)
        .unwrap()
        .captures_iter(command)
        .any(|c| {
            let path = cwd.join(&c[1]);
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 4_000_000)
                && std::fs::read_to_string(path).is_ok_and(|s| s.chars().any(is_han))
        })
}

/// 会话记录里有没有加载过 skill
fn loaded(transcript: &Path) -> Option<bool> {
    let file = std::fs::File::open(transcript).ok()?;
    for line in std::io::BufReader::new(file).split(b'\n') {
        let line = String::from_utf8_lossy(&line.ok()?).into_owned();
        if (line.contains("Base directory for this skill") && line.contains("stop-slop-zh"))
            || line.contains("stop-slop-zh/SKILL.md\"")
        {
            return Some(true);
        }
    }
    Some(false)
}

/// 要拦就返回写给 Claude Code 的 JSON
fn decide(input: &str, state: &Path) -> Option<Value> {
    let v: Value = serde_json::from_str(input).ok()?;
    if v["tool_name"] != "Bash" {
        return None;
    }
    let command = v["tool_input"]["command"].as_str()?;
    let session = v["session_id"].as_str()?;
    if session.is_empty()
        || !session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    let cwd = Path::new(v["cwd"].as_str().unwrap_or("."));
    if !publishes(command) || !chinese(command, cwd) {
        return None;
    }
    let seen = state.join(session);
    if seen.exists() || loaded(Path::new(v["transcript_path"].as_str()?))? {
        return None;
    }
    // 记不下来就放行，免得每次都拦
    std::fs::create_dir_all(state).ok()?;
    std::fs::write(&seen, "").ok()?;
    Some(json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": REASON,
    }}))
}

fn ours(group: &Value) -> bool {
    group["hooks"].as_array().is_some_and(|hooks| {
        hooks.iter().any(|h| {
            h["command"]
                .as_str()
                .is_some_and(|c| c.ends_with("stop-slop hook") || c.ends_with("stop-slop' hook"))
        })
    })
}

/// 改 settings.json 的内容；没变化返回 None
fn change(settings: &str, install: bool, command: &str) -> Result<Option<String>, String> {
    let mut v: Value = if settings.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(settings)
            .map_err(|e| format!("settings.json 不是合法 JSON，没有改动：{e}"))?
    };
    let bad = || "settings.json 的 hooks 结构不认识，没有改动".to_string();
    let root = v.as_object_mut().ok_or_else(bad)?;
    if !install && !root.contains_key("hooks") {
        return Ok(None);
    }
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or_else(bad)?;
    if !install && !hooks.contains_key("PreToolUse") {
        return Ok(None);
    }
    let groups = hooks.entry("PreToolUse").or_insert_with(|| json!([]));
    let groups = groups.as_array_mut().ok_or_else(bad)?;
    let present = groups.iter().any(ours);
    if present == install {
        return Ok(None);
    }
    if install {
        groups.push(json!({"matcher": "Bash", "hooks": [{"type": "command", "command": command}]}));
    } else {
        for g in groups.iter_mut().filter(|g| ours(g)) {
            if let Some(list) = g["hooks"].as_array_mut() {
                list.retain(|h| !ours(&json!({"hooks": [h]})));
            }
        }
        groups.retain(|g| g["hooks"].as_array().is_none_or(|h| !h.is_empty()));
        if groups.is_empty() {
            hooks.remove("PreToolUse");
        }
    }
    Ok(Some(serde_json::to_string_pretty(&v).unwrap() + "\n"))
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| "找不到用户目录".into())
}

fn setup(install: bool) -> Result<(), String> {
    let dir = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(d) => PathBuf::from(d),
        None => home()?.join(".claude"),
    };
    if !dir.is_dir() {
        return Err(format!(
            "没有找到 Claude Code 的配置目录：{}",
            dir.display()
        ));
    }
    // 设置可能是指向别处的符号链接，改它指向的那个文件
    let path = dir.join("settings.json");
    let path = path.canonicalize().unwrap_or(path);
    let old = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("读取 {} 失败：{e}", path.display())),
    };
    let command = match std::env::current_exe() {
        Ok(p) => format!("'{}' hook", p.display().to_string().replace('\'', r"'\''")),
        Err(_) => COMMAND.into(),
    };
    let Some(new) = change(&old, install, &command)? else {
        println!(
            "{}",
            if install {
                "提醒已经装过了"
            } else {
                "没有装过提醒"
            }
        );
        return Ok(());
    };
    let fail = |e: std::io::Error| format!("写入 {} 失败：{e}", path.display());
    if !old.is_empty() {
        std::fs::write(path.with_extension("json.stop-slop.bak"), &old).map_err(fail)?;
    }
    let tmp = path.with_extension("json.stop-slop.tmp");
    std::fs::write(&tmp, new).map_err(fail)?;
    if let Ok(m) = std::fs::metadata(&path) {
        std::fs::set_permissions(&tmp, m.permissions()).map_err(fail)?;
    }
    std::fs::rename(&tmp, &path).map_err(fail)?;
    println!(
        "{} {}",
        if install {
            "已装上发送前提醒："
        } else {
            "已移除发送前提醒："
        },
        path.display()
    );
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            let mut input = String::new();
            let read = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
            let state = home().map(|h| h.join(".cache/stop-slop/hook"));
            if let (Ok(_), Ok(state)) = (read, state) {
                if let Some(v) = decide(&input, &state) {
                    println!("{v}");
                }
            }
            Ok(())
        }
        [a] if a == "install" => setup(true),
        [a] if a == "uninstall" => setup(false),
        _ => Err("用法：stop-slop hook install | uninstall".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stop-slop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reminds_once_and_only_when_chinese_goes_out() {
        let d = dir("hook");
        let state = d.join("state");
        let log = d.join("log.jsonl");
        std::fs::write(&log, "{}\n").unwrap();
        std::fs::write(d.join("zh.md"), "下午三点开会").unwrap();
        std::fs::write(d.join("en.md"), "meeting at three").unwrap();
        let ask = |session: &str, command: &str| {
            let v = json!({"tool_name": "Bash", "tool_input": {"command": command}, "session_id": session,
                "cwd": d, "transcript_path": log});
            decide(&v.to_string(), &state).is_some()
        };
        assert!(!ask("a", "lark-cli im +messages-list --query 开会"));
        assert!(!ask("a", "gh pr create --body 'fix typo'"));
        assert!(!ask("a", "gh pr create --body-file en.md"));
        assert!(ask("a", "cd x && gh pr create --body-file zh.md"));
        assert!(!ask("a", "gh pr create --body-file zh.md"), "只拦一次");
        assert!(ask("b", "lark-cli docs +create --content @zh.md"));
        assert!(ask("c", "shikigami lark party send oc_x -- '下午三点开会'"));
        std::fs::write(
            &log,
            "{\"text\":\"Base directory for this skill: /x/stop-slop-zh\"}\n",
        )
        .unwrap();
        assert!(!ask(
            "d",
            "shikigami lark party send oc_x -- '下午三点开会'"
        ));
        assert!(decide("not json", &state).is_none());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn settings_keep_everything_else() {
        let old = r#"{"z": 1, "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "mine"}]}]}, "a": 2}"#;
        let on = change(old, true, "'/x/stop-slop' hook").unwrap().unwrap();
        assert!(on.contains("mine") && on.contains("/x/stop-slop"));
        assert!(on.find("\"z\"") < on.find("\"a\""), "键的顺序不变");
        assert!(change(&on, true, "'/x/stop-slop' hook").unwrap().is_none());
        let off = change(&on, false, "").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&off).unwrap(),
            serde_json::from_str::<Value>(old).unwrap()
        );
        assert!(change("{}", false, "").unwrap().is_none());
        assert!(change("[]", true, "x").is_err());
        assert!(change("{oops", true, "x").is_err());
    }
}
