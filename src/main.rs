//! icems: read-only CLI for the iCloudEMS student portal.

/// One output line. Write errors (a closed pipe, say) end the output quietly rather than panicking.
macro_rules! say {
    ($w:expr) => {{
        let _ = ::std::io::Write::write_all(&mut *$w, b"\n");
    }};
    ($w:expr, $($arg:tt)*) => {{
        let _ = writeln!($w, $($arg)*);
    }};
}

mod cli;
mod commands;
mod http;
mod render;

use std::io::{IsTerminal, Write};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    let parsed = match cli::parse(args) {
        cli::Outcome::Print(text) => {
            let _ = std::io::stdout().write_all(text.as_bytes());
            return 0;
        }
        cli::Outcome::Usage(text) => {
            eprint!("{text}");
            return 2;
        }
        cli::Outcome::Run(p) => p,
    };
    render::set_color(std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none());
    let cfg = match http::config_dir() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let net = http::Client {
        wire: http::Minreq,
        nap: std::thread::sleep,
    };
    let cx = commands::Ctx {
        net: &net,
        cfg,
        account: http::account(),
        today: render::today(),
        json: parsed.json,
    };
    let mut out = std::io::BufWriter::new(std::io::stdout());
    let prompt = || {
        print!("OTP: ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().read_line(&mut line) {
            Ok(n) if n > 0 => Some(line),
            _ => None,
        }
    };
    let ask: Option<&dyn Fn() -> Option<String>> = if std::io::stdin().is_terminal() {
        Some(&prompt)
    } else {
        None
    };
    let result = cli::dispatch(&cx, &mut out, &parsed, ask);
    let _ = out.flush();
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}
