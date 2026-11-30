# C_Theme-rs — C_Theme viết lại bằng Rust

Bản chuyển đổi đầy đủ của **C_Theme** — bộ giao diện macOS cho Windows, gốc viết
bằng C++ (Win32 / Direct2D / DWM) — sang **Rust** dùng crate `windows`.

Gốc C++: `~/workspace/code/C_Theme` — xem thêm tại
https://github.com/giacongnguyen94-cmyk/C_Theme

> **Trạng thái trung thực:** khung cửa sổ Win32 và vòng lặp message của từng app
> đã được viết thật bằng crate `windows` (đăng ký class, `CreateWindowExW`,
> `GetMessageW`, `DllMain` thật cho 2 DLL). Phần vẽ Direct2D riêng của từng app
> vẫn là stub — xem `COVERAGE.md`. Các crate chạy được sẽ mở một cửa sổ trống,
> chưa có nội dung bên trong.

## Đã chuyển đổi

- **Portable / đã port xong:** `c-theme-comum` (anim, ajustes_arquivo,
  squircle / sombra-math), `c-theme-idioma` (12 ngôn ngữ), engine của
  `c-theme-calculadora` — kèm test.
- **App crates (21 crate):** mỗi app gốc có một crate riêng, xem bảng dưới.
  Khung Win32 thật; scene Direct2D của từng app vẫn là stub (`render_scene` /
  `stub()` trong từng crate, ghi rõ file gốc tương ứng).
- **Shell / Finder / menu / gancho:** là các crate riêng trong workspace
  (`c-theme-shell`, `c-theme-finder`, `c-theme-gancho`), xem `COVERAGE.md`.

| App gốc | Crate Rust | App gốc | Crate Rust |
|---|---|---|---|
| Ajustes | `c-theme-ajustes` | Relógio | `c-theme-relogio` |
| Monitor | `c-theme-monitor` | Clima | `c-theme-clima` |
| Terminal | `c-theme-terminal` | Contatos | `c-theme-contatos` |
| Notas | `c-theme-notas` | Fotos | `c-theme-fotos` |
| Captura | `c-theme-captura` | Time Machine | `c-theme-timemachine` |
| Preview | `c-theme-preview` | Música | `c-theme-musica` |
| Lembretes | `c-theme-lembretes` | QuickTime | `c-theme-quicktime` |
| Calendário | `c-theme-calendario` | Forçar Saída | `c-theme-forcar` |
| TextEdit | `c-theme-textedit` | Títulos | `c-theme-titulos` |
| Setup | `c-theme-setup` | Janelas (DLL) | `c-theme-janelas` |
| Diálogo (DLL) | `c-theme-dialogo` | | |

## Chưa xong / vẫn là stub

- Scene Direct2D của từng app (danh sách, editor, lưới ảnh, …) — cần port
  tiếp sau khi có xong các helper Direct2D của Finder.
- `src/tools/*.cpp` (bandeja_teste, dialogo_teste, menu_teste, perfil,
  svg2png): chưa bắt đầu, không có crate.
- Shell (64 file) và Finder (15 file): đã viết thật bằng crate `windows`
  (mọi hàm public trong `shell.h` / `finder.h` đều có mặt), chỉ còn một
  số hàm là stub có ghi rõ lý do — xem `COVERAGE.md`.

## Icons / assets — KHÔNG copy

Thư mục icons/assets **không được copy** sang repo này (gốc có thư mục
`icones/` ~64 MB). Muốn dùng icons, tham chiếu tới bản gốc:

- Local: `~/workspace/code/C_Theme/icones`
- GitHub: https://github.com/giacongnguyen94-cmyk/C_Theme

## Build (Windows)

```powershell
# 1. Cài Rust qua rustup: https://rustup.rs
# 2. Thêm target Windows MSVC:
rustup target add x86_64-pc-windows-msvc

# 3. Build toàn bộ workspace:
.\build.ps1
# hoặc build một target (tên target giống build.cmd gốc):
.\build.ps1 -Target ajustes
.\build.ps1 -Target apps
.\build.ps1 -Target janelas
# chỉ kiểm tra, không build:
.\build.ps1 -Target all -Check

# Tương đương bằng cargo:
cargo build --release --target x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc
```

