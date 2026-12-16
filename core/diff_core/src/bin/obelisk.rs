use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use diff_core::{DEFAULT_MODEL, Fonts, Range, Sequences};

const SEQUENCES_JSON: &str = "sequences.json";
const SEQUENCES_SVG: &str = "sequences.svg";

#[derive(Parser)]
#[command(name = "obelisk", version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    read: ReadArgs,
}

#[derive(Subcommand)]
enum Command {
    Draw(DrawArgs),
}

#[derive(Args)]
struct ReadArgs {
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[arg(long)]
    base: Option<String>,
    #[arg(long, default_value = "HEAD")]
    head: String,
    #[arg(long, default_value = ".")]
    out: PathBuf,
    #[arg(long, default_value = DEFAULT_MODEL)]
    model: String,
    #[arg(long)]
    exclude: Vec<String>,
}

#[derive(Args)]
struct DrawArgs {
    sequences: PathBuf,
    #[arg(long, default_value = ".")]
    out: PathBuf,
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

fn draw_into(sequences: &Sequences, out: &Path) -> Result<(), String> {
    for problem in diff_core::problems(sequences) {
        eprintln!("obelisk: {problem}");
    }
    write(
        &out.join(SEQUENCES_SVG),
        &diff_core::svg(sequences, Fonts::Embedded),
    )
}

fn read(args: &ReadArgs) -> Result<(), String> {
    let base = args
        .base
        .as_deref()
        .ok_or("obelisk needs --base <rev>, or the draw command")?;
    std::fs::create_dir_all(&args.out)
        .map_err(|error| format!("{}: {error}", args.out.display()))?;
    let range = Range {
        repo: &args.repo,
        base,
        head: &args.head,
        exclude: &args.exclude,
    };
    let sequences = diff_core::sequences(&range, &args.model).map_err(|error| error.to_string())?;
    let json = serde_json::to_string_pretty(&sequences).map_err(|error| error.to_string())?;
    write(&args.out.join(SEQUENCES_JSON), &json)?;
    draw_into(&sequences, &args.out)
}

fn draw(args: &DrawArgs) -> Result<(), String> {
    let text = std::fs::read_to_string(&args.sequences)
        .map_err(|error| format!("{}: {error}", args.sequences.display()))?;
    let sequences: Sequences = serde_json::from_str(&text)
        .map_err(|error| format!("{}: {error}", args.sequences.display()))?;
    std::fs::create_dir_all(&args.out)
        .map_err(|error| format!("{}: {error}", args.out.display()))?;
    draw_into(&sequences, &args.out)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let done = match &cli.command {
        Some(Command::Draw(args)) => draw(args),
        None => read(&cli.read),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("obelisk: {message}");
            ExitCode::FAILURE
        }
    }
}
