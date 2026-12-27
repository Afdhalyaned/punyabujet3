"""Downloads the PDFium library into vendor/pdfium and checks that it is the expected file.

Usage: python3 tools/fetch_pdfium.py
"""
import hashlib, io, pathlib, platform, sys, tarfile, urllib.request

BUILD = "8230"
URL = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F{build}/pdfium-{name}.tgz"
#: Archive name, file inside, and its SHA-256. The Linux file only serves development and tests, so it is not pinned.
FILES = {
    "Windows": ("win-x64", "bin/pdfium.dll", "1e87882fd4e480fc1ced12d6fb5c1b39f0d920f00a228832422cc8bbc128cb8f"),
    "Linux": ("linux-x64", "lib/libpdfium.so", None),
}


def main():
    """Fetches the library for this computer and refuses a file with another fingerprint."""
    if platform.system() not in FILES:
        sys.exit(f"No PDFium build is set up for {platform.system()}.")
    name, member, expected = FILES[platform.system()]
    target = pathlib.Path(__file__).resolve().parent.parent / "vendor" / "pdfium"
    archive = tarfile.open(fileobj=io.BytesIO(urllib.request.urlopen(URL.format(build=BUILD, name=name)).read()))
    content = archive.extractfile(member).read()
    found = hashlib.sha256(content).hexdigest()
    if expected and found != expected:
        sys.exit(f"{member} has an unexpected fingerprint: {found}")
    target.mkdir(parents=True, exist_ok=True)
    (target / pathlib.Path(member).name).write_bytes(content)
    (target / "PDFIUM_LICENSE.txt").write_bytes(archive.extractfile("LICENSE").read())
    print(f"PDFium {BUILD} is ready in {target}")


if __name__ == "__main__":
    main()
