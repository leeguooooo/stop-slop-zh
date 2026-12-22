import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/personal_mode.py"


class PersonalModeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve() / "sample"
        self.home.mkdir()
        self.root = self.home / ".config/stop-slop-zh"
        self.profile = self.root / "personal-mode.md"

    def invoke(self, action, *options, data=None, ok=True):
        p = subprocess.run([sys.executable, SCRIPT, action, *options],
                           input=json.dumps(data), capture_output=True, encoding="utf-8",
                           cwd=self.home, env={**os.environ, "HOME": str(self.home),
                                              "USERPROFILE": str(self.home)})
        self.assertEqual(p.returncode == 0, ok, p.stderr)
        return p.stdout

    def test_standalone(self):
        choices = {"opening": "direct", "ending": "stop"}
        expected = self.invoke("preview", data=choices)
        self.invoke("create", data=choices, ok=False)
        self.assertFalse(self.root.exists())
        self.invoke("create", "--confirm", data=choices)
        self.assertEqual(expected, self.profile.read_text(encoding="utf-8"))
        if os.name == "posix":
            self.assertEqual(self.profile.stat().st_mode & 0o777, 0o600)
        self.invoke("create", "--confirm", data={"detail": "brief"}, ok=False)
        self.invoke("update", "--confirm", data={"opening": "context"})
        saved = self.profile.read_text(encoding="utf-8")
        self.assertIn("先交代", saved)
        self.assertIn("不再追问", saved)
        self.assertNotIn("先给结果", saved)
        self.invoke("forget", ok=False)
        self.invoke("forget", "--confirm")
        self.assertFalse(self.profile.exists())

    def test_existing_mode_and_legacy_profile(self):
        ext = self.home / ".agents/skills/sample/sample-mode/SKILL.md"
        ext.parent.mkdir(parents=True)
        ext.write_text("private")
        self.root.mkdir(parents=True)
        chat = self.root / "chat-style.md"
        chat.write_text("old")
        result = json.loads(self.invoke("status"))
        self.assertEqual(result["existing"], [str(ext)])
        self.assertEqual(result["chat"], str(chat))
        self.invoke("create", "--confirm", "--handle", "other", data={"ending":"stop"}, ok=False)
        self.invoke("forget", "--confirm")
        self.assertFalse(self.profile.exists())
        self.assertEqual(ext.read_text(), "private")
        self.assertEqual(chat.read_text(), "old")

    def test_local_forwarding_entry(self):
        target = self.home / ".claude/skills/sample-mode/SKILL.md"
        entry = self.home / ".agents/skills/sample-mode/SKILL.md"
        for path in (target, entry):
            path.parent.mkdir(parents=True)
        target.write_text("private")
        entry.write_text("Use `~/.claude/skills/sample-mode/SKILL.md`")
        self.assertEqual(json.loads(self.invoke("status"))["existing"], [str(target)])

    def test_invalid_and_manual(self):
        for invalid in [{}, {"text":"raw chat"}, {"detail":"raw chat"}, ["direct"]]:
            self.invoke("create", "--confirm", data=invalid, ok=False)
        self.invoke("status", "--handle", "../../outside", ok=False)
        self.assertFalse(self.root.exists())
        self.root.mkdir(parents=True)
        self.profile.write_text("handwritten")
        for action in ("create", "update", "forget"):
            self.invoke(action, "--confirm", data={"ending":"stop"}, ok=False)
        self.assertEqual(self.profile.read_text(), "handwritten")

    @unittest.skipUnless(os.name == "posix", "POSIX links")
    def test_dedup_and_unsafe_paths(self):
        ext = self.home / ".claude/skills/other-mode"
        ext.mkdir(parents=True)
        (ext / "SKILL.md").write_text("private")
        link = self.home / ".codex/skills/other-mode"
        link.parent.mkdir(parents=True)
        link.symlink_to(ext)
        self.assertEqual(json.loads(self.invoke("status"))["existing"], [])
        self.assertEqual(len(json.loads(self.invoke("status", "--handle", "other"))["existing"]), 1)
        self.root.mkdir(parents=True)
        self.profile.symlink_to(ext / "SKILL.md")
        self.invoke("forget", "--confirm", ok=False)
        self.assertEqual((ext / "SKILL.md").read_text(), "private")
        self.profile.unlink()
        (self.home / ".git").mkdir()
        self.invoke("create", "--confirm", data={"opening":"direct"}, ok=False)
        self.assertFalse(self.profile.exists())


if __name__ == "__main__":
    unittest.main()
