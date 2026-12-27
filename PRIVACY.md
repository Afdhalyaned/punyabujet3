# Privasi

Singkatnya: data keuangan kamu tetap di komputer kamu.

## Yang disimpan

- **Transaksi, saldo, dan pengaturan**, di folder `%LOCALAPPDATA%\id.punyabujet.app`.
- **Password PDF** yang pernah kamu isi, supaya bulan depan nggak perlu ngetik lagi. Disimpan di dalam database yang terenkripsi.
- **Backup otomatis**, di folder yang sama. Jumlahnya bisa diatur.

File mutasi aslinya nggak disalin. Aplikasi cuma mengambil isinya.

## Cara dikunci

- Database dan backup dienkripsi dengan XChaCha20-Poly1305. Tiap profil punya kunci sendiri.
- Di Windows, kuncinya dilindungi DPAPI, jadi terikat ke akun Windows kamu.
- Kode pemulihan **adalah kuncinya dalam bentuk tulisan**. Siapa pun yang punya kode ini dan file backup-nya bisa membuka semua data.

## Yang nggak dilakukan

Aplikasi ini nggak punya server, akun, iklan, analitik, atau cek versi otomatis. Halamannya juga cuma boleh memuat isi dari aplikasi sendiri.

## Batasannya

- Siapa pun yang bisa masuk ke akun Windows kamu bisa membuka aplikasinya. Kunci layar kalau ditinggal.
- Enkripsi nggak melindungi dari virus yang jalan di akun Windows kamu.
- Hasil ekspor Excel dan PDF **nggak terkunci**. Simpan baik-baik.
- Tampilan aplikasi memakai Microsoft WebView2. Installer mengunduhnya dari Microsoft kalau belum ada, dan komponen itu ikut ketentuan Microsoft.

## Hapus data

Hapus profil dari layar awal. Untuk profil asli, aplikasi minta tempat buat menyimpan satu backup dulu. Kalau aplikasinya dicopot, data tetap ada kecuali kamu mencentang pilihan hapus data.
