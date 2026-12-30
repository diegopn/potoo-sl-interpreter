use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, IsTerminal, Write},
};

use potoo_sl_interpreter::{Host, HostResponse, Interpreter, Value, parse};

struct CliHost<'a> {
    parameters: Vec<String>,
    stdout: BufWriter<io::StdoutLock<'a>>,
    input_file: Option<BufReader<File>>,
    output_file: Option<BufWriter<File>>,
}

impl CliHost<'_> {
    fn screen_output(&self) -> bool {
        self.output_file.is_none() && self.stdout.get_ref().is_terminal()
    }

    fn flush_output(&mut self) -> Result<(), String> {
        if let Some(file) = &mut self.output_file {
            file.flush().map_err(|error| error.to_string())?;
        }
        self.stdout.flush().map_err(|error| error.to_string())
    }

    fn write_output(&mut self, text: &str) -> Result<(), String> {
        if let Some(file) = &mut self.output_file {
            file.write_all(text.as_bytes())
        } else {
            self.stdout.write_all(text.as_bytes())
        }
        .map_err(|error| error.to_string())
    }
}

impl Host for CliHost<'_> {
    fn input(&mut self) -> Result<String, String> {
        self.flush_output()?;
        let mut line = String::new();
        if let Some(file) = &mut self.input_file {
            file.read_line(&mut line)
        } else {
            io::stdin().read_line(&mut line)
        }
        .map_err(|error| error.to_string())?;
        Ok(line)
    }

    fn input_eof(&mut self) -> Result<bool, String> {
        self.flush_output()?;
        if let Some(file) = &mut self.input_file {
            file.fill_buf().map(|buffer| buffer.is_empty())
        } else if io::stdin().is_terminal() {
            return Ok(false);
        } else {
            io::stdin()
                .lock()
                .fill_buf()
                .map(|buffer| buffer.is_empty())
        }
        .map_err(|error| error.to_string())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.write_output(text)
    }

    fn parameters(&self) -> Vec<String> {
        self.parameters.clone()
    }

    fn environment(
        &mut self,
        operation: &str,
        arguments: &[Value],
    ) -> Result<HostResponse, String> {
        let result = match operation {
            "set_stdin" => {
                let [Value::String(path)] = arguments else {
                    return Err("set_stdin expects a path".into());
                };
                if path.is_empty() {
                    self.input_file = None;
                    Some(Value::Boolean(true))
                } else if let Some(file) = File::open(path)
                    .ok()
                    .filter(|file| file.metadata().is_ok_and(|metadata| !metadata.is_dir()))
                {
                    self.input_file = Some(BufReader::new(file));
                    Some(Value::Boolean(true))
                } else {
                    Some(Value::Boolean(false))
                }
            }
            "set_stdout" => {
                let Some(Value::String(path)) = arguments.first() else {
                    return Err("set_stdout expects a path".into());
                };
                self.flush_output()?;
                if path.is_empty() {
                    self.output_file = None;
                    return Ok(HostResponse {
                        value: Some(Value::Boolean(true)),
                        out_parameters: Vec::new(),
                    });
                }
                let mut options = OpenOptions::new();
                options.write(true).create(true);
                match arguments.get(1) {
                    Some(Value::String(mode)) if mode == "at" => {
                        options.append(true);
                    }
                    None | Some(Value::String(_)) => {
                        options.truncate(true);
                    }
                    _ => return Err("set_stdout expects a mode".into()),
                }
                if let Ok(file) = options.open(path) {
                    self.output_file = Some(BufWriter::new(file));
                    Some(Value::Boolean(true))
                } else {
                    Some(Value::Boolean(false))
                }
            }
            "cls" => {
                if self.screen_output() {
                    self.write_output("\x1b[2J\x1b[H")?;
                }
                None
            }
            "set_color" | "set_curpos" if !self.screen_output() => None,
            "get_curpos" if !self.screen_output() => {
                return Ok(HostResponse {
                    value: None,
                    out_parameters: vec![(0, Value::Number(0.0)), (1, Value::Number(0.0))],
                });
            }
            "readkey" if self.input_file.is_some() || !io::stdin().is_terminal() => {
                Some(Value::Number(0.0))
            }
            "beep" => {
                let frequency = match arguments.first() {
                    Some(Value::Number(value)) => *value,
                    None => 500.0,
                    _ => return Err("beep expects a frequency".into()),
                };
                let milliseconds = match arguments.get(1) {
                    Some(Value::Number(value)) => *value,
                    None => 100.0,
                    _ => return Err("beep expects a duration".into()),
                };
                let duration = std::time::Duration::try_from_secs_f64(milliseconds / 1000.0)
                    .map_err(|error| error.to_string())?;
                if frequency > 0.0 && self.screen_output() {
                    self.write_output("\x07")?;
                    self.flush_output()?;
                }
                std::thread::sleep(duration);
                None
            }
            "terminar" => {
                if let Some(Value::String(message)) = arguments.first() {
                    self.write_output(message)?;
                }
                None
            }
            _ => return Err(format!("host operation `{operation}` is unavailable")),
        };
        Ok(HostResponse {
            value: result,
            out_parameters: Vec::new(),
        })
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
        input_file: None,
        output_file: None,
    };
    let mut interpreter = Interpreter::new(host);
    let execution = interpreter.run(&program);
    let flush = interpreter.host_mut().flush_output();
    match execution {
        Err(error) => Err(error.to_string()),
        Ok(_) => flush,
    }
}
