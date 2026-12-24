#!/usr/bin/env python3
"""Says whether CI has passed for exactly these files, so that they aren't tested again.

Git gives the whole of a commit's files one number, its tree. A run counts if it was one of
this repository's own, passed, and had the same tree: a branch, `main` after the branch was
merged, and a tag then have one run between them. If anything can't be found out, it says
`needed=true`, and the tests run.
"""

import json
import os
import subprocess
import urllib.request


def is_tested(runs, repository, tree):
    """Whether one of these runs, as GitHub lists them, passed with this tree."""
    return any(
        run.get("conclusion") == "success"
        and run.get("event") in ("push", "pull_request")
        and (run.get("head_repository") or {}).get("full_name") == repository
        and (run.get("head_commit") or {}).get("tree_id") == tree
        for run in runs
    )


def main():
    try:
        repository = os.environ["GITHUB_REPOSITORY"]
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], text=True).strip()
        request = urllib.request.Request(
            f"{os.environ['GITHUB_API_URL']}/repos/{repository}/actions/workflows/ci.yml/runs?status=success&per_page=100",
            headers={"Authorization": f"Bearer {os.environ['GH_TOKEN']}", "Accept": "application/vnd.github+json"},
        )
        with urllib.request.urlopen(request, timeout=30) as answer:
            tested = is_tested(json.load(answer)["workflow_runs"], repository, tree)
    except Exception as error:  # Then it is better to test once too often.
        print(f"This couldn't be found out: {error}")
        tested = False
    print("These files have passed already." if tested else "These files need the tests.")
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(f"needed={'false' if tested else 'true'}\n")


if __name__ == "__main__":
    main()
