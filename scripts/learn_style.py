"""Summarize anonymous observations. No access to chats or the preference file."""
import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

SCENES = {"casual", "technical", "admin", "group", "external"}
HABITS = {"skip_reply", "omit_greeting", "result_first", "ask_first",
          "omit_recap", "no_extra_task", "keep_context", "short_lines"}


def digest(value):
    return hashlib.sha256(value.encode()).hexdigest()


def update(state, rows):
    if not isinstance(rows, list):
        raise ValueError("需要 JSON 数组")
    added = 0
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"date", "scene", "thread", "habit", "vote"}:
            raise ValueError("只接受 date、scene、thread、habit、vote 五个字段")
        if not all(isinstance(v, str) for v in row.values()):
            raise ValueError("字段必须是字符串")
        scene, habit, vote = row["scene"], row["habit"], row["vote"]
        if scene not in SCENES or habit not in HABITS or vote not in ("+", "-"):
            raise ValueError("场景、写法或方向不在允许列表里")
        day = dt.date.fromisoformat(row["date"])
        if not row["thread"].strip() or day > dt.date.today():
            raise ValueError("样本编号不能为空，日期不能在未来")
        week = (day - dt.timedelta(days=day.weekday())).isoformat()
        key = digest(row["thread"])
        group = state.setdefault(scene + "/" + habit, {})
        record = group.setdefault(key, {})
        # One vote per direction per independent exchange, even across weeks.
        if vote not in record:
            record[vote] = week
            added += 1
    return added


def report(state):
    for key, group in sorted(state.items()):
        support = [item["+"] for item in group.values() if "+" in item]
        against = [item["-"] for item in group.values() if "-" in item]
        if not support:
            status = "仅有反例"
        elif against:
            status = "复核场景或变化" if max(against) <= max(support) else "近期有反例，暂停沿用"
        elif len(set(support)) >= 2:
            status = "跨周候选，待确认"
        else:
            status = "证据不足"
        yield f"{key} 支持 {len(support)} 段/{len(set(support))} 周，反例 {len(against)} 段，{status}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", required=True, help="稳定的匿名范围代号")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--save", action="store_true")
    mode.add_argument("--forget", action="store_true")
    args = parser.parse_args()
    if not args.scope.strip():
        parser.error("范围不能为空")
    root = Path.home() / ".config" / "stop-slop-zh" / "learning"
    path = root / (digest(args.scope) + ".json")
    if args.forget:
        path.unlink(missing_ok=True)
        print("已清除该范围的学习进度，未改动偏好")
        return
    state = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    added = update(state, json.load(sys.stdin))
    if args.save and added:
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=root, delete=False, mode="w", encoding="utf-8") as tmp:
            json.dump(state, tmp, sort_keys=True)
        try:
            os.replace(tmp.name, path)
        finally:
            Path(tmp.name).unlink(missing_ok=True)
    print("保存进度" if args.save else "预览", "新增证据", added)
    for line in report(state):
        print(line)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, TypeError, AttributeError):
        sys.exit("请检查输入格式、日期和本地进度文件，详见 references/incremental.md")
