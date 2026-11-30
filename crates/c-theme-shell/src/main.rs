#![windows_subsystem = "windows"]

//! `c-theme-shell` binary — mirrors `src/shell/main.cpp` (`wWinMain`).

fn main() {
    std::process::exit(c_theme_shell::run());
}
