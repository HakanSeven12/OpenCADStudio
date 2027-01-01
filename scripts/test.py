#!/usr/bin/env python3
"""Build the tests and run them in several processes at once.

    scripts/test.py                    every test of the workspace
    scripts/test.py -p ocs_render      one package (repeat -p for more)
    scripts/test.py --shard 2/3        the second of three equal parts
    scripts/test.py --filter hatch     only the tests with "hatch" in the name

One `cargo test` process runs its tests in threads that wait for each other on
the allocator and on process-wide locks, so the application's tests use only a
part of the machine. Here each test program is started several times with a
short list of its tests. The run fails when a test fails, when a program ends
before its list is done, and when a program lists no tests it should have.

Doc tests are not run: `cargo test --doc --workspace` does that.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import subprocess
import sys
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Tests of one list. Short lists keep every process busy to the end.
LIST = 60
# Threads of one process, and of the thread pool inside it: the processes use
# the whole machine already, and a wide pool in each burns twice the time.
THREADS = 2
RESULT = re.compile(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured", re.M)
SLOW = 60  # seconds after which the harness names a test


def programs(cargo_json):
    """(package, name, file, folder) of each test program cargo built."""
    found = []
    for line in cargo_json:
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") == "compiler-artifact" and message["profile"]["test"] and message.get("executable"):
            folder = os.path.dirname(message["manifest_path"])
            found.append((os.path.basename(folder), message["target"]["name"], message["executable"], folder))
    return found


def cargo_env(config):
    """The variables of `[env]` in .cargo/config.toml, which cargo gives to
    the programs it starts itself. (tomllib needs Python 3.11.)"""
    section = re.search(r"^\[env\]\n(.*?)(?=^\[|\Z)", config, re.M | re.S)
    return dict(re.findall(r'^(\w+) = "([^"]*)"', section[1], re.M)) if section else {}


def names(listing):
    """The tests in the output of `--list`."""
    return [line[: -len(": test")] for line in listing.splitlines() if line.endswith(": test")]


def lists(tests, size=LIST):
    """`tests` in lists of about `size`, neighbours apart: slow tests are
    often in one module."""
    count = max(1, -(-len(tests) // size))
    return [part for part in (tests[i::count] for i in range(count)) if part]


def shard(tests, part, parts):
    return tests[part - 1 :: parts]


def verdict(output, wanted):
    """(passed, failed, ignored) of one process, or None when it ended early."""
    found = RESULT.findall(output)
    if not found:
        return None
    passed, failed, ignored, _ = map(int, found[-1])
    return (passed, failed, ignored) if passed + failed + ignored == wanted else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("-p", "--package", action="append", default=[])
    parser.add_argument("--shard", default="1/1", help="PART/PARTS")
    parser.add_argument("--filter", default="")
    parser.add_argument("--jobs", type=int, help="processes at a time (default: by processors and memory)")
    parser.add_argument("cargo", nargs="*", help="arguments for cargo, after --")
    args = parser.parse_args()
    part, parts = map(int, args.shard.split("/"))
    if not 1 <= part <= parts:
        parser.error("--shard is PART/PARTS")
    jobs = args.jobs or max(1, (os.cpu_count() or 2) // THREADS + 1)

    began = time.time()
    choice = [word for package in args.package for word in ("-p", package)] or ["--workspace"]
    build = subprocess.run(
        ["cargo", "test", "--no-run", "--locked", *choice, *args.cargo, "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True,
    )
    if build.returncode:
        return build.returncode
    print(f"built in {time.time() - began:.0f} s", flush=True)

    work = []
    with open(os.path.join(ROOT, ".cargo", "config.toml"), encoding="utf-8") as file:
        given = {"RAYON_NUM_THREADS": str(THREADS), **cargo_env(file.read()), **os.environ}
    for package, name, file, folder in programs(build.stdout.splitlines()):
        env = {**given, "CARGO_MANIFEST_DIR": folder}
        listing = subprocess.run([file, "--list"], cwd=folder, env=env, capture_output=True, text=True, check=True)
        chosen = [test for test in names(listing.stdout) if args.filter in test]
        for part_list in lists(shard(chosen, part, parts)):
            work.append((f"{package}/{name}", file, folder, env, part_list))
    if not work:
        print("no test was found")
        return 1

    totals, bad, lock = [0, 0, 0], [], threading.Lock()

    def run(item):
        label, file, folder, env, tests = item
        done = subprocess.run(
            [file, "--exact", "--test-threads", str(THREADS), *tests],
            cwd=folder, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
        )
        result = verdict(done.stdout, len(tests))
        with lock:
            if result:
                for i, count in enumerate(result):
                    totals[i] += count
            if result is None or result[1] or done.returncode:
                bad.append(label)
                print(f"\n==== {label}: exit code {done.returncode}\n{done.stdout}", flush=True)
            for line in done.stdout.splitlines():
                if f"running for over {SLOW} seconds" in line:
                    print(f"{label}: {line}", flush=True)

    started = time.time()
    with ThreadPoolExecutor(jobs) as pool:
        list(pool.map(run, work))
    wanted = sum(len(item[4]) for item in work)
    print(f"{wanted} tests: {totals[0]} passed, {totals[1]} failed, {totals[2]} ignored, "
          f"{wanted - sum(totals)} without a result, in {time.time() - started:.0f} s")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
