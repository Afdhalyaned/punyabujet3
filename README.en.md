<h1 align="center">Punya Bujet 3</h1>

<p align="center">A family finance dashboard built from bank statements.<br>Runs on your own laptop. No account, and no data sent anywhere.</p>

<p align="center"><a href="README.md">Bahasa Indonesia</a> · English</p>

![The Summary page with made-up data](docs/gambar/ringkasan.png)

> **Made with AI.** The code, screens, tests and documentation in this repository were written by [Claude](https://claude.com), made by Anthropic.
> The idea, product direction, decisions and manual testing came from a person, the owner of this repository.

All names and amounts in the pictures are made up. The app itself is in Indonesian.

## What it does

- Reads PDF, CSV and Excel statements. Accounts, pockets and owners appear by themselves.
- Skips what was already uploaded, and pairs transfers between your own accounts.
- Holds back files whose totals do not match the printed balances.
- Gives every transaction a category from rules you can change, and asks when it is unsure.
- Shows net worth, money flow, monthly needs, saving ideas, lessons and a projection, and prints them to PDF.
- Keeps encrypted backups that open on another computer with a recovery code.

Built-in readers: Mandiri (savings, credit card), Jago, GoPay and Bibit. Any other bank can be taught once from a sample file, or entered through an Excel template.

## Install on Windows

Download `setup.exe` from the [releases](../../releases). It needs Windows 10 or 11 (64-bit) and no admin rights. The installer is not signed, so SmartScreen may warn. Compare the file with `SHA256SUMS.txt` first, then choose **More info** and **Run anyway**.

## Status

Version 0.9.0. All planned features exist and pass the automated tests. Manual testing goes on. Compare the numbers with your statements before you rely on them. Nothing here is financial advice, and the code has not been audited by anyone else.

## Build

1. Install [Rust](https://rustup.rs), the [Tauri prerequisites](https://tauri.app/start/prerequisites/) and Python 3.
2. `python tools/fetch_pdfium.py`
3. `cargo run --release -p desktop`

More in [CONTRIBUTING.md](CONTRIBUTING.md) (Indonesian). Code and comments are in English.

## Privacy and license

There is no server, account or tracker. The database and backups are encrypted, and the key is tied to your Windows account. See [PRIVACY.md](PRIVACY.md) (Indonesian).

Licensed under [MIT](LICENSE). Libraries are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Fonts: Inter and Poppins (SIL Open Font License), and a subset of Roboto (Apache License 2.0). This project is not affiliated with any bank, wallet or investment app, and it is not an official Anthropic product.
