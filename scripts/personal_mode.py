"""Resolve an existing writing mode or create a private profile from preset choices."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
import tempfile

HEADER = "# 我的写作模式\n\n<!-- stop-slop-zh:personal-v1 -->\n"
CHOICES = {
    "opening": {"direct": "先给结果，需要时再解释。", "context": "先交代必要背景，再给结论。"},
    "address": {"omit": "熟人私聊接着说，不重复称呼。", "name": "换话题时先称呼对方。"},
    "rhythm": {"lines": "短句分行，保留自然停顿。", "sentences": "用完整句和常规标点。"},
    "detail": {"brief": "正文只留要点和必要限制，细节另附。", "example": "解释复杂内容时给一个有依据的例子。"},
    "ending": {"stop": "已说清的事不再追问或总结。", "next": "有明确下一步时写清谁来做。"},
}


def private_file(home, name):
    folder = home / ".config" / "stop-slop-zh"
    path = folder / name
    if path.is_symlink() or folder.is_symlink() or not folder.resolve().is_relative_to(home):
        raise ValueError("配置路径指向其他位置，请检查本机目录")
    if path.exists() and not path.is_file():
        raise ValueError("配置路径不是文件")
    return path


def existing(home, handle):
    if not handle.strip() or any(c in handle for c in "/\\:\0") or handle in {".", ".."}:
        raise ValueError("请提供本人的简短用户名")
    roots = (".claude/skills", ".agents/skills", ".codex/skills", ".cursor/skills",
             ".pi/agent/skills", ".config/opencode/skills")
    allowed = [home / r for r in roots]
    found = []
    for root in allowed:
        for folder in (root, root / handle):
            path = (folder / (handle + "-mode") / "SKILL.md").resolve()
            if path.is_file() and any(path.is_relative_to(r) for r in allowed) and path not in found:
                found.append(path)
    # Collapse a short forwarding entry only when its target was independently
    # discovered in the same set. Never open a path supplied by a document.
    forwarded = set()
    if len(found) > 1:
        for entry in found:
            if entry.stat().st_size > 2048:
                continue
            text = entry.read_text(encoding="utf-8")
            targets = [p for p in found if p != entry and
                       f"`~/{p.relative_to(home).as_posix()}`" in text]
            if len(targets) == 1:
                forwarded.add(entry)
    return [p for p in found if p not in forwarded] or found


def render(prefs):
    if not isinstance(prefs, dict) or not prefs:
        raise ValueError("请至少选择一项偏好")
    if any(not isinstance(v, str) or v not in CHOICES.get(k, {}) for k, v in prefs.items()):
        raise ValueError("只接受预设选项，不接收原文或身份信息")
    return HEADER + "".join("- " + options[prefs[k]] + "\n"
                            for k, options in CHOICES.items() if k in prefs)


def read_choices(path):
    original = path.read_text(encoding="utf-8")
    old = {key: code for key, options in CHOICES.items() for code, sentence in options.items()
           if "- " + sentence + "\n" in original}
    if not old or render(old) != original:
        raise ValueError("文件已手工维护，请先核对差异")
    return old


def merge_choices(path, choices):
    render(choices)
    return {**read_choices(path), **choices}


def save(path, body, update):
    if any((p / ".git").exists() for p in path.parents):
        raise ValueError("请将私人配置放在版本库之外")
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(dir=path.parent)
    tmp = Path(name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            stream.write(body)
        if update:
            os.replace(tmp, path)
        else:
            os.link(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["status", "preview", "create", "update", "forget"])
    parser.add_argument("--handle", help="本人已有模式的用户名，默认取主目录名")
    parser.add_argument("--confirm", action="store_true", help="仅在本人确认后使用")
    args = parser.parse_args()
    home = Path.home().resolve()
    profile = private_file(home, "personal-mode.md")
    chat = private_file(home, "chat-style.md")
    modes = existing(home, home.name)
    if args.handle:
        modes = list(dict.fromkeys(modes + existing(home, args.handle)))
    if args.action == "status":
        print(json.dumps({"personal": str(profile) if profile.exists() else None,
                          "existing": list(map(str, modes)),
                          "chat": str(chat) if chat.exists() else None}, ensure_ascii=False))
        return
    if args.action == "preview":
        choices = json.load(sys.stdin)
        print(render(merge_choices(profile, choices) if profile.exists() else choices), end="")
        return
    if not args.confirm:
        raise ValueError("写入或删除前须由本人确认")
    if args.action == "forget":
        if profile.exists():
            read_choices(profile)
        profile.unlink(missing_ok=True)
        return
    if modes and not profile.exists():
        raise ValueError("已有个人模式，请直接引用，不创建副本")
    choices = json.load(sys.stdin)
    body = render(merge_choices(profile, choices) if args.action == "update" else choices)
    save(profile, body, args.action == "update")
    if profile.read_text(encoding="utf-8") != body:
        raise ValueError("回读不一致")
    print(profile)


if __name__ == "__main__":
    try:
        main()
    except FileExistsError:
        sys.exit("模式已存在，创建操作不会覆盖它")
    except OSError:
        sys.exit("请检查本机私人目录、文件和访问权限")
    except (ValueError, RuntimeError) as e:
        sys.exit(str(e))
