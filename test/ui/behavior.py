#!/usr/bin/env python3
"""What the menu does, without how it looks.

    behavior.py extract RECORDING            print only the behavior
    behavior.py compare EXPECTED RECORDING   both can be compressed

A recording of ui.c has both. The behavior is the state after each key, the
functions that were called and the files that were written. The rest is the tree
of objects and the sum of the pixels.

expected/behavior-*.txt.gz is from before the menu was redesigned. Never record
it again: it is the proof that each press still does the same.

Where the redesign changes what a press does, ui.c says so with a line "changed
on purpose", and the comparison of that story ends there. How much was compared
is printed, and must not become less than LEAST.
"""
import gzip
import re
import sys

DRAWN = re.compile(r" *(hidden|\w+ -?\d+,-?\d+ -?\d+x-?\d+ flags [0-9a-f]+ state .*)$")
END = re.compile(r"\d+ lines, pixels [0-9a-f]{8}$")
ON_PURPOSE = "changed on purpose"
LEAST = 0.98


def behavior(path):
    """The lines of each story."""
    with (gzip.open if path.endswith(".gz") else open)(path, "rt", errors="replace") as file:
        stories, drawn = [], False
        for line in file:
            line = line.rstrip("\n")
            if line.startswith("== story"):
                stories.append([])
                drawn = False
            if END.match(line):
                drawn = False
            elif drawn or DRAWN.match(line):
                drawn = True  # Texts can have more than one line, so until the end.
            else:
                stories[-1].append(line)
    return stories


def compare(expected, got):
    expected, got = behavior(expected), behavior(got)
    if len(expected) != len(got):
        print("%d stories instead of %d" % (len(got), len(expected)))
        return 1
    keys = compared = failed = 0
    reasons = {}
    for old, new in zip(expected, got):
        keys += sum(line.startswith("-- ") for line in old)
        for number, (before, after) in enumerate(zip(old + [None], new + [None])):
            if after and after.startswith(ON_PURPOSE):
                reasons[after] = reasons.get(after, 0) + 1
                break
            if before != after:
                failed += 1
                if failed <= 5:
                    print("%s, line %d:" % (old[0], number))
                    print("".join("    %s\n" % line for line in old[max(0, number - 6):number]), end="")
                    print("  - %s\n  + %s" % (before, after))
                break
            compared += (before or "").startswith("-- ")
    for reason, count in sorted(reasons.items()):
        print("%s: %d stories" % (reason, count))
    print("%d of %d keys do the same, %d stories differ" % (compared, keys, failed))
    return 1 if failed or compared < LEAST * keys else 0


if __name__ == "__main__":
    if sys.argv[1] == "extract":
        for story in behavior(sys.argv[2]):
            print("\n".join(story))
    else:
        sys.exit(compare(*sys.argv[2:]))
