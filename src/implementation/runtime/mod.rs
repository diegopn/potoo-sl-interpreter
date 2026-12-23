use super::*;

mod builtins;
pub(super) mod checks;
mod environment;
mod evaluation;
mod routines;
mod statements;
mod storage;
mod strings;
pub(super) mod targets;
mod values;

use strings::*;
use targets::*;
use values::*;

pub trait Host {
    fn input(&mut self) -> Result<String, String>;
    fn output(&mut self, text: &str) -> Result<(), String>;

    /// Checked at execution steps, including loop iterations without a source line.
    /// Return an error to interrupt execution with the supplied message.
    fn check_stop(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Called before each source statement with its one-based location and visible variables.
    fn on_line(
        &mut self,
        _line: usize,
        _column: usize,
        _variables: &HashMap<String, Value>,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Positional parameters supplied to the interpreted program.
    fn parameters(&self) -> Vec<String> {
        Vec::new()
    }

    /// Handles an SL operation that depends on the execution environment.
    fn environment(
        &mut self,
        operation: &str,
        arguments: &[Value],
    ) -> Result<HostResponse, String> {
        if operation == "terminar" {
            if let Some(Value::String(message)) = arguments.first() {
                self.output(message)?;
            }
            Ok(HostResponse::default())
        } else {
            Err(format!("host operation `{operation}` is unavailable"))
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HostResponse {
    pub value: Option<Value>,
    /// Values written through reference parameters, indexed by argument position.
    pub out_parameters: Vec<(usize, Value)>,
}

#[derive(Clone, Debug, Default)]
pub struct Execution {
    pub variables: HashMap<String, Value>,
    pub executed_statements: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub message: String,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for RuntimeError {}

pub struct Interpreter<H: Host> {
    host: H,
    step_limit: usize,
}

impl<H: Host> Interpreter<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            step_limit: 5_000_000,
        }
    }

    pub fn with_step_limit(mut self, limit: usize) -> Self {
        self.step_limit = limit.max(1);
        self
    }

    pub fn host(&self) -> &H {
        &self.host
    }
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    pub fn run(&mut self, program: &Program) -> Result<Execution, RuntimeError> {
        let mut variables = program.variables.clone();
        let mut runtime = Runtime {
            program,
            host: &mut self.host,
            steps: 0,
            step_limit: self.step_limit,
            depth: 0,
            random_state: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos() as u64)
                .unwrap_or(0x9e37_79b9_7f4a_7c15)
                .max(1),
            input_separator: ",".to_owned(),
            output_separator: ",".to_owned(),
            undimensioned_marker: "<nodim>".to_owned(),
            terminated: false,
            references: HashMap::new(),
            constant_scopes: vec![&program.constants],
        };
        runtime.execute_initializers(&mut variables, &program.initializers)?;
        match runtime.execute_block(&mut variables, &program.body)? {
            Flow::Next | Flow::Terminate => {}
            Flow::Return(_) => return Err(runtime_error("`retorna` used outside a subroutine")),
        }
        Ok(Execution {
            variables,
            executed_statements: runtime.steps,
        })
    }
}

enum Flow {
    Next,
    Terminate,
    Return(Option<Value>),
}

struct Runtime<'p, 'h, H: Host> {
    program: &'p Program,
    host: &'h mut H,
    steps: usize,
    step_limit: usize,
    depth: usize,
    random_state: u64,
    input_separator: String,
    output_separator: String,
    undimensioned_marker: String,
    terminated: bool,
    references: HashMap<String, Target>,
    constant_scopes: Vec<&'p HashSet<String>>,
}

enum BuiltinCall {
    NotBuiltin,
    Function(Value),
    Procedure,
}

pub(super) fn binary(left: Value, op: Op, right: Value) -> Result<Value, RuntimeError> {
    use Op::*;
    match op {
        Add => match (left, right) {
            (Value::Number(a), Value::Number(b)) => Ok(Value::Number(a + b)),
            (Value::String(mut a), Value::String(b)) => {
                a.push_str(&b);
                Ok(Value::String(a))
            }
            _ => Err(runtime_error("`+` expects two numbers or two strings")),
        },
        Sub => Ok(Value::Number(number(left)? - number(right)?)),
        Mul => Ok(Value::Number(number(left)? * number(right)?)),
        Div => {
            let divisor = number(right)?;
            if divisor == 0.0 {
                Err(runtime_error("division by zero"))
            } else {
                Ok(Value::Number(number(left)? / divisor))
            }
        }
        Mod => {
            let divisor = number(right)?;
            if divisor == 0.0 {
                Err(runtime_error("division by zero"))
            } else {
                Ok(Value::Number(number(left)? % divisor))
            }
        }
        Pow => Ok(Value::Number(number(left)?.powf(number(right)?))),
        Eq => Ok(Value::Boolean(left == right)),
        Ne => Ok(Value::Boolean(left != right)),
        Lt | Le | Gt | Ge => {
            let ordering = match (&left, &right) {
                (Value::Number(a), Value::Number(b)) => a.partial_cmp(b),
                (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                _ => None,
            }
            .ok_or_else(|| runtime_error("comparison operands must have the same scalar type"))?;
            Ok(Value::Boolean(match op {
                Lt => ordering.is_lt(),
                Le => !ordering.is_gt(),
                Gt => ordering.is_gt(),
                _ => !ordering.is_lt(),
            }))
        }
        And => Ok(Value::Boolean(boolean(left)? && boolean(right)?)),
        Or => Ok(Value::Boolean(boolean(left)? || boolean(right)?)),
    }
}

pub(super) fn number(value: Value) -> Result<f64, RuntimeError> {
    if let Value::Number(n) = value {
        Ok(n)
    } else {
        Err(runtime_error("numeric value expected"))
    }
}
pub(super) fn boolean(value: Value) -> Result<bool, RuntimeError> {
    if let Value::Boolean(b) = value {
        Ok(b)
    } else {
        Err(runtime_error("boolean value expected"))
    }
}
pub(super) fn to_index(number: f64) -> Result<usize, RuntimeError> {
    if !number.is_finite() || number.fract() != 0.0 || number < 1.0 || number > usize::MAX as f64 {
        Err(runtime_error(
            "array indices are positive integers starting at 1",
        ))
    } else {
        Ok(number as usize)
    }
}
fn runtime_error(message: impl ToString) -> RuntimeError {
    RuntimeError {
        message: message.to_string(),
    }
}
