// Prevents an extra console window on Windows in release. Do not remove.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `jabuti-desktop --mcp [--db PATH]`: the read-only MCP server for AI assistants, no window.
    if std::env::args().any(|a| a == "--mcp") {
        std::process::exit(jabuti_desktop_lib::mcp());
    }
    jabuti_desktop_lib::run()
}
