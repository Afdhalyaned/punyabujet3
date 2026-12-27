<h1 align="center">Punya Bujet 3</h1>

<p align="center">Dashboard keuangan keluarga dari file mutasi bank.<br>Jalan di laptop sendiri, tanpa akun dan tanpa kirim data ke mana-mana.</p>

<p align="center">Bahasa Indonesia · <a href="README.en.md">English</a></p>

![Halaman Ringkasan dengan data karangan](docs/gambar/ringkasan.png)

> **Dibuat dengan AI.** Code, tampilan, tes, dan dokumentasi di repo ini ditulis oleh [Claude](https://claude.com) buatan Anthropic.
> Ide, arah produk, keputusan, dan tes manualnya dari manusia, pemilik repo ini. [Selengkapnya](#dibuat-dengan-ai)

Semua nama dan angka di gambar adalah karangan.

## Masalah yang diselesaikan

Uang keluarga biasanya kesebar di beberapa bank, dompet digital, dan kartu kredit. Tiap aplikasi cuma tahu bagiannya sendiri. Kalau dijumlah manual, uang yang cuma pindah antar rekening ikut kehitung sebagai pengeluaran.

Punya Bujet membaca file mutasi yang memang dikasih bank, lalu menggabungkannya jadi satu gambaran.

## Yang bisa dilakukan

- **Upload mutasi.** PDF, CSV, atau Excel, boleh banyak sekaligus. Rekening, kantong, dan pemiliknya muncul sendiri dari isi file.
- **Nggak kehitung dua kali.** File yang sama dilewati, dan pindahan antar rekening sendiri dipasangkan.
- **Dicek dulu.** File yang jumlahnya nggak cocok dengan saldo di mutasi ditahan, bukan disimpan setengah jadi.
- **Kategori otomatis.** Aturannya bisa diubah. Yang belum jelas masuk Kotak review.
- **Aset dan dashboard.** Aset bersih, arus uang, kebutuhan bulanan, peluang hemat, pelajaran, dan proyeksi. Bisa disimpan jadi PDF.
- **Data manual.** Emas, saldo rekening tanpa mutasi, gaji rutin, dana darurat, dan keterangan bulan.
- **Backup terkunci.** Dibuat otomatis dan bisa dipindah ke komputer lain pakai kode pemulihan.

| Arus uang | Peluang hemat |
| --- | --- |
| ![Arus uang](docs/gambar/arus-uang.png) | ![Hemat](docs/gambar/hemat.png) |

## Bank yang dikenal

| Asal | Yang dibaca |
| --- | --- |
| Mandiri | Tabungan dan kartu kredit (PDF) |
| Jago | Per kantong dan bulanan (PDF) |
| GoPay | Riwayat transaksi (PDF) |
| Bibit | Portofolio (PDF) |
| Bank lain | Ajarin sekali pakai contoh PDF, CSV, atau Excel. Bisa juga isi template Excel |

Bank bisa mengubah bentuk mutasinya kapan saja. Kalau tiba-tiba nggak kebaca, [laporin di sini](../../issues) tanpa melampirkan mutasi asli.

## Pasang di Windows

1. Ambil file `setup.exe` di [halaman rilis](../../releases).
2. Buka filenya dan ikuti langkahnya. Nggak perlu akses admin.
3. Windows mungkin menampilkan peringatan SmartScreen, karena installernya belum ditandatangani. Cocokkan dulu kodenya dengan `SHA256SUMS.txt` di halaman rilis. Kalau sama, klik **More info**, lalu **Run anyway**.

Butuh Windows 10 atau 11 (64-bit). Setelah terpasang, lanjut ke [panduan pakai](docs/panduan.md).

## Privasi

Nggak ada server, akun, iklan, atau pelacak. Database dan backup dienkripsi, dan kuncinya terikat ke akun Windows kamu. File PDF-nya nggak ikut disimpan. Detail dan batasannya ada di [PRIVACY.md](PRIVACY.md).

## Status

Versi 0.9.0, belum 1.0. Semua fitur yang direncanakan udah ada dan lolos tes otomatis, tapi masih dites manual. **Cocokkan angkanya dengan mutasi asli sebelum dipakai buat ambil keputusan.** Isinya bukan saran keuangan.

## Dokumentasi

| Dokumen | Isi |
| --- | --- |
| [Panduan pakai](docs/panduan.md) | Dari upload pertama sampai backup |
| [Arsitektur](docs/arsitektur.md) | Susunan code dan alasannya |
| [Tambah bank](docs/tambah-bank.md) | Lewat aplikasi atau lewat code |
| [Rilis](docs/rilis.md) | Cara bikin versi baru |
| [Ikut kontribusi](CONTRIBUTING.md) | Build, tes, dan aturan code |
| [Riwayat versi](CHANGELOG.md) | Apa yang berubah |
| [Keamanan](SECURITY.md) | Cara lapor celah keamanan |

## Dibuat dengan AI

| Bagian | Siapa |
| --- | --- |
| Ide, kebutuhan, dan keputusan produk | Manusia |
| Spesifikasi, desain, code, tes otomatis, dan dokumentasi | Claude, diarahkan lewat percakapan |
| Tes manual di Windows | Manusia, dibantu Claude |

Codenya **belum diaudit pihak lain**. Kalau kamu nemu yang salah, kabarin lewat [issue](../../issues).

## Lisensi

[MIT](LICENSE). Daftar library ada di [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Font: Inter dan Poppins (SIL Open Font License), serta sebagian Roboto (Apache License 2.0).

Proyek ini nggak berafiliasi dengan bank, dompet digital, atau aplikasi investasi mana pun. Nama merek milik pemiliknya masing-masing, dan dipakai cuma buat menjelaskan file yang bisa dibaca. Proyek ini juga bukan produk resmi Anthropic.
