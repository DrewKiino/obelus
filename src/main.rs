fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if let Some(code) = obelus::cli::run(&arguments) {
        std::process::exit(code);
    }
    obelus::run();
}
