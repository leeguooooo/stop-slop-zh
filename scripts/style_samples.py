"""Split style samples into a learning set and a blind test. Reads stdin, writes nothing to disk."""
import argparse
import hashlib
import json
import sys

LIMIT = 500


def lines(value, name):
    if not isinstance(value, list) or not value or not all(isinstance(v, str) for v in value):
        raise ValueError(name + " 需要非空的字符串数组")
    return [v.strip() for v in value if v.strip()]


def load(data):
    if not isinstance(data, dict) or data.get("v") != 1:
        raise ValueError("只接受 v 为 1 的样本")
    seen, samples = set(), []
    for item in data.get("samples", []):
        row = {"thread": item["thread"], "date": item["date"], "scene": item["scene"],
               "basis": item.get("basis", "filtered"),
               "context": lines(item["context"], "context"), "reply": lines(item["reply"], "reply")}
        # The same exchange copied twice is one piece of evidence.
        key = json.dumps([row["context"], row["reply"]], ensure_ascii=False)
        if row["context"] and row["reply"] and row["thread"] not in seen and key not in seen:
            seen.update((row["thread"], key))
            samples.append(row)
    fixes = [{"thread": c["thread"], "date": c["date"], "scene": c["scene"], "context": c.get("context", []),
              "agent": lines(c["agent"], "agent"), "typed": lines(c["typed"], "typed")}
             for c in data.get("corrections", [])]
    return samples[:LIMIT], fixes[:LIMIT]


def held_out(row):
    # Stable across runs: a sample used in a test never drifts into the learning set.
    return int(hashlib.sha256(row["thread"].encode()).hexdigest(), 16) % 5 == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("part", choices=("learn", "quiz", "answers"),
                        help="learn 学习用，quiz 留出题只给上文，answers 留出题的本人原话")
    part = parser.parse_args().part
    samples, fixes = load(json.load(sys.stdin))
    test = [s for s in samples if held_out(s)]
    if part == "learn":
        out = {"samples": [s for s in samples if not held_out(s)], "corrections": fixes, "held_out": len(test)}
    elif part == "quiz":
        out = [{k: s[k] for k in ("thread", "scene", "context")} for s in test]
    else:
        out = [{k: s[k] for k in ("thread", "reply")} for s in test]
    print(json.dumps(out, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit("样本格式不对，详见 references/incremental.md：" + str(error))
