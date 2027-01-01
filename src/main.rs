#![windows_subsystem = "windows"]
mod measure;
mod reader;

fn main() {
    if std::env::args().any(|a| a == "--dump") { measure::dump(); }
}
