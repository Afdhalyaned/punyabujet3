# Tambah bank

## Lewat aplikasi, tanpa code

1. Buka **Rekening**, lalu bagian template mutasi.
2. Pilih satu contoh file mutasi.
3. Aplikasi menebak kolomnya. Betulkan kalau ada yang salah.
4. Lihat hasil cobanya, lalu simpan.

File berikutnya dari bank itu langsung kebaca. PDF harus berisi teks, bukan hasil scan.

Kalau mutasinya mencantumkan saldo, aplikasi mengecek jumlahnya. Kalau nggak ada saldo, kamu yang diminta memastikan jumlah transaksinya benar.

Jalan terakhir: isi **Template Excel** dari halaman Upload.

## Lewat code, jadi bawaan aplikasi

Buat bank yang bentuk mutasinya terlalu rumit buat template.

1. Bikin mutasi **karangan** yang bentuknya sama di `tests/make_statements.py`.
2. Tambah pembaca di `crates/infrastructure/src/readers`. Hasilnya `ParsedStatement`.
3. Kenali filenya dari isi halaman pertama di `readers/mod.rs`. Jangan dari nama file.
4. Daftarkan jenisnya di `ReaderKind` dan `data/banks.json`.
5. Tambah tes yang mencocokkan jumlah transaksi, saldo awal, dan saldo akhir.

Pembaca nggak boleh menebak. Kalau ada baris yang nggak dimengerti, laporkan sebagai baris yang nggak kebaca supaya filenya ditahan.
