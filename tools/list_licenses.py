"""Writes THIRD_PARTY_LICENSES.md: every library inside the app with its license.

Usage: python3 tools/list_licenses.py
Fails when a library has a license that does not fit the MIT license of this project.
"""
import json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FITTING = {"MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense", "CC0-1.0", "Unicode-3.0", "Unicode-DFS-2016", "MPL-2.0", "BSL-1.0", "CDLA-Permissive-2.0", "OpenSSL", "NCSA"}
HEAD = """# Third-party licenses

Created by `tools/list_licenses.py`. The app also contains:

- [PDFium](https://pdfium.googlesource.com/pdfium/) (BSD-3-Clause and Apache-2.0), text in `pdfium/PDFIUM_LICENSE.txt`
- [SQLite](https://sqlite.org) (public domain)
- The fonts [Inter](https://rsms.me/inter/) and [Poppins](https://fonts.google.com/specimen/Poppins) (SIL Open Font License 1.1) and a subset of [Roboto](https://fonts.google.com/specimen/Roboto) (Apache-2.0)

| Library | Version | License |
| --- | --- | --- |
"""


def fits(expression):
    """Tells whether at least one choice of a license expression fits."""
    choices = re.split(r"\s+OR\s+|/", expression.replace("(", "").replace(")", ""))
    return any(all(part.strip() in FITTING for part in choice.split(" AND ")) for choice in choices)


def main():
    """Asks cargo for the libraries of the Windows build and writes the table."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"]
    packages = json.loads(subprocess.run(command, cwd=ROOT, capture_output=True, check=True).stdout)["packages"]
    packages = sorted((package for package in packages if package["source"]), key=lambda package: (package["name"], package["version"]))
    unfit = [f"{package['name']} {package['version']}: {package['license']}" for package in packages if not fits(package["license"] or "")]
    if unfit:
        sys.exit("These licenses need a look:\n" + "\n".join(unfit))
    rows = [f"| [{package['name']}](https://crates.io/crates/{package['name']}/{package['version']}) | {package['version']} | {package['license']} |" for package in packages]
    (ROOT / "THIRD_PARTY_LICENSES.md").write_text(HEAD + "\n".join(rows) + "\n", encoding="utf-8")
    print(f"{len(rows)} libraries listed")


if __name__ == "__main__":
    main()
