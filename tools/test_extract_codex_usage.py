import json
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from extract_codex_usage import FIELDS, assignment, extract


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

    def test_reviewed_mapping_and_trace_exclude_duplicates_and_resets(self):
        def event(kind, **data):
            return dict(type="event_msg", timestamp="2026-12-02T00:00:00Z",
                        payload=dict(type=kind, **data))

        def usage(total, last):
            return event("token_count", info=dict(total_token_usage=dict(zip(FIELDS, total)),
                                                  last_token_usage=dict(zip(FIELDS, last))))

        first = (9, 6, 3, 2, 12)
        reset = (1, 0, 1, 0, 2)
        second = (4, 2, 1, 0, 5)
        records = [
            dict(type="session_meta", payload=dict(cwd="project")),
            event("task_started", turn_id="continuation"),
            usage(first, first), usage(first, first), usage(reset, reset),
            usage(tuple(a + b for a, b in zip(reset, second)), second),
            event("task_complete", turn_id="continuation", duration_ms=17),
            event("task_started", turn_id="unassigned"),
            event("turn_aborted", turn_id="unassigned", duration_ms=5),
        ]
        traced = []
        with TemporaryDirectory() as directory:
            path = Path(directory) / "example.jsonl"
            path.write_text("\n".join(map(json.dumps, records)), encoding="utf-8")
            mapped, unassigned = extract(path, "project", Counter(),
                                         mappings={"continuation": ("010C.1", "B")},
                                         trace=lambda *entry: traced.append(entry),
                                         include_unassigned=True)
        self.assertEqual((mapped["assignment"], mapped["phase"]), ("010C.1", "B"))
        self.assertEqual(mapped["token_coverage"], "partial")
        self.assertEqual(mapped["total_tokens"], 17)
        self.assertEqual(mapped["working_ms"], 17)
        self.assertEqual([entry[-1] for entry in traced], [first, second])
        self.assertEqual(unassigned["status"], "interrupted")
        self.assertIsNone(unassigned["total_tokens"])


if __name__ == "__main__":
    unittest.main()
