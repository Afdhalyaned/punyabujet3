@echo off
rem Builds Punya Bujet 3 on this computer and starts it.
rem Needs Rust and the Visual Studio C++ Build Tools. Tells what is missing.
setlocal
title Punya Bujet 3
cd /d "%~dp0"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"

where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust belum terpasang. Pasang dulu, tutup jendela ini, lalu klik file ini lagi.
  goto failed
)
if not exist "vendor\pdfium\pdfium.dll" (
  echo File vendor\pdfium\pdfium.dll nggak ada. Extract ulang zip-nya sampai lengkap.
  goto failed
)

echo Lagi menyiapkan aplikasinya. Yang pertama kali agak lama, jangan ditutup ya.
cargo build --release --locked -p desktop
if errorlevel 1 (
  echo.
  echo Gagal. Kalau di atas ada tulisan "link.exe not found", berarti Visual Studio Build Tools belum terpasang.
  echo Selain itu, foto atau salin tulisan di jendela ini, lalu laporkan di halaman Issues GitHub.
  goto failed
)

if not exist "Aplikasi\pdfium" mkdir "Aplikasi\pdfium"
copy /y "target\release\punya-bujet-3.exe" "Aplikasi\Punya Bujet 3.exe" >nul
if errorlevel 1 (
  echo Aplikasinya masih kebuka. Tutup dulu, lalu klik file ini lagi.
  goto failed
)
copy /y "vendor\pdfium\pdfium.dll" "Aplikasi\pdfium\pdfium.dll" >nul
if errorlevel 1 goto failed
echo Beres. Selanjutnya buka langsung dari folder Aplikasi.
start "" "Aplikasi\Punya Bujet 3.exe"
exit /b 0

:failed
echo.
pause
exit /b 1
