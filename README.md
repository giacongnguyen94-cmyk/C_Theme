# C_Theme-rs — C_Theme viết lại bằng Rust

Bản chuyển đổi đầy đủ của **C_Theme** — bộ giao diện macOS cho Windows, gốc viết
bằng C++ (Win32 / Direct2D / DWM) — sang **Rust** dùng crate `windows`.

Gốc C++: `~/workspace/code/C_Theme` — xem thêm tại
https://github.com/giacongnguyen94-cmyk/C_Theme

> **Trạng thái trung thực (cập nhật 2026-11-30, pass 3):** khung cửa sổ Win32
> và vòng lặp message của từng app đã được viết thật bằng crate `windows`,
> scene Direct2D riêng của từng app cũng đã implement thật (dữ liệu
> thật + tương tác thật), và cả 7 điểm `unimplemented!()` thật còn lại
> từ pass 2 nay đã fix xong (bluetooth/wifi-connect, editor ảnh WIC,
> rich-text notas, overlay title-bar, context menu Explorer, các
> subsystem của shell, phát nhạc WinRT MediaPlayer, render PDF,
> autostart/file associations — xem `COVERAGE.md`). Chỉ còn 53 stub
> `#[cfg(not(windows))]` có chủ đích mà nhánh Windows của chúng đã là
> implementation thật, nên không còn `unimplemented!()` nào chạm tới
> được trên bản build Windows. Release build đã link thành công trên
> Linux bằng rust-lld + thư viện Windows SDK từ xwin (27 exe + 3 dll),
> nhưng chưa có máy Windows thật để chạy thử — xem `COVERAGE.md`.

## Đã chuyển đổi

- **Portable / đã port xong:** `c-theme-comum` (anim, ajustes_arquivo,
  squircle / sombra-math), `c-theme-idioma` (12 ngôn ngữ), engine của
  `c-theme-calculadora` — kèm test.
- **App crates (21 crate):** mỗi app gốc có một crate riêng, xem bảng dưới.
  Khung Win32 thật; scene Direct2D của từng app đã implement thật từ pass 2
  (2026-11-30), chỉ còn vài gap nhỏ có ghi rõ trong `COVERAGE.md`.
- **Tools:** 5 file `src/tools/*.cpp` đã port thành crate `c-theme-tools`
  (5 binary: bandeja-teste, dialogo-teste, menu-teste, perfil, svg2png);
  `build.ps1 -Target bandeja` build thật.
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

- Không còn `unimplemented!()` nào chạm tới được trên bản build
  Windows — chỉ còn 53 stub `#[cfg(not(windows))]` có chủ đích.
  Một số phần vẫn là bản rút gọn có ghi rõ trong `COVERAGE.md`:
  renderer kính liquid-glass của menu ngữ cảnh (menu hiện là popup
  Win32 native với cùng item/lệnh thật), strip overlay + vẽ Direct2D
  của barras, effect-graph frost của vidro_wuc, style của notas chưa
  lưu xuống đĩa và chưa vẽ lên canvas Direct2D, thumbnail của lưới
  thư viện fotos, autostart dùng Run key thay cho Task Scheduler.
- Chưa chạy thử trên máy Windows thật: các binary đã link thành công
  (rust-lld + xwin) nhưng chưa được chạy; cần chạy `.\build.ps1` trên
  Windows để xác nhận runtime.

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

## Kiểm chứng (Verification) — 2026-11-30, kết quả thật (pass 3)

- `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`:
  **162/162 passed** (calculadora 54, comum 94 — 23 cũ + 71 mới, idioma 14).
- `cargo check --target x86_64-pc-windows-msvc` (toàn workspace):
  **0 lỗi** (29 crate, còn warning, hầu hết là unused import — không
  nghiêm trọng).
