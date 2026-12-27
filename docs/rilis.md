# Rilis

1. Samakan versi di `Cargo.toml` dan `interface/desktop/tauri.conf.json`, lalu jalankan `cargo check` supaya `Cargo.lock` ikut berubah.
2. Tulis perubahannya di `CHANGELOG.md`.
3. Kalau library berubah, jalankan `python tools/list_licenses.py`.
4. Jalankan `python tools/check_privacy.py --history`.
5. Commit, lalu push tag:

```sh
git tag v0.9.0
git push origin v0.9.0
```

GitHub Actions membuat installer dan `SHA256SUMS.txt`, lalu menaruhnya di rilis **draft**. Unduh dan pasang installer itu di Windows. Kalau aman, terbitkan rilisnya.

Buat installer di komputer sendiri:

```sh
python tools/fetch_pdfium.py
cargo install tauri-cli --version "^2" --locked
cd interface/desktop
cargo tauri build
```

Hasilnya di `target/release/bundle/nsis`.
