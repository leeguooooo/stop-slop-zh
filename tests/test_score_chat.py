import unittest

from score_chat import score


class ScoreChatTest(unittest.TestCase):
    def test_skip_is_not_a_rejected_draft(self):
        rows = [
            {"scene": "接话", "send": "skip"},
            {"scene": "接话", "new": "B", "send": "neither"},
            {"scene": "交接", "new": "A", "send": "both", "voice": "B", "guess": "A"},
            {"scene": "交接", "new": "A", "send": "A", "guess": "remember"},
        ]
        result = score(rows)
        self.assertEqual(result["场景 / 接话"]["不回"], 1)
        self.assertEqual(result["场景 / 接话"]["可直发"], [0, 1])
        self.assertEqual(result["合计"]["可直发"], [1, 2])
        self.assertEqual(result["合计"]["像本人"], [0, 1])
        self.assertEqual(result["合计"]["认出新稿"], [1, 1])
        self.assertEqual(result["合计"]["记得原话"], 1)

    def test_skip_has_no_denominator(self):
        result = score([{"scene": "接话", "send": "skip"}])
        self.assertEqual(result["合计"]["可直发"], [0, 0])

    def test_reject_contradictions_and_raw_text(self):
        for extra in ({"new": "A"}, {"guess": "B"}, {"voice": "both"}, {"text": "x"}):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                score([{"scene": "接话", "send": "skip", **extra}])


if __name__ == "__main__":
    unittest.main()
