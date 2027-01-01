#![windows_subsystem = "windows"]
mod measure;
mod reader;
mod watch;

fn main() {
    if std::env::args().any(|a| a == "--dump") { measure::dump(); }
}
