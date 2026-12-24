#!/usr/bin/env python3
"""Tests of already_tested.py."""

import unittest

from already_tested import is_tested

OURS = "someone/alola"


def run(**other):
    return {"conclusion": "success", "event": "push", "head_repository": {"full_name": OURS}, "head_commit": {"tree_id": "abc"}} | other


class Tested(unittest.TestCase):
    def test_the_same_files_that_passed(self):
        self.assertTrue(is_tested([run(head_commit={"tree_id": "x"}), run(event="pull_request")], OURS, "abc"))

    def test_nothing_else_counts(self):
        for other in [
            {"head_commit": {"tree_id": "abd"}},
            {"head_commit": None},
            {"conclusion": "failure"},
            {"conclusion": None},
            {"event": "workflow_dispatch"},
            # A stranger's copy could have other tests.
            {"head_repository": {"full_name": "stranger/alola"}},
            {"head_repository": None},
        ]:
            self.assertFalse(is_tested([run(**other)], OURS, "abc"), other)
        self.assertFalse(is_tested([], OURS, "abc"))


if __name__ == "__main__":
    unittest.main()
