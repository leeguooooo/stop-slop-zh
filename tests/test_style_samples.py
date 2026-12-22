import json
from pathlib import Path
import subprocess
import sys
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/style_samples.py"


def sample(n, **extra):
    return {"thread": f"t{n}", "date": "2026-12-01", "scene": "group", "basis": "recorded",
            "context": [f"问题 {n}"], "reply": [f"回复 {n}"], **extra}


class StyleSamplesTest(unittest.TestCase):
    def invoke(self, part, data, ok=True):
        p = subprocess.run([sys.executable, SCRIPT, part], input=json.dumps(data), capture_output=True, encoding="utf-8")
        self.assertEqual(p.returncode == 0, ok, p.stderr)
        return json.loads(p.stdout) if ok else p.stderr

    def test_split_is_stable_and_never_leaks(self):
        data = {"v": 1, "samples": [sample(n) for n in range(60)]}
        learn, quiz, answers = (self.invoke(p, data) for p in ("learn", "quiz", "answers"))
        learned = {s["thread"] for s in learn["samples"]}
        tested = {s["thread"] for s in quiz}
        self.assertTrue(tested)
        self.assertFalse(learned & tested)
        self.assertEqual(len(learned | tested), 60)
        self.assertEqual(learn["held_out"], len(quiz))
        self.assertEqual([q["thread"] for q in quiz], [a["thread"] for a in answers])
        self.assertTrue(all("reply" not in q for q in quiz))
        later = self.invoke("quiz", {"v": 1, "samples": [sample(n) for n in range(30, 90)]})
        self.assertFalse(learned & {s["thread"] for s in later})

    def test_duplicates_and_corrections(self):
        copy = sample(99, context=["问题 1"], reply=["回复 1"])
        fix = {"thread": "c1", "date": "2026-12-02", "scene": "direct", "context": [], "agent": ["已完成"], "typed": ["还没"]}
        out = self.invoke("learn", {"v": 1, "samples": [sample(1), sample(1), copy], "corrections": [fix]})
        self.assertEqual(len(out["samples"]) + out["held_out"], 1)
        self.assertEqual(out["corrections"], [fix])

    def test_bad_input(self):
        for data in ([], {"v": 2}, {"v": 1, "samples": [{"thread": "x"}]}, {"v": 1, "samples": [sample(1, reply="字符串")]}):
            self.assertIn("样本格式不对", self.invoke("learn", data, ok=False))


if __name__ == "__main__":
    unittest.main()
