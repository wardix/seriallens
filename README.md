# 🔍 SerialLens API

**SerialLens** adalah web service super ringan yang dibangun dengan **Rust**, **Axum**, dan **Anthropic Claude** untuk mengekstraksi nomor seri (*serial number*) dan MAC Address dari gambar secara otomatis dengan akurasi tinggi.

## 🚀 Fitur Utama
- **OCR Cerdas:** Menggunakan model Claude (default: `claude-haiku-5-5`) untuk membaca gambar.
- **Ringan & Cepat:** Berjalan sebagai *native binary* **Rust** menggunakan framework **Axum** & **Tokio** tanpa ketergantungan runtime eksternal.
- **Mudah Digunakan:** Cukup satu endpoint `POST` dengan `multipart/form-data` untuk mendapatkan hasil.
- **Konfigurasi Fleksibel:** Atur Port, Model, dan API Key melalui environment variables (`.env`).

## 🛠️ Persiapan

1. **Instal Rust Toolchain**
   Pastikan Anda sudah menginstal [Rust](https://www.rust-lang.org/tools/install) (`cargo` & `rustc`).

2. **Konfigurasi Environment**
   Salin file contoh `.env.example` ke `.env` dan masukkan API Key Anthropic Anda.
   ```bash
   cp .env.example .env
   ```
   Isi `ANTHROPIC_API_KEY` di dalam file `.env`.

## 🏃 Menjalankan Server

Untuk mode pengembangan:
```bash
cargo run
```

Untuk build produksi (*release binary*):
```bash
cargo build --release
./target/release/seriallens
```

Untuk menjalankan unit & integration test:
```bash
cargo test
```

## 📮 API Endpoints

### 1. Welcome Message
- **URL:** `/`
- **Method:** `GET`
- **Response:** `SerialLens API is running! 🔍`

### 2. Extract Serial Number
- **URL:** `/extract-serial`
- **Method:** `POST`
- **Body:** `multipart/form-data`
- **Fields:**
  - `image`: (File gambar JPG/PNG/WEBP, maks. 20 MB)

#### Contoh Request (cURL):
```bash
curl -X POST -H "x-api-key: KEY_ANDA" -F "image=@/path/ke/foto_serial.jpg" http://localhost:3000/extract-serial
```

#### Contoh Response:
```json
{
  "success": true,
  "found": true,
  "serial_number": "SN1234567890"
}
```

Jika tidak ditemukan, `found` bernilai `false` dan `serial_number` bernilai `null`.

### 3. Extract MAC Address
- **URL:** `/extract-mac`
- **Method:** `POST`
- **Body:** `multipart/form-data`
- **Fields:**
  - `image`: (File gambar JPG/PNG/WEBP, maks. 20 MB)

#### Contoh Request (cURL):
```bash
curl -X POST -H "x-api-key: KEY_ANDA" -F "image=@/path/ke/foto_mac.jpg" http://localhost:3000/extract-mac
```

#### Contoh Response:
```json
{
  "success": true,
  "found": true,
  "mac_address": "00:1A:2B:3C:4D:5E"
}
```

Jika tidak ditemukan, `found` bernilai `false` dan `mac_address` bernilai `null`.

## 🔐 Keamanan (API Key)
Endpoint `/extract-*` dilindungi API Key jika `API_KEY` diisi di `.env`. Kirim nilainya lewat header `x-api-key`.
Jika kunci tidak ada atau tidak cocok, server merespons `401 Unauthorized`.
Jika `API_KEY` dikosongkan, proteksi nonaktif dan server akan mencatat peringatan saat startup.

## ⚙️ Variabel Lingkungan (.env)
- `PORT`: Port server (default: `3000`)
- `ANTHROPIC_API_KEY`: Kunci API dari Anthropic Console.
- `CLAUDE_MODEL`: Model yang digunakan (default: `claude-haiku-5-5`).
- `API_KEY`: Kunci untuk mengakses endpoint `/extract-*` lewat header `x-api-key`. Kosongkan untuk menonaktifkan.

---
Dibuat dengan ❤️ menggunakan [Rust](https://www.rust-lang.org) & [Axum](https://github.com/tokio-rs/axum).
