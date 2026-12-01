import unittest

from extract_codex_usage import assignment


class AssignmentRecognition(unittest.TestCase):
    def test_numbered_and_housekeeping_milestones(self):
        for label in ("001", "006C.1", "007A.3A", "009B.3B.1", "009B.3B.2",
                      "009C", "010", "010A.0", "010B.2A", "011", "100", "999",
                      "H001", "H004"):
            with self.subTest(label=label):
                self.assertEqual(assignment([f"# Assignment {label} - Title"], ""),
                                 (label, "identified"))

    def test_invalid_and_partial_matches(self):
        for label in ("000", "01", "0100", "010AB", "010A.0BB", "010..2", "010.A",
                      "010A.2_1", "010-A", "H01", "H004.1", "H0004", "H004foo"):
            with self.subTest(label=label):
                self.assertEqual(assignment([f"Assignment {label}"], ""),
                                 ("", "unassigned"))

    def test_resume_attribution(self):
        self.assertEqual(assignment(["Resume Assignment 007A.3A."], "006C.1"),
                         ("007A.3A", "explicit_resume"))
        self.assertEqual(assignment(["Continue the current assignment."], "006C.1"),
                         ("006C.1", "context_resume"))
        self.assertEqual(assignment(["Resume the assignment."], ""), ("", "ambiguous"))


if __name__ == "__main__":
    unittest.main()