Chạy test của các crate đã port xong:

```powershell
cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma
```

## Kiểm chứng (Verification) — 2026-11-30, kết quả thật

- `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`:
  **91/91 passed** (calculadora 54, comum 23, idioma 14).
- `cargo check --target x86_64-pc-windows-msvc` (toàn workspace):
  **0 lỗi** (còn 132 warning, hầu hết là unused import — không nghiêm
  trọng). Đã kiểm tra riêng từng crate trong cả 27 crate, vì một lần
  `cargo check` toàn workspace chỉ hiện một phần các crate lỗi mỗi lần
  chạy (cached diagnostics).
- `cargo build --release` / `.\build.ps1` trên Windows: **chưa chạy** —
  `cargo check` chỉ biên dịch chứ không link; cần chạy trên Windows để
  xác nhận build/link thật. Chi tiết stub còn lại xem `COVERAGE.md`.

---

# C_Theme-rs — C_Theme rewritten in Rust

A full conversion of **C_Theme** — a macOS-style theme for Windows, originally
written in C++ (Win32 / Direct2D / DWM) — to **Rust** using the `windows` crate.

Original C++: `~/workspace/code/C_Theme` — also at
https://github.com/giacongnguyen94-cmyk/C_Theme

> **Honest status:** each app's Win32 window shell and message loop are real,
> written with the `windows` crate (class registration, `CreateWindowExW`,
> `GetMessageW`, a real `DllMain` for the two DLLs). Each app's own Direct2D
> scene is still a stub — see `COVERAGE.md`. A built crate opens an empty
> window; it has no content inside yet.

## What is converted

- **Ported portable parts:** `c-theme-comum` (anim, ajustes_arquivo,
  squircle / sombra math), `c-theme-idioma` (12 languages), the
  `c-theme-calculadora` engine — with tests.
- **App crates (21 crates):** one crate per original app, see the table above.
  Real Win32 shell; each app's Direct2D scene is still a stub (`render_scene` /
  `stub()` in each crate, naming the original file it stands for).
- **Shell / Finder / menu / hook:** separate workspace crates
  (`c-theme-shell`, `c-theme-finder`, `c-theme-gancho`), see `COVERAGE.md`.

## What is still a stub / not started

- Each app's Direct2D scene (lists, editor, photo grid, …) — to be ported
  once the Finder Direct2D helpers land.
- `src/tools/*.cpp` (bandeja_teste, dialogo_teste, menu_teste, perfil,
  svg2png): not started, no crate.
- Shell (64 files) and Finder (15 files): written for real with the
  `windows` crate (every public function from `shell.h` / `finder.h`
  exists); only a few named functions remain stubs — see `COVERAGE.md`.

## Icons / assets — NOT copied

The icons/assets folder is **not copied** into this repo (the original
`icones/` folder is ~64 MB). Refer to the original instead:

- Local: `~/workspace/code/C_Theme/icones`
- GitHub: https://github.com/giacongnguyen94-cmyk/C_Theme

## Building (Windows)

```powershell
# 1. Install Rust via rustup: https://rustup.rs
# 2. Add the Windows MSVC target:
rustup target add x86_64-pc-windows-msvc

# 3. Build the whole workspace:
.\build.ps1
# or build one target (target names match the original build.cmd):
.\build.ps1 -Target ajustes
.\build.ps1 -Target apps
.\build.ps1 -Target janelas
# check only, without building:
.\build.ps1 -Target all -Check

# Plain cargo equivalents:
cargo build --release --target x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc
```

Run the tests of the ported crates:

```powershell
cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma
```

## Verification — 2026-11-30, real results

- `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`:
  **91/91 passed** (calculadora 54, comum 23, idioma 14).
- `cargo check --target x86_64-pc-windows-msvc` (whole workspace):
  **0 errors** (132 warnings remain, almost all unused imports —
  non-fatal). Each of the 27 crates was also checked individually,
  because one workspace `cargo check` run only surfaces a subset of
  failing crates per run (cached diagnostics).
- `cargo build --release` / `.\build.ps1` on Windows: **not run** —
  `cargo check` compiles but does not link; run on Windows to confirm
  a real build/link. Remaining stubs are listed in `COVERAGE.md`.