- `cargo build --release` / `.\build.ps1` trên Windows: **đã link thành công
  trên Linux** bằng rust-lld + thư viện Windows SDK thật từ xwin
  (27 exe + 3 dll, đều là PE32+ x86-64) — nhưng chưa chạy thử trên máy
  Windows thật, nên runtime vẫn cần xác nhận. Chi tiết stub còn lại xem `COVERAGE.md`.

---

# C_Theme-rs — C_Theme rewritten in Rust

A full conversion of **C_Theme** — a macOS-style theme for Windows, originally
written in C++ (Win32 / Direct2D / DWM) — to **Rust** using the `windows` crate.

Original C++: `~/workspace/code/C_Theme` — also at
https://github.com/giacongnguyen94-cmyk/C_Theme

> **Honest status (updated 2026-11-30, pass 3):** each app's Win32 window
> shell and message loop are real, written with the `windows` crate, each
> app's own Direct2D scene is implemented for real (real data + real
> interaction), and all 7 real `unimplemented!()` points left from pass 2
> are now fixed (bluetooth/wifi-connect, WIC photo editor, notas
> rich-text, title-bar overlay, Explorer context menu, shell subsystems,
> WinRT MediaPlayer playback, PDF rendering, autostart/file associations
> — see `COVERAGE.md`). Only the 53 intentional `#[cfg(not(windows))]`
> stubs remain, whose Windows branch is a real implementation, so no
> `unimplemented!()` is reachable on a Windows build. The release build
> linked successfully on Linux with rust-lld + real Windows SDK libs from
> xwin (27 exe + 3 dll), but no binary has been run on a real Windows
> machine yet.

## What is converted

- **Ported portable parts:** `c-theme-comum` (anim, ajustes_arquivo,
  squircle / sombra math), `c-theme-idioma` (12 languages), the
  `c-theme-calculadora` engine — with tests.
- **App crates (21 crates):** one crate per original app, see the table above.
  Real Win32 shell; each app's Direct2D scene has been implemented for real
  since pass 2 (2026-11-30), with only a few documented gaps — see `COVERAGE.md`.
- **Tools:** the 5 `src/tools/*.cpp` files are ported as the `c-theme-tools`
  crate (5 binaries: bandeja-teste, dialogo-teste, menu-teste, perfil,
  svg2png); `build.ps1 -Target bandeja` builds them for real.
- **Shell / Finder / menu / hook:** separate workspace crates
  (`c-theme-shell`, `c-theme-finder`, `c-theme-gancho`), see `COVERAGE.md`.

## What is still a stub / not started

- No `unimplemented!()` is reachable on a Windows build — only the 53
  intentional `#[cfg(not(windows))]` stubs remain. Some parts are still
  reduced-scope implementations, documented in `COVERAGE.md`: the
  liquid-glass renderer of the context menu (the menu shown is the
  native Win32 popup with the same items/commands), the barras title
  strip paint, the vidro_wuc frost effect-graph, notas styles not yet
  persisted to disk or drawn on the Direct2D canvas, fotos library
  thumbnails, autostart via the Run key instead of Task Scheduler.
- Not run on a real Windows machine yet: the binaries linked successfully
  (rust-lld + xwin) but have not been executed; run `.\build.ps1` on
  Windows to confirm runtime behaviour.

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

## Verification — 2026-11-30, real results (pass 3)

- `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`:
  **162/162 passed** (calculadora 54, comum 94 — 23 old + 71 new, idioma 14).
- `cargo check --target x86_64-pc-windows-msvc` (whole workspace):
  **0 errors** (29 crates; warnings remain, almost all unused imports —
  non-fatal).
- `cargo build --release` / `.\build.ps1` on Windows: **linked successfully
  on Linux** with rust-lld + real Windows SDK libs from xwin (27 exe +
  3 dll, all PE32+ x86-64) — but not yet run on a real Windows machine,
  so runtime behaviour still needs confirmation. Remaining stubs are
  listed in `COVERAGE.md`.
