# Arsitektur

Rust dan [Tauri 2](https://tauri.app), dengan layar HTML, CSS, dan JavaScript tanpa framework. Satu aplikasi, satu file database per profil, tanpa server.

```mermaid
flowchart LR
  web["interface/web<br>layar"] --> desktop["interface/desktop<br>jendela Tauri"]
  desktop --> bridge["interface/bridge<br>perintah ke use case"]
  bridge --> logic["crates/logic<br>aturan dan hitungan"]
  bridge --> infra["crates/infrastructure<br>PDF, Excel, enkripsi, SQLite"]
  infra --> logic
  logic --> model["crates/model<br>bentuk data"]
  infra --> model
```

Panah berarti "boleh memakai". `logic` cuma menulis kebutuhannya di `ports.rs`, dan `infrastructure` yang memenuhinya. Jadi aturan keuangan bisa dites tanpa file, database, atau layar.

## Dari file ke angka

```mermaid
flowchart LR
  file[File mutasi] --> read[Baca] --> check[Cocokkan dengan saldo] --> save[Simpan transaksi]
  save --> pair[Pasangkan transfer] --> rule[Kasih kategori] --> journal[Buat jurnal] --> report[Aset dan dashboard]
```

Transaksi asli nggak pernah diubah. Koreksi dan aturan disimpan terpisah, lalu jurnal dihitung ulang tiap ada perubahan. Karena itu upload bisa dibatalkan dan aturan bisa diganti kapan saja.

## Folder

| Folder | Tanggung jawab | Boleh memakai |
| --- | --- | --- |
| `crates/model` | Bentuk data | Nggak ada |
| `crates/logic` | Satu fungsi per fitur, semua aturan dan hitungan | `model` |
| `crates/infrastructure` | PDF, Excel, enkripsi, SQLite, file | `model`, `logic` |
| `interface/bridge` | Perintah layar ke use case, hasilnya ke JSON | Semua di atas |
| `interface/desktop` | Jendela aplikasi | `bridge` |
| `interface/web` | Layar. Semua kalimat di `copy/id.json` | Perintah saja |
| `data` | Kategori, aturan, bank, dan pengaturan bawaan | |

## Keputusan penting

- **Pembukuan berpasangan di belakang layar.** Tiap transaksi punya dua sisi, jadi laporan bisa saling dicek. Istilahnya nggak muncul di layar.
- **Simpan dengan aman.** Perubahan dikerjakan di salinan. Data yang lama baru diganti setelah file baru berhasil ditulis.
- **Tanpa master data di awal.** Rekening, kantong, dan pemilik dibuat dari isi file.
- **Nomor "FSD 3.4"** di komentar adalah nomor fitur di spesifikasi produk, yang nggak ikut di repo.
