#!/usr/bin/env python3
"""Check every workspace crate on its own, the way a dependent builds it.

`cargo check --workspace` unifies features across all members, so a crate
that forgets to enable a feature it uses still compiles there because another
member enables it. This script runs `cargo check -p <crate>` per workspace
member, in three shapes:

* default features;
* `--no-default-features`;
* each feature alone (`--no-default-features --features <feature>`).

The crate list and features come from `cargo metadata`, so a new crate or
feature is covered without editing this script or the workflow.
"""

import argparse
import json
import subprocess
import sys


def workspace_crates():
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )
    members = set(metadata["workspace_members"])
    for package in metadata["packages"]:
        if package["id"] in members:
            features = sorted(name for name in package["features"] if name != "default")
            yield package["name"], features


def commands(cargo_args):
    for crate, features in sorted(workspace_crates()):
        base = ["cargo", "check", "-p", crate, *cargo_args]
        yield base
        yield [*base, "--no-default-features"]
        for feature in features:
            yield [*base, "--no-default-features", "--features", feature]


def main():
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0],
        epilog="Other arguments (e.g. --locked) are passed to every cargo check.",
    )
    parser.add_argument("--list", action="store_true", help="print the commands without running them")
    args, cargo_args = parser.parse_known_args()

    failed = []
    for command in commands(cargo_args):
        line = " ".join(command)
        if args.list:
            print(line)
            continue
        print(f"::group::{line}", flush=True)
        result = subprocess.run(command)
        print("::endgroup::", flush=True)
        if result.returncode != 0:
            failed.append(line)

    if failed:
        print("These crates do not build on their own:", file=sys.stderr)
        for line in failed:
            print(f"  {line}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
