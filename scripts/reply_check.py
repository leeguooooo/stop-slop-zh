"""Optional local PreToolUse check. Never executes the supplied shell command."""
import html
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile


def target(command):
    try:
        args = shlex.split(command)
    except ValueError:
        return None
    if not args or Path(args[0]).name != "shikigami" or "--check" in args:
        return None
    if "--dry-run" in args or "--" not in args:
        return None
    opts = args
    args = args[args.index("--") + 1:]
    def option(key):
        for i, arg in enumerate(args):
            if arg.startswith(key + "="):
                return arg[len(key)+1:]
            if arg == key and i + 1 < len(args):
                return args[i+1]
        return ""
    if args and opts[1:4] == ["lark", "party", "send"]:
        i = opts.index("--")
        if "--reply-to" in opts[:i] and len(args) == 1:
            mid = opts[opts.index("--reply-to")+1]
            if re.fullmatch(r"om_\w+", mid):
                return mid, args[0]
        return None
    if opts[1:3] != ["lark", "reply"]:
        return None
    parent = option("--message-id")
    text = option("--text") or option("--markdown")
    if re.fullmatch("om_\\w+", parent) and text and not text.startswith("@/"):
        return parent, text


def quoted(text, parent):
    """Only a source message can match. A reply_to label isn't the source."""
    text = html.unescape(text)
    mid = re.escape(parent)
    match = re.search(r"(?m)^.*?shikigami lark reply [^\n]*--message-id "+mid+r"\s[^\n]*\n(?:[^\n]*\n){0,9}?((?:^> [^\n]*(?:\n|$))+)", text)
    if match:
        yield re.sub(r"(?m)^> ", "", match[1]).strip()
    match = re.search(r"(?m)^\[[^\n]+?\] [^\n]*?[(（]"+mid+r"(?: ↩ om_\w+)?[)）][:：]\n((?:> [^\n]*(?:\n|$))+)", text)
    if match:
        yield re.sub(r"(?m)^> ", "", match[1]).strip()
    # A compact listing is newest first. Only take adjacent short questions
    # from the same sender in the same minute.
    lines = text.splitlines()
    for i, line in enumerate(lines):
        hit = re.search(r"(?:^|[\x27\x22])(\d{4}-\d\d-\d\d \d\d:\d\d .{1,80} )"+mid+r": (.+)$", line)
        if hit:
            parts = [hit[2]]
            for prev in lines[i+1:i+4]:
                other = re.fullmatch(re.escape(hit[1])+r"om_\w+: (.{1,80})", prev)
                if not other or not re.search("是不是|[?？]|[吗么]$", other[1]):
                    break
                parts.insert(0, other[1])
            yield "\n".join(parts)
    # Pretty-printed message objects embedded in tool results.
    for obj in re.finditer(r'\{\s*"chat_id"\s*:', text):
        try:
            m, _ = json.JSONDecoder().raw_decode(text, obj.start())
        except ValueError:
            continue
        if m.get("message_id") == parent and isinstance(m.get("content"), str):
            yield m["content"]


def question(hook, parent):
    sid = hook.get("session_id")
    if not sid or not hook.get("transcript_path"):
        return ""
    with open(hook["transcript_path"], "rb") as stream:
        size = stream.seek(0, 2)
        stream.seek(max(0, size - 4_000_000))
        lines = stream.read(4_000_000).splitlines()
    best = ""
    wakes = []
    for line in reversed(lines):
        if parent.encode() not in line and b"lark reply --" not in line:
            continue
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if not isinstance(event, dict) or event.get("sessionId") != sid:
            continue
        if event.get("type") == "attachment":
            a = event.get("attachment") or {}
            texts = [a.get("prompt"), *a.get("envelopes", [])]
        elif event.get("type") == "user":
            blocks = (event.get("message") or {}).get("content", [])
            texts = [blocks] if isinstance(blocks, str) else [
                b.get("content") for b in blocks if isinstance(b, dict) and b.get("type") == "tool_result"]
        else:
            continue
        for t in texts:
            if isinstance(t, str) and "lark reply --" in t:
                w = re.search(r"(?m)^([^\n]{1,90}\((?:\d{4}-)?\d\d-\d\d \d\d:\d\d\)[^\n]{1,130}oc_\w+)[^\n]*\n[^\n]*lark reply -- --message-id (om_\w+)",t)
                if w and len(wakes) < 16:
                    wakes.append((w[1],w[2],next(quoted(t,w[2]),"")))
            if not isinstance(t, str) or parent not in t:
                continue
            for q in quoted(t, parent):
                if not best or q.endswith("\n" + best):
                    best = q[:2048]
    for key, mid, _ in wakes:
        if mid == parent:
            turn = list(dict.fromkeys(q for k, _, q in reversed(wakes) if k == key and q))
            if len(turn) > 1:
                return "\n".join(turn)[:2048]
    return best


def check(hook, binary):
    if hook.get("tool_name") != "Bash":
        return
    parsed = target(hook["tool_input"].get("command", ""))
    if not parsed:
        return
    parent, draft = parsed
    q = question(hook, parent)
    if not q:
        return
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "reply.txt"
        path.write_text(draft, encoding="utf8")
        raw = subprocess.check_output(
            [binary, "detect", str(path), "--chat", "--context", "-", "--json"],
            input=json.dumps({"question": q, "audience": "message"}).encode(),
            timeout=5, stderr=subprocess.DEVNULL)
    reasons = [i["id"] + " " + i["advice"] for i in json.loads(raw)["items"]
               if i["flagged"] and i["id"] in {"IM20", "IM21", "IM22", "IM23"}]
    if reasons:
        return {"hookSpecificOutput": {"hookEventName": "PreToolUse",
                "permissionDecision": "deny", "permissionDecisionReason": "\n".join(reasons)}}


if __name__ == "__main__":
    try:
        result = check(json.load(sys.stdin), sys.argv[1] if len(sys.argv) > 1 else "stop-slop")
        if result:
            print(json.dumps(result, ensure_ascii=False))
    except (ValueError, OSError, KeyError, TypeError, subprocess.SubprocessError):
        print("stop-slop: reply context check unavailable", file=sys.stderr)
