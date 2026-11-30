import unittest

from run import audit_cache_counters


class CacheCounterAuditTests(unittest.TestCase):
    def test_counts_rejections_separately(self):
        audit_cache_counters({"hits": 2, "misses": 1, "rejected": 2, "rows": 5})

    def test_rejects_double_counting_rejections_as_misses(self):
        with self.assertRaises(AssertionError):
            audit_cache_counters({"hits": 2, "misses": 3, "rejected": 2, "rows": 5})


if __name__ == "__main__":
    unittest.main()
