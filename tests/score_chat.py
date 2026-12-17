"""Score anonymous chat comparisons from a JSON array on stdin. No message text needed."""
import json
import sys


def score(rows):
    if not isinstance(rows, list):
        raise ValueError("输入应为数组")
    result = {}
    for i, row in enumerate(rows, 1):
        if not isinstance(row, dict) or set(row) - {"scene", "new", "guess", "voice", "send"}:
            raise ValueError(f"第 {i} 题只需场景和选项，不要附消息原文")
        scene = row.get("scene")
        new = row.get("new")
        guess = row.get("guess")
        skip = row.get("send") == "skip"
        if skip and any(row.get(k) is not None for k in ("new", "guess", "voice")):
            raise ValueError(f"第 {i} 题不回时只填 scene 和 send")
        if not isinstance(scene, str) or not scene.strip() or (not skip and new not in ("A", "B")):
            raise ValueError(f"第 {i} 题缺少场景或新稿位置")
        if guess not in ("A", "B", "unsure", "remember", None):
            raise ValueError(f"第 {i} 题来源选项无效")
        for key in ("voice", "send"):
            if not skip and row.get(key) not in ("A", "B", "both", "neither", None):
                raise ValueError(f"第 {i} 题 {key} 选项无效")
        for group in ("合计", "场景 / " + scene):
            counts = result.setdefault(group, {
                "认出新稿": [0, 0], "像本人": [0, 0], "可直发": [0, 0],
                "不回": 0, "分不出": 0, "记得原话": 0,
            })
            if skip:
                counts["不回"] += 1
                continue
            if guess == "remember":
                counts["记得原话"] += 1
                continue
            if guess == "unsure":
                counts["分不出"] += 1
            elif guess:
                counts["认出新稿"][0] += int(guess == new)
                counts["认出新稿"][1] += 1
            for key, label in (("voice", "像本人"), ("send", "可直发")):
                if row.get(key):
                    counts[label][0] += int(row[key] in (new, "both"))
                    counts[label][1] += 1
    return result


if __name__ == "__main__":
    try:
        groups = score(json.load(sys.stdin))
    except ValueError as error:
        sys.exit(str(error))
    for name, metrics in groups.items():
        print(name)
        for label, value in metrics.items():
            if isinstance(value, list):
                value = f"{value[0]}/{value[1]}" if value[1] else "未测"
            print(f"  {label}  {value}")
