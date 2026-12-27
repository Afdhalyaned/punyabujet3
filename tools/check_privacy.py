"""Refuses to let personal financial data into the repository.

Looks at every file git knows, plus every version in its history with --history. Checks for:
  1. Statements and databases outside tests/statements.
  2. Long account numbers, e-mail addresses and Indonesian phone numbers.
  3. Words from private/words.txt, one per line. That file is never committed, so everybody can list
     the names and passwords of their own family there.

Usage: python3 tools/check_privacy.py [--history]
"""
import pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FORBIDDEN_FILES = re.compile(r"\.(pdf|xlsx|csv|pb3|pb3backup|sqlite|db)$", re.IGNORECASE)
ALLOWED_FILES = re.compile(r"^(tests/statements/|data/statement_template\.xlsx$)")
TEXT_FILES = re.compile(r"\.(rs|js|json|py|md|css|html|toml|yml|yaml|sql|bat|txt)$|^LICENSE$")
SKIPPED_FILES = re.compile(r"^(Cargo\.lock|THIRD_PARTY_LICENSES\.md|interface/desktop/gen/)")
PATTERNS = {
    "account number": re.compile(r"(?<![\w.\-#])\d{10,16}(?![\w.\-])"),
    "e-mail address": re.compile(r"[\w.+-]+@[\w-]+\.[a-z]{2,}(?![\w/])", re.IGNORECASE),
    "phone number": re.compile(r"(?<!\d)(\+62|08)\d{8,11}(?!\d)"),
}
#: Made-up numbers of the tests, round numbers, and addresses that belong to nobody.
HARMLESS = re.compile(r"^(1000000000\d\d|900000000\d|123000000\d+|777000\d+|4000\d{12}|0011223344|081234567890|\+?62800000\d+|20270101\d+|0+|\d0{9,}|\d{4,7}0{6,}|.*@example\.(com|invalid)|noreply@.*)$")


def git(*arguments):
    """Runs git and returns its output."""
    return subprocess.run(["git", "-C", str(ROOT), *arguments], capture_output=True, check=True).stdout


def read_words():
    """Reads the private words, if there are any."""
    path = ROOT / "private" / "words.txt"
    lines = path.read_text(encoding="utf-8").splitlines() if path.exists() else []
    return [line.strip().lower() for line in lines if len(line.strip()) > 2]


def check(name, content, words):
    """Returns the problems of one file. The found text itself is never printed."""
    if FORBIDDEN_FILES.search(name) and not ALLOWED_FILES.search(name):
        return [f"{name}: this kind of file may hold real data"]
    if SKIPPED_FILES.search(name) or not TEXT_FILES.search(name):
        return []
    problems = []
    for number, line in enumerate(content.decode("utf-8", "replace").splitlines(), 1):
        for label, pattern in PATTERNS.items():
            if any(not HARMLESS.match(found.group()) for found in pattern.finditer(line)):
                problems.append(f"{name}:{number}: looks like a personal {label}")
        if any(re.search(rf"\b{re.escape(word)}\b", line.lower()) for word in words):
            problems.append(f"{name}:{number}: holds a private word")
    return problems


def main():
    """Checks all files and ends with an error when something was found."""
    words, problems = read_words(), []
    for name in git("ls-files", "-z").decode().split("\0"):
        if name and (ROOT / name).is_file():
            problems += check(name, (ROOT / name).read_bytes(), words)
    if "--history" in sys.argv:
        for line in git("rev-list", "--objects", "--all").decode().splitlines():
            blob, _, name = line.partition(" ")
            if name and git("cat-file", "-t", blob).strip() == b"blob":
                problems += [f"history {blob[:8]} {problem}" for problem in check(name, git("cat-file", "blob", blob), words)]
    print("\n".join(problems) or "no private data found")
    sys.exit(bool(problems))


if __name__ == "__main__":
    main()
