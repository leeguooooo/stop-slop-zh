import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/learn_style.py"


def example(n, vote="+", scene="technical"):
    return dict(date=f"2025-03-{n:02}", scene=scene, thread=f"t{n}", habit="result_first", vote=vote)


class LearningTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.root = self.home / ".config/stop-slop-zh"

    def learn(self, rows, *args, scope="demo", ok=True):
        process = subprocess.run(
            [sys.executable, SCRIPT, "--scope", scope, *args],
            input=json.dumps(rows), capture_output=True, text=True, encoding="utf8",
            env={**os.environ, "HOME": str(self.home), "USERPROFILE": str(self.home)})
        self.assertEqual(process.returncode == 0, ok, process.stderr)
        return process.stdout

    def test_incremental(self):
        first = [example(4), example(5)]
        self.assertIn("证据不足", self.learn(first))
        self.assertFalse(self.root.exists())
        self.learn(first, "--save")
        self.assertIn("新增证据 0", self.learn(first + [dict(example(12), thread="t4")], "--save"))
        self.assertIn("跨周候选", self.learn([example(12)], "--save"))
        self.assertIn("近期有反例", self.learn([example(19, "-")], "--save"))
        self.assertIn("复核场景", self.learn([example(26)]))
        self.assertIn("近期有反例", self.learn([]))

    def test_scope_privacy_and_forget(self):
        self.learn([example(4), example(12, "-", "group")], "--save")
        self.assertIn("仅有反例", self.learn([]))
        self.assertNotIn("result_first", self.learn([], scope="second"))
        file, = (self.root / "learning").glob("*.json")
        self.assertNotIn('"t4"', file.read_text())
        self.assertNotIn("demo", file.name)
        if os.name == "posix":
            self.assertEqual(file.stat().st_mode & 0o777, 0o600)
        profile = self.root / "chat-style.md"
        profile.write_text("unchanged")
        self.learn([example(3)], "--save", scope="second")
        self.learn([], "--forget")
        self.assertFalse(file.exists())
        self.assertEqual(profile.read_text(), "unchanged")
        self.assertIn("result_first", self.learn([], scope="second"))

    def test_invalid_batch_does_not_advance(self):
        for bad in (dict(example(4), text="private"), dict(example(4), vote="maybe"), {}):
            self.learn([example(3), bad], "--save", ok=False)
            self.assertFalse(self.root.exists())


if __name__ == "__main__":
    unittest.main()
