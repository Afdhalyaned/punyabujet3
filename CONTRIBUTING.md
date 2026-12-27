# Ikut kontribusi

Lapor masalah, tambah bank, atau perbaiki code, semuanya boleh. Pakai AI juga boleh, asal kamu paham dan udah mengetes hasilnya.

## Jangan masukkan data asli

Repo ini publik, dan riwayat git nggak gampang dihapus. Mutasi, nama, nomor rekening, password, dan saldo asli **nggak boleh ada** di code, tes, gambar, atau issue. Pakai contoh karangan.

Sebelum push, jalankan:

```sh
python tools/check_privacy.py --history
```

Kamu bisa menulis kata pribadi, satu per baris, di `private/words.txt`. Folder `private` nggak ikut ke git.

## Siapkan

1. Pasang [Rust](https://rustup.rs), [kebutuhan Tauri](https://tauri.app/start/prerequisites/), dan Python 3.
2. `python tools/fetch_pdfium.py` buat mengambil pembaca PDF.
3. `cargo run --release -p desktop`

Di Windows, klik dua kali `Jalankan di Windows.bat` buat langkah 3.

## Tes

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

Tes layar butuh Linux atau WSL dengan Chrome:

```sh
pip install playwright openpyxl
cargo build --release -p bridge
python3 tests/screen_test.py
```

Contoh mutasi di `tests/statements` semuanya karangan, dibuat oleh `tests/make_statements.py`.

## Aturan code

- Nama di code pakai bahasa Inggris. Tulisan di layar cuma ada di `interface/web/copy/id.json`.
- Tiap fungsi punya komentar yang menjelaskan logikanya. Tanpa itu, build Rust gagal.
- Angka batas, kata kunci, dan nama bank ada di folder `data`, bukan di code.
- `crates/logic` nggak boleh kenal PDF, database, atau layar. Alasannya di [arsitektur](docs/arsitektur.md).
- Tulisan di layar santai, tapi jelas dan serius kalau soal hapus data, password, dan backup.

## Kirim perubahan

Satu pull request buat satu hal. Tulis apa yang berubah dan cara kamu mengetesnya. Kalau hitungannya berubah, tambah tes dengan angka yang bisa dihitung manual.
