//! Binary entry for the Finder (`src/finder/main.cpp` `wWinMain`).

#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(c_theme_finder::run());
}
