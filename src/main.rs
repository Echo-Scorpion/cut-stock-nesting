use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

const LIMIT: u64 = 1_048_576;
const USAGE:&str = "Usage: nest-plan [--review | --validate] [request.json | example-directory | -] or nest-plan [--lines | --review-lines]";

fn main() {
    if let Err(msg) = run() {
        eprintln!("{msg}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1).peekable();
    let operation: fn(&str) -> String = match args.peek().and_then(|s| s.to_str()) {
        Some("--lines" | "--review-lines") => {
            let review = args.next().unwrap() == "--review-lines";
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            return stream(if review {
                cutstock::review_json
            } else {
                cutstock::plan_json
            })
            .map_err(|e| e.to_string());
        }
        Some("--review") => {
            args.next();
            cutstock::review_json
        }
        Some("--validate") => {
            args.next();
            cutstock::validate_review_json
        }
        _ => cutstock::plan_json,
    };
    let mut data = String::new();
    let path = args.next();
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    let mut source: Box<dyn Read> = match path {
        Some(p) if p != "-" => {
            let path = PathBuf::from(p);
            Box::new(
                fs::File::open(if path.is_dir() {
                    path.join("input.json")
                } else {
                    path
                })
                .map_err(|e| e.to_string())?,
            )
        }
        _ => Box::new(io::stdin().lock()),
    };
    source
        .by_ref()
        .take(LIMIT + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    writeln!(io::stdout().lock(), "{}", operation(&data)).map_err(|e| e.to_string())
}

// Lock once for a stream of independent, bounded snapshots. Flush each
// answer to serve both pipelines and interactive request/reply clients.
fn stream(operation: fn(&str) -> String) -> io::Result<()> {
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = reader
            .by_ref()
            .take(LIMIT + 2)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(());
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
        } else if n as u64 > LIMIT {
            reader.skip_until(b'\n')?;
        }
        let text = std::str::from_utf8(&buf).unwrap_or("");
        writeln!(writer, "{}", operation(text))?;
        writer.flush()?;
    }
}
