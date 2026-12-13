fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if let Some(code) = obelus::cli::run(&arguments) {
        std::process::exit(code);
    }
    let hidden = arguments.get(1).map(String::as_str) == Some(obelus::HIDDEN_FLAG);
    let repo_path = arguments.iter().skip(1).map(String::as_str).find(|argument| *argument != obelus::HIDDEN_FLAG);
    obelus::run(repo_path, hidden);
}
