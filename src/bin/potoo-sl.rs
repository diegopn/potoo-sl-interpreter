use std::io::{self, BufWriter, Write};

use potoo_sl_interpreter::{Host, Interpreter, parse};

struct CliHost<'a> {
    parameters: Vec<String>,
    stdout: BufWriter<io::StdoutLock<'a>>,
}

impl CliHost<'_> {
    fn flush_output(&mut self) -> Result<(), String> {
        self.stdout.flush().map_err(|error| error.to_string())
    }
}

impl Host for CliHost<'_> {
    fn input(&mut self) -> Result<String, String> {
        self.flush_output()?;
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        Ok(line)
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.stdout
            .write_all(text.as_bytes())
            .map_err(|error| error.to_string())
    }

    fn parameters(&self) -> Vec<String> {
        self.parameters.clone()
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .ok_or_else(|| "usage: potoo-sl <source-file>".to_owned())?;
    let source = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let program = parse(&source).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let stdout = io::stdout();
    let host = CliHost {
        parameters: args.collect(),
        stdout: BufWriter::new(stdout.lock()),
    };
    let mut interpreter = Interpreter::new(host);
    let execution = interpreter.run(&program);
    let flush = interpreter.host_mut().flush_output();

    match execution {
        Err(error) => Err(error.to_string()),
        Ok(_) => flush,
    }
}
