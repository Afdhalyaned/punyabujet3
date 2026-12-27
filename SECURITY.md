# Keamanan

Punya Bujet dibuat dengan AI dan belum pernah diaudit pihak lain. Laporan kamu sangat membantu.

## Cara lapor

Jangan tulis celah keamanan di issue publik. Pakai tab **Security** di repo ini, lalu **Report a vulnerability**. Sertakan versi aplikasi, langkah mengulanginya, dan dampaknya. Pakai data karangan.

**Jangan pernah kirim** mutasi asli, password, kode pemulihan, atau file `.pb3backup`.

## Versi yang didukung

Cuma rilis terbaru.

## Yang termasuk celah

- Database atau backup bisa dibuka tanpa akun Windows atau kode pemulihan
- File mutasi yang dibuat khusus bisa menjalankan program atau merusak data
- Data terkirim ke luar komputer

Akses dari orang yang udah masuk ke akun Windows kamu nggak termasuk, karena memang di luar perlindungan aplikasi. Lihat [PRIVACY.md](PRIVACY.md).
