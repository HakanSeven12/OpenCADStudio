"""Tests for scripts/test.py."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from importlib import util  # noqa: E402

_spec = util.spec_from_file_location("runner", Path(__file__).resolve().parent / "test.py")
runner = util.module_from_spec(_spec)
_spec.loader.exec_module(runner)


class Runner(unittest.TestCase):
    def test_every_test_is_in_one_list_of_one_shard(self):
        tests = [f"a::t{i}" for i in range(1001)]
        seen = [t for part in (1, 2, 3) for one in runner.lists(runner.shard(tests, part, 3)) for t in one]
        self.assertEqual(sorted(seen), sorted(tests))
        self.assertEqual(runner.lists([]), [])

    def test_a_program_that_ends_early_has_no_verdict(self):
        line = "test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 5 filtered out; finished in 0.1s\n"
        self.assertEqual(runner.verdict(line, 3), (2, 0, 1))
        self.assertIsNone(runner.verdict(line, 4))
        self.assertIsNone(runner.verdict("test a::t0 ... ", 1))

    def test_the_variables_cargo_sets_are_read(self):
        config = '[a]\nrustflags = ["x"]\n\n[env]\n# A comment.\nSTACK = "64"\n# More.\nBACKEND = "soft"\n'
        self.assertEqual(runner.cargo_env(config), {"STACK": "64", "BACKEND": "soft"})
        own = Path(runner.ROOT, ".cargo", "config.toml").read_text(encoding="utf-8")
        self.assertIn("RUST_MIN_STACK", runner.cargo_env(own))

    def test_the_listing_leaves_out_benches(self):
        self.assertEqual(runner.names("a::b: test\nc: benchmark\n\n1 test, 1 benchmark\n"), ["a::b"])


if __name__ == "__main__":
    unittest.main()
