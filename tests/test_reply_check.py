import json
import tempfile
import unittest
from pathlib import Path
from scripts.reply_check import target, question, quoted


class ReplyCheck(unittest.TestCase):
    def test_args(self):
        cmd = "shikigami lark reply --for 1h -- --message-id om_a --text '好的 收到'"
        self.assertEqual(target(cmd), ("om_a", "好的 收到"))
        self.assertIsNone(target(cmd + " --dry-run"))
        self.assertIsNone(target("echo " + cmd))

    def test_id(self):
        body = "shikigami lark reply -- --message-id om_a --text '…'\n\n> 测试发了么？"
        self.assertEqual(list(quoted(body, "om_a")), ["测试发了么？"])
        self.assertEqual(list(quoted("[10:00] Li (om_b ↩ om_a):\n> 别人的答复", "om_a")), [])
        obj = json.dumps(dict(chat_id="oc_a", content="问题", message_id="om_a"))
        self.assertEqual(list(quoted(obj, "om_a")), ["问题"])

    def test_turn(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "t"
            text = "2025-01-01 10:00 A om_a: 预览？\n2025-01-01 10:00 A om_b: 少了一个？\n2025-01-01 10:00 B om_c: 什么？"
            path.write_text(json.dumps(dict(sessionId="a",type="attachment",attachment=dict(envelopes=[text]))))
            hook = dict(session_id="a",transcript_path=str(path))
            self.assertEqual(question(hook,"om_a"), "少了一个？\n预览？")
            self.assertEqual(question(dict(hook,session_id="b"),"om_a"), "")
