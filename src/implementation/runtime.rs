pub trait Host {
    fn input(&mut self) -> Result<String, String>;
    fn output(&mut self, text: &str) -> Result<(), String>;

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
            constant_scopes: vec![program.constants.clone()],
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
    constant_scopes: Vec<HashSet<String>>,
}

enum BuiltinCall {
    NotBuiltin,
    Function(Value),
    Procedure,
}

impl<H: Host> Runtime<'_, '_, H> {
    fn execute_initializers(
        &mut self,
        vars: &mut HashMap<String, Value>,
        initializers: &[(String, Expr, bool)],
    ) -> Result<(), RuntimeError> {
        for (name, expression, infer_type) in initializers {
            self.tick()?;
            let value = self.evaluate(vars, expression)?;
            if *infer_type {
                if !matches!(
                    value,
                    Value::Number(_) | Value::String(_) | Value::Boolean(_)
                ) {
                    return Err(runtime_error(format!(
                        "initializer for `{name}` must produce a primitive value"
                    )));
                }
                vars.insert(name.clone(), value);
            } else {
                self.assign(vars, &Target::Variable(name.clone()), value)?;
            }
        }
        Ok(())
    }

    fn is_constant(&self, name: &str) -> bool {
        self.constant_scopes
            .iter()
            .any(|scope| scope.contains(name))
    }

    fn reject_constant_write(&self, target: &Target) -> Result<(), RuntimeError> {
        if let Some(name) = target_root_name(target) {
            if self.is_constant(name) {
                return Err(runtime_error(format!(
                    "constant `{name}` cannot be modified"
                )));
            }
        }
        Ok(())
    }

    fn aliased_target(&self, target: &Target) -> Option<Target> {
        match target {
            Target::Variable(name) => self.references.get(name).cloned(),
            Target::Index(name, indices) => self
                .references
                .get(name)
                .map(|base| Target::NestedIndex(Box::new(base.clone()), indices.clone())),
            Target::Field(base, field) => self
                .aliased_target(base)
                .map(|base| Target::Field(Box::new(base), field.clone())),
            Target::NestedIndex(base, indices) => self
                .aliased_target(base)
                .map(|base| Target::NestedIndex(Box::new(base), indices.clone())),
        }
    }

    fn execute_block(
        &mut self,
        vars: &mut HashMap<String, Value>,
        body: &[Stmt],
    ) -> Result<Flow, RuntimeError> {
        for stmt in body {
            self.tick()?;
            let (stmt, line) = match stmt {
                Stmt::Located(line, stmt) => (stmt.as_ref(), Some(*line)),
                stmt => (stmt, None),
            };
            if let Some(line) = line {
                let column = self.program.line_columns.get(&line).copied().unwrap_or(1);
                self.host
                    .on_line(line, column, vars)
                    .map_err(runtime_error)?;
            }
            match stmt {
                Stmt::Located(_, _) => {
                    unreachable!("located statements are unwrapped before execution")
                }
                Stmt::Assign(target, expr) => {
                    let value = self.evaluate(vars, expr)?;
                    self.assign(vars, target, value)?;
                }
                Stmt::Read(targets) => {
                    let raw = self.host.input().map_err(runtime_error)?;
                    let fields = split_input_fields(
                        raw.trim_end_matches(['\r', '\n']),
                        &self.input_separator,
                    );
                    let mut field_at = 0;
                    let mut assignments = Vec::with_capacity(targets.len());
                    for target in targets {
                        let expected = self.target_value(vars, target)?;
                        let value = parse_input_value(&expected, &fields, &mut field_at)?;
                        assignments.push((target, value));
                    }
                    if field_at != fields.len() {
                        return Err(runtime_error("too many input fields for `leer`"));
                    }
                    for (target, value) in assignments {
                        self.assign(vars, target, value)?;
                    }
                }
                Stmt::Print(expressions) => {
                    for expression in expressions {
                        let value = self.evaluate(vars, expression)?;
                        self.host
                            .output(&format_value(
                                &value,
                                &self.output_separator,
                                &self.undimensioned_marker,
                            ))
                            .map_err(runtime_error)?;
                    }
                }
                Stmt::If(condition, yes, no) => {
                    let branch = if boolean(self.evaluate(vars, condition)?)? {
                        yes
                    } else {
                        no
                    };
                    match self.execute_block(vars, branch)? {
                        Flow::Next => {}
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                    }
                }
                Stmt::Eval(cases, otherwise) => {
                    let mut branch = otherwise.as_slice();
                    for (condition, body) in cases {
                        if boolean(self.evaluate(vars, condition)?)? {
                            branch = body;
                            break;
                        }
                    }
                    match self.execute_block(vars, branch)? {
                        Flow::Next => {}
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                    }
                }
                Stmt::While(condition, body) => {
                    while boolean(self.evaluate(vars, condition)?)? {
                        self.tick()?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                        }
                    }
                }
                Stmt::Repeat(body, condition) => loop {
                    self.tick()?;
                    match self.execute_block(vars, body)? {
                        Flow::Next => {}
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                    }
                    if boolean(self.evaluate(vars, condition)?)? {
                        break;
                    }
                },
                Stmt::For(name, start, end, step, body) => {
                    let start = number(self.evaluate(vars, start)?)?.trunc();
                    let end = number(self.evaluate(vars, end)?)?.trunc();
                    let increment = number(self.evaluate(vars, step)?)?.trunc();
                    if increment == 0.0 {
                        return Err(runtime_error("`desde` step cannot be zero"));
                    }
                    let mut current = start;
                    while if increment > 0.0 {
                        current <= end
                    } else {
                        current >= end
                    } {
                        self.tick()?;
                        self.assign(
                            vars,
                            &Target::Variable(name.clone()),
                            Value::Number(current),
                        )?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                        }
                        current += increment;
                    }
                }
                Stmt::Dim(target, default, declared_shape, dimensions) => {
                    let requested = dimensions
                        .iter()
                        .map(|e| number(self.evaluate(vars, e)?).map(|n| n.trunc() as usize))
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut requested = requested.into_iter();
                    let mut shape = Vec::with_capacity(declared_shape.len());
                    for dimension in declared_shape {
                        match dimension {
                            Some(fixed) => shape.push(*fixed),
                            None => shape.push(requested.next().ok_or_else(|| {
                                runtime_error("missing open dimension for `dim`")
                            })?),
                        }
                    }
                    if requested.next().is_some() {
                        return Err(runtime_error("too many dimensions supplied to `dim`"));
                    }
                    if shape.iter().any(|d| *d == 0 || *d > 1_000_000) {
                        return Err(runtime_error(
                            "array dimensions must be between 1 and 1000000",
                        ));
                    }
                    self.assign_dimensioned(vars, target, make_array(&shape, default))?;
                }
                Stmt::Call(name, args, _) => match self.call_builtin(vars, name, args)? {
                    BuiltinCall::NotBuiltin => {
                        self.call_routine(vars, name, args, false)?;
                    }
                    BuiltinCall::Function(_) | BuiltinCall::Procedure => {}
                },
                Stmt::Return(expression) => {
                    return Ok(Flow::Return(
                        expression
                            .as_ref()
                            .map(|expr| self.evaluate(vars, expr))
                            .transpose()?,
                    ));
                }
            }
            if self.terminated {
                return Ok(Flow::Terminate);
            }
        }
        Ok(Flow::Next)
    }

    fn tick(&mut self) -> Result<(), RuntimeError> {
        self.steps += 1;
        if self.steps > self.step_limit {
            Err(runtime_error("execution step limit exceeded"))
        } else {
            Ok(())
        }
    }

    fn evaluate(
        &mut self,
        vars: &mut HashMap<String, Value>,
        expr: &Expr,
    ) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::String(s) => Ok(Value::String(s.clone())),
            Expr::Boolean(b) => Ok(Value::Boolean(*b)),
            Expr::Variable(name) => self.target_value(vars, &Target::Variable(name.clone())),
            Expr::Index(name, indices) => {
                self.target_value(vars, &Target::Index(name.clone(), indices.clone()))
            }
            Expr::Field(base, field) => {
                let value = self.evaluate(vars, base)?;
                record_field(&value, field)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))
            }
            Expr::NestedIndex(base, indices) => {
                let mut value = self.evaluate(vars, base)?;
                for expression in indices {
                    let index = to_index(number(self.evaluate(vars, expression)?)?)?;
                    value = indexed_value(value, index)?;
                }
                Ok(value)
            }
            Expr::ArrayLiteral(expressions) => {
                let fill = expressions.iter().any(Option::is_none);
                let values = expressions
                    .iter()
                    .flatten()
                    .map(|expression| self.evaluate(vars, expression))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::ArrayLiteral { values, fill })
            }
            Expr::Unary(op, expression) => {
                let value = self.evaluate(vars, expression)?;
                match op {
                    Unary::Negate => Ok(Value::Number(-number(value)?)),
                    Unary::Positive => Ok(Value::Number(number(value)?)),
                    Unary::Not => Ok(Value::Boolean(!boolean(value)?)),
                }
            }
            Expr::Binary(left, op, right) => {
                let left = self.evaluate(vars, left)?;
                if matches!(op, Op::And) && !boolean(left.clone())? {
                    return Ok(Value::Boolean(false));
                }
                if matches!(op, Op::Or) && boolean(left.clone())? {
                    return Ok(Value::Boolean(true));
                }
                let right = self.evaluate(vars, right)?;
                binary(left, *op, right)
            }
            Expr::Call(name, args, _) => match self.call_builtin(vars, name, args)? {
                BuiltinCall::Function(value) => Ok(value),
                BuiltinCall::Procedure => Err(runtime_error(format!(
                    "procedure `{name}` cannot be used as an expression"
                ))),
                BuiltinCall::NotBuiltin => self
                    .call_routine(vars, name, args, true)?
                    .ok_or_else(|| runtime_error(format!("function `{name}` returned no value"))),
            },
        }
    }

    fn call_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let key = name.to_owned();
        if !matches!(
            key.as_str(),
            "abs"
                | "sqrt"
                | "sin"
                | "cos"
                | "tan"
                | "arctan"
                | "exp"
                | "log"
                | "int"
                | "strlen"
                | "alen"
                | "str"
                | "val"
                | "ascii"
                | "ord"
                | "lower"
                | "upper"
                | "pos"
                | "strdup"
                | "substr"
                | "max"
                | "min"
                | "random"
                | "pcount"
                | "paramval"
                | "sec"
                | "inc"
                | "dec"
                | "swap"
                | "intercambiar"
                | "ifval"
                | "get_ifs"
                | "set_ifs"
                | "get_ofs"
                | "set_ofs"
                | "beep"
                | "cls"
                | "eof"
                | "get_color"
                | "get_curpos"
                | "get_scrsize"
                | "readkey"
                | "set_color"
                | "set_curpos"
                | "set_stdin"
                | "set_stdout"
                | "runcmd"
                | "terminar"
        ) {
            return Ok(BuiltinCall::NotBuiltin);
        }

        if matches!(key.as_str(), "inc" | "dec" | "swap" | "intercambiar") {
            return self.call_mutating_builtin(vars, &key, args);
        }

        if key == "ifval" {
            if args.len() != 3 {
                return Err(runtime_error("`ifval` expects three arguments"));
            }
            let condition = boolean(self.evaluate(vars, &args[0])?)?;
            let value = self.evaluate(vars, if condition { &args[1] } else { &args[2] })?;
            return Ok(BuiltinCall::Function(value));
        }

        match key.as_str() {
            "get_ifs" if args.is_empty() => {
                return Ok(BuiltinCall::Function(Value::String(
                    self.input_separator.clone(),
                )));
            }
            "set_ifs" if args.len() == 1 => {
                let value = self.evaluate(vars, &args[0])?;
                let Value::String(text) = value else {
                    return Err(runtime_error("`set_ifs` expects a string"));
                };
                self.input_separator = text
                    .chars()
                    .next()
                    .map_or_else(String::new, |character| character.to_string());
                return Ok(BuiltinCall::Procedure);
            }
            "get_ofs" if args.is_empty() => {
                return Ok(BuiltinCall::Function(Value::String(format!(
                    "{}{}",
                    self.output_separator, self.undimensioned_marker
                ))));
            }
            "set_ofs" if args.len() == 1 => {
                let value = self.evaluate(vars, &args[0])?;
                let Value::String(text) = value else {
                    return Err(runtime_error("`set_ofs` expects a string"));
                };
                let mut characters = text.chars();
                self.output_separator = characters
                    .next()
                    .map_or_else(String::new, |character| character.to_string());
                self.undimensioned_marker = characters.collect();
                return Ok(BuiltinCall::Procedure);
            }
            _ => {}
        }

        if is_environment_builtin(&key) {
            let valid_arity = match key.as_str() {
                "beep" => (0..=2).contains(&args.len()),
                "readkey" | "terminar" => args.len() <= 1,
                "get_color" | "get_curpos" | "get_scrsize" | "set_color" | "set_curpos" => {
                    args.len() == 2
                }
                "set_stdin" | "runcmd" => args.len() == 1,
                "set_stdout" => (1..=2).contains(&args.len()),
                _ => args.is_empty(),
            };
            if !valid_arity {
                return Err(runtime_error(format!(
                    "`{key}` received the wrong number of arguments"
                )));
            }
            let values = args
                .iter()
                .map(|expression| self.evaluate(vars, expression))
                .collect::<Result<Vec<_>, _>>()?;
            validate_environment_argument_types(&key, &values)?;
            let output_positions = match key.as_str() {
                "get_color" | "get_curpos" | "get_scrsize" => &[0, 1][..],
                _ => &[][..],
            };
            let mut output_targets = HashMap::new();
            for position in output_positions {
                let target = expression_target(&args[*position])?;
                let current = self.target_value(vars, &target)?;
                number(current).map_err(|_| {
                    runtime_error(format!("`{key}` output parameters must be numeric"))
                })?;
                output_targets.insert(*position, target);
            }
            let response = self
                .host
                .environment(&key, &values)
                .map_err(runtime_error)?;
            if key == "set_stdin" && matches!(response.value.as_ref(), Some(Value::Boolean(true))) {
                self.input_separator = ",".to_owned();
            }
            for (position, value) in response.out_parameters {
                let target = output_targets.get(&position).ok_or_else(|| {
                    runtime_error(format!("host `{key}` wrote to an invalid output parameter"))
                })?;
                self.assign(vars, &target, value)?;
            }
            if key == "terminar" {
                self.terminated = true;
                return Ok(BuiltinCall::Procedure);
            }
            if matches!(
                key.as_str(),
                "beep"
                    | "cls"
                    | "get_color"
                    | "get_curpos"
                    | "get_scrsize"
                    | "set_color"
                    | "set_curpos"
            ) {
                if response.value.is_some() {
                    return Err(runtime_error(format!(
                        "host `{key}` returned a value for a procedure"
                    )));
                }
                return Ok(BuiltinCall::Procedure);
            }
            let value = response
                .value
                .ok_or_else(|| runtime_error(format!("host `{key}` did not return a value")))?;
            validate_environment_result_type(&key, &value)?;
            return Ok(BuiltinCall::Function(value));
        }

        if key == "pcount" {
            if !args.is_empty() {
                return Err(runtime_error("`pcount` expects no arguments"));
            }
            return Ok(BuiltinCall::Function(Value::Number(
                self.host.parameters().len() as f64,
            )));
        }
        if key == "sec" {
            if !args.is_empty() {
                return Err(runtime_error("`sec` expects no arguments"));
            }
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| runtime_error(error.to_string()))?
                .as_secs_f64();
            return Ok(BuiltinCall::Function(Value::Number(seconds)));
        }

        let values = args
            .iter()
            .map(|expr| self.evaluate(vars, expr))
            .collect::<Result<Vec<_>, _>>()?;
        let value = match key.as_str() {
            "abs" if values.len() == 1 => Value::Number(number(values[0].clone())?.abs()),
            "sqrt" if values.len() == 1 => {
                let n = number(values[0].clone())?;
                if n < 0.0 {
                    return Err(runtime_error("`sqrt` expects a nonnegative number"));
                }
                Value::Number(n.sqrt())
            }
            "sin" if values.len() == 1 => Value::Number(number(values[0].clone())?.sin()),
            "cos" if values.len() == 1 => Value::Number(number(values[0].clone())?.cos()),
            "tan" if values.len() == 1 => Value::Number(number(values[0].clone())?.tan()),
            "arctan" if values.len() == 1 => Value::Number(number(values[0].clone())?.atan()),
            "exp" if values.len() == 1 => Value::Number(number(values[0].clone())?.exp()),
            "log" if values.len() == 1 => {
                let n = number(values[0].clone())?;
                if n <= 0.0 {
                    return Err(runtime_error("`log` expects a positive number"));
                }
                Value::Number(n.log10())
            }
            "int" if values.len() == 1 => Value::Number(number(values[0].clone())?.trunc()),
            "strlen" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::Number(text.chars().count() as f64),
                _ => return Err(runtime_error("strlen expects a string")),
            },
            "alen" if values.len() == 1 => match &values[0] {
                Value::Array(array) | Value::ArrayLiteral { values: array, .. } => {
                    Value::Number(array.len() as f64)
                }
                _ => return Err(runtime_error("alen expects an array")),
            },
            "str" if (1..=4).contains(&values.len()) => Value::String(format_number(&values)?),
            "val" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::Number(text.trim().parse().unwrap_or(0.0)),
                _ => return Err(runtime_error("val expects a string")),
            },
            "ascii" if values.len() == 1 => {
                let code = checked_integer(number(values[0].clone())?, "ASCII code")?;
                let character = u8::try_from(code)
                    .ok()
                    .and_then(|byte| char::from_u32(u32::from(byte)))
                    .ok_or_else(|| runtime_error("`ascii` code must be between 0 and 255"))?;
                Value::String(character.to_string())
            }
            "ord" if values.len() == 1 => match &values[0] {
                Value::String(text) => {
                    let character = text
                        .chars()
                        .next()
                        .ok_or_else(|| runtime_error("`ord` expects a nonempty string"))?;
                    if character as u32 > u8::MAX as u32 {
                        return Err(runtime_error(
                            "`ord` expects a character in the ASCII table",
                        ));
                    }
                    Value::Number(character as u32 as f64)
                }
                _ => return Err(runtime_error("`ord` expects a string")),
            },
            "lower" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::String(text.to_lowercase()),
                _ => return Err(runtime_error("`lower` expects a string")),
            },
            "upper" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::String(text.to_uppercase()),
                _ => return Err(runtime_error("`upper` expects a string")),
            },
            "pos" if (2..=3).contains(&values.len()) => {
                let haystack = string_value(&values[0], "`pos` first argument")?;
                let needle = string_value(&values[1], "`pos` second argument")?;
                let start = if values.len() == 3 {
                    to_index(number(values[2].clone())?)?
                } else {
                    1
                };
                Value::Number(find_string_position(haystack, needle, start) as f64)
            }
            "strdup" if values.len() == 2 => {
                let text = string_value(&values[0], "`strdup` first argument")?;
                let count = checked_integer(number(values[1].clone())?, "copy count")?;
                let count = usize::try_from(count)
                    .ok()
                    .filter(|count| *count <= 1_000_000)
                    .ok_or_else(|| runtime_error("`strdup` count must be between 0 and 1000000"))?;
                Value::String(text.repeat(count))
            }
            "substr" if (2..=3).contains(&values.len()) => {
                let text = string_value(&values[0], "`substr` first argument")?;
                let start = to_index(number(values[1].clone())?)?;
                let length = if values.len() == 3 {
                    Some(
                        usize::try_from(checked_integer(
                            number(values[2].clone())?,
                            "substring length",
                        )?)
                        .ok()
                        .filter(|n| *n <= 1_000_000)
                        .ok_or_else(|| {
                            runtime_error("`substr` length must be between 0 and 1000000")
                        })?,
                    )
                } else {
                    None
                };
                Value::String(string_slice(text, start, length))
            }
            "max" | "min" if values.len() == 2 => {
                let ordering = compare_simple_values(&values[0], &values[1])?;
                let choose_left = if key == "max" {
                    ordering.is_ge()
                } else {
                    ordering.is_le()
                };
                if choose_left {
                    values[0].clone()
                } else {
                    values[1].clone()
                }
            }
            "random" if (1..=2).contains(&values.len()) => {
                let upper = checked_integer(number(values[0].clone())?, "random upper bound")?;
                if upper <= 0 {
                    return Err(runtime_error("`random` upper bound must be positive"));
                }
                if values.len() == 2 {
                    self.random_state =
                        checked_integer(number(values[1].clone())?, "random seed")? as u64;
                    self.random_state = self.random_state.max(1);
                }
                let upper = upper as u64;
                let rejection_threshold = upper.wrapping_neg() % upper;
                let sample = loop {
                    self.random_state ^= self.random_state << 13;
                    self.random_state ^= self.random_state >> 7;
                    self.random_state ^= self.random_state << 17;
                    if self.random_state >= rejection_threshold {
                        break self.random_state % upper;
                    }
                };
                Value::Number(sample as f64)
            }
            "paramval" if values.len() == 1 => {
                let position = checked_integer(number(values[0].clone())?, "parameter position")?;
                let parameters = self.host.parameters();
                let value = usize::try_from(position)
                    .ok()
                    .and_then(|position| position.checked_sub(1))
                    .and_then(|index| parameters.get(index).cloned())
                    .unwrap_or_default();
                Value::String(value)
            }
            _ => {
                return Err(runtime_error(format!(
                    "function `{name}` has the wrong number of arguments"
                )));
            }
        };
        Ok(BuiltinCall::Function(value))
    }

    fn call_mutating_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let is_swap = matches!(name, "swap" | "intercambiar");
        let valid_count = if is_swap {
            args.len() == 2
        } else {
            (1..=2).contains(&args.len())
        };
        if !valid_count {
            return Err(runtime_error(format!(
                "`{name}` received the wrong number of arguments"
            )));
        }
        let first_target = expression_target(&args[0])?;
        let first = self.target_value(vars, &first_target)?;
        if is_swap {
            let second_target = expression_target(&args[1])?;
            let second = self.target_value(vars, &second_target)?;
            if !same_kind(&first, &second) {
                return Err(runtime_error(
                    "`swap` arguments must have the same type and shape",
                ));
            }
            self.assign(vars, &first_target, second)?;
            self.assign(vars, &second_target, first)?;
            return Ok(BuiltinCall::Procedure);
        }
        let amount = if args.len() == 2 {
            number(self.evaluate(vars, &args[1])?)?
        } else {
            1.0
        };
        let current = number(first)?;
        let updated = if name == "inc" {
            current + amount
        } else {
            current - amount
        };
        self.assign(vars, &first_target, Value::Number(updated))?;
        Ok(BuiltinCall::Function(Value::Number(updated)))
    }

    fn target_value(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
    ) -> Result<Value, RuntimeError> {
        if let Some(aliased) = self.aliased_target(target) {
            return self.target_value(vars, &aliased);
        }
        match target {
            Target::Variable(name) => vars
                .get(name)
                .cloned()
                .ok_or_else(|| runtime_error(format!("undefined variable `{name}`"))),
            Target::Index(name, indices) => {
                let value = vars
                    .get(name)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                if let Value::String(text) = value {
                    if indices.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let index = to_index(number(self.evaluate(vars, &indices[0])?)?)?;
                    let character = text.chars().nth(index - 1).ok_or_else(|| {
                        runtime_error(format!("string index {index} out of bounds"))
                    })?;
                    return Ok(Value::String(character.to_string()));
                }
                let mut value = value;
                for expr in indices {
                    let index = to_index(number(self.evaluate(vars, expr)?)?)?;
                    let Value::Array(items) = value else {
                        return Err(runtime_error("too many array indices"));
                    };
                    value = items.get(index - 1).cloned().ok_or_else(|| {
                        runtime_error(format!("array index {index} out of bounds"))
                    })?;
                }
                Ok(value)
            }
            Target::Field(base, field) => {
                let value = self.target_value(vars, base)?;
                record_field(&value, field)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))
            }
            Target::NestedIndex(base, indices) => {
                let mut value = self.target_value(vars, base)?;
                for expression in indices {
                    let index = to_index(number(self.evaluate(vars, expression)?)?)?;
                    value = indexed_value(value, index)?;
                }
                Ok(value)
            }
        }
    }

    fn assign(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        if let Some(aliased) = self.aliased_target(target) {
            return self.assign(vars, &aliased, replacement);
        }
        self.reject_constant_write(target)?;
        match target {
            Target::Variable(name) => {
                let current = vars
                    .get(name)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                vars.insert(name.clone(), coerce_like(&current, replacement)?);
                Ok(())
            }
            Target::Index(name, indices) => {
                let index_values = indices
                    .iter()
                    .map(|expr| {
                        self.evaluate(vars, expr)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(Value::String(text)) = vars.get(name).cloned() {
                    if index_values.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let Value::String(replacement) = replacement else {
                        return Err(runtime_error("a string index accepts a character string"));
                    };
                    let mut replacement_chars = replacement.chars();
                    let Some(character) = replacement_chars.next() else {
                        return Err(runtime_error("a string index needs one character"));
                    };
                    if replacement_chars.next().is_some() {
                        return Err(runtime_error("a string index needs one character"));
                    }
                    let position = index_values[0];
                    let updated =
                        replace_string_character(&text, position, character).ok_or_else(|| {
                            runtime_error(format!("string index {position} out of bounds"))
                        })?;
                    vars.insert(name.clone(), Value::String(updated));
                    return Ok(());
                }
                let array = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined array `{name}`")))?;
                set_nested(array, &index_values, replacement)
            }
            Target::Field(base, field) => {
                let mut parent = self.target_value(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                let current = fields[position].1.clone();
                fields[position].1 = coerce_like(&current, replacement)?;
                self.assign(vars, base, parent)
            }
            Target::NestedIndex(base, indices) => {
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut parent = self.target_value(vars, base)?;
                set_nested(&mut parent, &positions, replacement)?;
                self.assign(vars, base, parent)
            }
        }
    }

    fn assign_dimensioned(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        if let Some(aliased) = self.aliased_target(target) {
            return self.assign_dimensioned(vars, &aliased, replacement);
        }
        self.reject_constant_write(target)?;
        match target {
            Target::Variable(name) => {
                if !vars.contains_key(name) {
                    return Err(runtime_error(format!("undefined variable '{name}'")));
                }
                vars.insert(name.clone(), replacement);
                Ok(())
            }
            Target::Field(base, field) => {
                let mut parent = self.target_value(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                fields[position].1 = replacement;
                self.assign_dimensioned(vars, base, parent)
            }
            Target::Index(name, indices) => {
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let root = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined variable '{name}'")))?;
                set_nested_unchecked(root, &positions, replacement)
            }
            Target::NestedIndex(base, indices) => {
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut parent = self.target_value(vars, base)?;
                set_nested_unchecked(&mut parent, &positions, replacement)?;
                self.assign_dimensioned(vars, base, parent)
            }
        }
    }

    fn call_routine(
        &mut self,
        caller: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
        wants_value: bool,
    ) -> Result<Option<Value>, RuntimeError> {
        let routine = self
            .program
            .routines
            .get(name)
            .cloned()
            .ok_or_else(|| runtime_error(format!("undefined subroutine `{name}`")))?;
        if routine.returns_type.is_some() != wants_value {
            return Err(runtime_error(format!(
                "subroutine `{name}` used in the wrong context"
            )));
        }
        if args.len() != routine.parameters.len() {
            return Err(runtime_error(format!(
                "`{name}` expects {} argument(s), received {}",
                routine.parameters.len(),
                args.len()
            )));
        }
        if self.depth >= 512 {
            return Err(runtime_error("subroutine recursion limit exceeded"));
        }
        let mut evaluated = Vec::new();
        let mut reference_bindings = Vec::new();
        for (parameter, expression) in routine.parameters.iter().zip(args) {
            let reference = if parameter.by_reference {
                let target = expression_target(expression)?;
                Some(self.aliased_target(&target).unwrap_or(target))
            } else {
                None
            };
            let value = self.evaluate(caller, expression)?;
            if !value_matches_type(&value, &parameter.type_spec) {
                return Err(runtime_error(format!(
                    "argument '{}' does not match {:?}",
                    parameter.name, parameter.type_spec
                )));
            }
            evaluated.push((parameter.name.clone(), value));
            if let Some(target) = reference {
                reference_bindings.push((parameter.name.clone(), target));
            }
        }
        let parameter_names: HashSet<String> =
            routine.parameters.iter().map(|p| p.name.clone()).collect();
        let local_names: HashSet<String> = routine.locals.keys().cloned().collect();
        let mut frame = caller.clone();
        for (name, value) in &routine.locals {
            frame.insert(name.clone(), value.clone());
        }
        for (name, value) in evaluated {
            frame.insert(name, value);
        }
        let mut references = self.references.clone();
        for parameter in &routine.parameters {
            references.remove(&parameter.name);
        }
        for local in routine.locals.keys() {
            references.remove(local);
        }
        for (parameter, target) in reference_bindings {
            references.insert(parameter, target);
        }
        let previous_references = std::mem::replace(&mut self.references, references);
        self.constant_scopes.push(routine.constants.clone());
        self.depth += 1;
        let outcome = self
            .execute_initializers(&mut frame, &routine.initializers)
            .and_then(|()| self.execute_block(&mut frame, &routine.body));
        self.depth -= 1;
        self.constant_scopes.pop();
        self.references = previous_references;
        let outcome = outcome?;
        for (key, value) in frame.iter() {
            if !parameter_names.contains(key)
                && !local_names.contains(key)
                && caller.contains_key(key)
            {
                caller.insert(key.clone(), value.clone());
            }
        }
        let outcome = match outcome {
            Flow::Terminate => return Ok(None),
            outcome => outcome,
        };
        match (routine.returns_type, outcome) {
            (Some(type_spec), Flow::Return(Some(value))) => {
                if !value_matches_type(&value, &type_spec) {
                    return Err(runtime_error(format!(
                        "return value from '{name}' does not match {type_spec:?}"
                    )));
                }
                Ok(Some(value))
            }
            (Some(_), _) => Err(runtime_error(format!(
                "function `{name}` did not return a value"
            ))),
            (None, Flow::Return(Some(_))) => Err(runtime_error(format!(
                "procedure `{name}` cannot return a value"
            ))),
            (None, _) => Ok(None),
        }
    }
}

fn validate_constant_reference_arguments(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    check_block_constant_reference_arguments(
        &program.body,
        &program.constants,
        &program.routines,
        &mut diagnostics,
    );
    for (_, expression, _) in &program.initializers {
        check_expr_constant_reference_arguments(
            expression,
            &program.constants,
            &program.routines,
            &mut diagnostics,
        );
    }
    for routine in program.routines.values() {
        let mut constants = program.constants.clone();
        constants.extend(routine.constants.iter().cloned());
        for (_, expression, _) in &routine.initializers {
            check_expr_constant_reference_arguments(
                expression,
                &constants,
                &program.routines,
                &mut diagnostics,
            );
        }
        check_block_constant_reference_arguments(
            &routine.body,
            &constants,
            &program.routines,
            &mut diagnostics,
        );
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

fn check_block_constant_reference_arguments(
    statements: &[Stmt],
    constants: &HashSet<String>,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for statement in statements {
        let statement = match statement {
            Stmt::Located(_, statement) => statement.as_ref(),
            statement => statement,
        };
        match statement {
            Stmt::Located(_, _) => {
                unreachable!("located statements are unwrapped before checking")
            }
            Stmt::Assign(_, expression) | Stmt::Return(Some(expression)) => {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::Read(_) | Stmt::Return(None) => {}
            Stmt::Print(expressions) => {
                for expression in expressions {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
            Stmt::If(condition, then_body, else_body) => {
                check_expr_constant_reference_arguments(
                    condition,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(
                    then_body,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(
                    else_body,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::Eval(cases, otherwise) => {
                for (condition, body) in cases {
                    check_expr_constant_reference_arguments(
                        condition,
                        constants,
                        routines,
                        diagnostics,
                    );
                    check_block_constant_reference_arguments(
                        body,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
                check_block_constant_reference_arguments(
                    otherwise,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::While(condition, body) | Stmt::Repeat(body, condition) => {
                check_expr_constant_reference_arguments(
                    condition,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(body, constants, routines, diagnostics);
            }
            Stmt::For(_, start, end, step, body) => {
                for expression in [start, end, step] {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
                check_block_constant_reference_arguments(body, constants, routines, diagnostics);
            }
            Stmt::Dim(_, _, _, dimensions) => {
                for expression in dimensions {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
            Stmt::Call(name, arguments, line) => {
                check_constant_reference_call(
                    name,
                    arguments,
                    *line,
                    constants,
                    routines,
                    diagnostics,
                );
                for argument in arguments {
                    check_expr_constant_reference_arguments(
                        argument,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
        }
    }
}

fn check_expr_constant_reference_arguments(
    expression: &Expr,
    constants: &HashSet<String>,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match expression {
        Expr::Index(_, indexes) => {
            for expression in indexes {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::Field(base, _) => {
            check_expr_constant_reference_arguments(base, constants, routines, diagnostics)
        }
        Expr::NestedIndex(base, indexes) => {
            check_expr_constant_reference_arguments(base, constants, routines, diagnostics);
            for expression in indexes {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::ArrayLiteral(expressions) => {
            for expression in expressions.iter().flatten() {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::Unary(_, operand) => {
            check_expr_constant_reference_arguments(operand, constants, routines, diagnostics)
        }
        Expr::Binary(left, _, right) => {
            check_expr_constant_reference_arguments(left, constants, routines, diagnostics);
            check_expr_constant_reference_arguments(right, constants, routines, diagnostics);
        }
        Expr::Call(name, arguments, line) => {
            check_constant_reference_call(name, arguments, *line, constants, routines, diagnostics);
            for argument in arguments {
                check_expr_constant_reference_arguments(argument, constants, routines, diagnostics);
            }
        }
        Expr::Number(_) | Expr::String(_) | Expr::Boolean(_) | Expr::Variable(_) => {}
    }
}

fn check_constant_reference_call(
    name: &str,
    arguments: &[Expr],
    line: usize,
    constants: &HashSet<String>,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let reference_positions = if let Some(routine) = routines.get(name) {
        routine
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(index, parameter)| parameter.by_reference.then_some(index))
            .collect::<Vec<_>>()
    } else {
        match name {
            "inc" | "dec" => vec![0],
            "swap" | "intercambiar" | "get_color" | "get_curpos" | "get_scrsize" => {
                vec![0, 1]
            }
            _ => Vec::new(),
        }
    };
    for index in reference_positions {
        let Some(argument) = arguments.get(index) else {
            continue;
        };
        let Ok(target) = expression_target(argument) else {
            continue;
        };
        if let Some(constant) = target_root_name(&target)
            && constants.contains(constant)
        {
            diagnostics.push(diagnostic(
                line,
                1,
                format!("constant `{constant}` cannot be passed to a ref parameter"),
            ));
        }
    }
}

fn expression_target(expr: &Expr) -> Result<Target, RuntimeError> {
    target_from_expression(expr)
        .ok_or_else(|| runtime_error("a ref parameter requires a writable value"))
}

fn target_root_name(target: &Target) -> Option<&str> {
    match target {
        Target::Variable(name) | Target::Index(name, _) => Some(name),
        Target::Field(base, _) | Target::NestedIndex(base, _) => target_root_name(base),
    }
}

fn target_from_expression(expression: &Expr) -> Option<Target> {
    match expression {
        Expr::Variable(name) => Some(Target::Variable(name.clone())),
        Expr::Index(name, indices) => Some(Target::Index(name.clone(), indices.clone())),
        Expr::Field(base, field) => Some(Target::Field(
            Box::new(target_from_expression(base)?),
            field.clone(),
        )),
        Expr::NestedIndex(base, indices) => Some(Target::NestedIndex(
            Box::new(target_from_expression(base)?),
            indices.clone(),
        )),
        _ => None,
    }
}

fn type_of_target(target: &Target, variables: &HashMap<String, TypeSpec>) -> Option<TypeSpec> {
    match target {
        Target::Variable(name) => variables.get(name).cloned(),
        Target::Index(name, indices) => {
            let base = variables.get(name)?;
            indexed_type(base.clone(), indices.len())
        }
        Target::Field(base, field) => match type_of_target(base, variables)? {
            TypeSpec::Record(fields) => fields
                .into_iter()
                .find(|(name, _)| name == field)
                .map(|(_, field_type)| field_type),
            _ => None,
        },
        Target::NestedIndex(base, indices) => {
            indexed_type(type_of_target(base, variables)?, indices.len())
        }
    }
}

fn indexed_type(type_spec: TypeSpec, dimensions: usize) -> Option<TypeSpec> {
    match type_spec {
        TypeSpec::Array(shape, element) if dimensions > 0 && dimensions <= shape.len() => {
            if dimensions == shape.len() {
                Some(*element)
            } else {
                Some(TypeSpec::Array(shape[dimensions..].to_vec(), element))
            }
        }
        TypeSpec::String if dimensions == 1 => Some(TypeSpec::String),
        _ => None,
    }
}

fn checked_integer(value: f64, description: &str) -> Result<i64, RuntimeError> {
    if !value.is_finite()
        || value.fract() != 0.0
        || value < i64::MIN as f64
        || value > i64::MAX as f64
    {
        return Err(runtime_error(format!(
            "`{description}` must be a finite integer"
        )));
    }
    Ok(value as i64)
}

fn string_value<'a>(value: &'a Value, description: &str) -> Result<&'a str, RuntimeError> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(runtime_error(format!("{description} must be a string"))),
    }
}

fn find_string_position(haystack: &str, needle: &str, start: usize) -> usize {
    if start == 0 {
        return 0;
    }

    let byte_start = match haystack.char_indices().nth(start - 1) {
        Some((byte_index, _)) => byte_index,
        None => {
            return if needle.is_empty() && start == haystack.chars().count().saturating_add(1) {
                start
            } else {
                0
            };
        }
    };
    let suffix = &haystack[byte_start..];
    suffix
        .find(needle)
        .map(|byte_at| start + suffix[..byte_at].chars().count())
        .unwrap_or(0)
}

fn string_slice(text: &str, start: usize, length: Option<usize>) -> String {
    let byte_start = text
        .char_indices()
        .nth(start.saturating_sub(1))
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len());
    let suffix = &text[byte_start..];
    let byte_end = length
        .and_then(|length| {
            suffix
                .char_indices()
                .nth(length)
                .map(|(byte_index, _)| byte_start + byte_index)
        })
        .unwrap_or(text.len());
    text[byte_start..byte_end].to_owned()
}

fn replace_string_character(text: &str, position: usize, replacement: char) -> Option<String> {
    let mut characters = text.char_indices().skip(position.checked_sub(1)?);
    let (byte_start, _) = characters.next()?;
    let byte_end = characters
        .next()
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len());

    let mut updated = String::with_capacity(
        text.len()
            .saturating_sub(byte_end - byte_start)
            .saturating_add(replacement.len_utf8()),
    );
    updated.push_str(&text[..byte_start]);
    updated.push(replacement);
    updated.push_str(&text[byte_end..]);
    Some(updated)
}

#[cfg(test)]
mod memory_optimization_tests {
    use super::{Value, find_string_position, replace_string_character, set_nested, string_slice};

    #[test]
    fn position_search_keeps_unicode_and_empty_search_positions() {
        let text = "café café";

        assert_eq!(find_string_position(text, "é", 1), 4);
        assert_eq!(find_string_position(text, "é", 6), 9);
        assert_eq!(find_string_position(text, "", 10), 10);
        assert_eq!(find_string_position(text, "", 11), 0);
    }

    #[test]
    fn string_slices_keep_character_counts_and_out_of_range_behavior() {
        let text = "açã🙂";

        assert_eq!(string_slice(text, 2, Some(2)), "çã");
        assert_eq!(string_slice(text, 2, None), "çã🙂");
        assert_eq!(string_slice(text, 1, Some(0)), "");
        assert_eq!(string_slice(text, 2, Some(99)), "çã🙂");
        assert_eq!(string_slice(text, 6, Some(2)), "");
    }

    #[test]
    fn indexed_string_replacement_keeps_unicode_and_bounds() {
        assert_eq!(
            replace_string_character("açã🙂", 2, 'ж').as_deref(),
            Some("aжã🙂")
        );
        assert_eq!(replace_string_character("aç", 3, '🙂'), None);
        assert_eq!(replace_string_character("aç", 0, '🙂'), None);
    }

    #[test]
    fn nested_string_replacement_keeps_unicode_and_bounds() {
        let mut value = Value::String("açã🙂".to_owned());

        set_nested(&mut value, &[2], Value::String("ж".to_owned()))
            .expect("valid nested string replacement");

        assert_eq!(value, Value::String("aжã🙂".to_owned()));
        assert!(set_nested(&mut value, &[6], Value::String("x".to_owned())).is_err());
    }
}

fn compare_simple_values(left: &Value, right: &Value) -> Result<std::cmp::Ordering, RuntimeError> {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left
            .partial_cmp(right)
            .ok_or_else(|| runtime_error("cannot compare NaN values")),
        (Value::String(left), Value::String(right)) => Ok(left.cmp(right)),
        (Value::Boolean(left), Value::Boolean(right)) => Ok(left.cmp(right)),
        _ => Err(runtime_error(
            "`max` and `min` require two values of the same simple type",
        )),
    }
}

fn format_number(values: &[Value]) -> Result<String, RuntimeError> {
    let number = match values.first() {
        Some(Value::Number(number)) => *number,
        _ => return Err(runtime_error("`str` expects a numeric first argument")),
    };
    let width = if let Some(value) = values.get(1) {
        usize::try_from(checked_integer(number_value(value)?, "`str` width")?)
            .ok()
            .filter(|width| *width <= 100_000)
            .ok_or_else(|| runtime_error("`str` width must be between 0 and 100000"))?
    } else {
        0
    };
    let decimals = if let Some(value) = values.get(2) {
        usize::try_from(checked_integer(number_value(value)?, "`str` decimals")?)
            .ok()
            .filter(|decimals| *decimals <= 100)
            .ok_or_else(|| runtime_error("`str` decimals must be between 0 and 100"))?
    } else {
        2
    };
    let fill = if let Some(value) = values.get(3) {
        let text = string_value(value, "`str` fill character")?;
        let mut chars = text.chars();
        let character = chars
            .next()
            .ok_or_else(|| runtime_error("`str` fill character cannot be empty"))?;
        if chars.next().is_some() {
            return Err(runtime_error(
                "`str` fill character must contain one character",
            ));
        }
        character
    } else {
        ' '
    };
    if !number.is_finite() {
        return Err(runtime_error("`str` cannot format a non-finite number"));
    }
    let rendered = format!("{number:.decimals$}");
    if width == 0 || rendered.chars().count() >= width {
        return Ok(rendered);
    }
    Ok(std::iter::repeat_n(fill, width - rendered.chars().count()).collect::<String>() + &rendered)
}

fn number_value(value: &Value) -> Result<f64, RuntimeError> {
    match value {
        Value::Number(number) => Ok(*number),
        _ => Err(runtime_error("expected a numeric value")),
    }
}

fn make_array(dimensions: &[usize], base: &Value) -> Value {
    if dimensions.len() == 1 {
        Value::Array(vec![base.clone(); dimensions[0]])
    } else {
        Value::Array(
            (0..dimensions[0])
                .map(|_| make_array(&dimensions[1..], base))
                .collect(),
        )
    }
}

fn same_kind(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(_), Value::Number(_))
        | (Value::String(_), Value::String(_))
        | (Value::Boolean(_), Value::Boolean(_)) => true,
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same_kind(a, b))
        }
        (Value::Record(left), Value::Record(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|((_, a), (_, b))| same_kind(a, b))
        }
        _ => false,
    }
}

fn value_matches_type(value: &Value, type_spec: &TypeSpec) -> bool {
    match (value, type_spec) {
        (Value::Number(_), TypeSpec::Number)
        | (Value::String(_), TypeSpec::String)
        | (Value::Boolean(_), TypeSpec::Boolean) => true,
        (Value::Array(values), TypeSpec::Array(shape, element_type)) => {
            array_matches_type_spec(values, shape, element_type)
        }
        (Value::ArrayLiteral { values, fill }, TypeSpec::Array(shape, element_type)) => {
            array_literal_matches(values, *fill, shape, element_type)
        }
        (Value::Record(values), TypeSpec::Record(fields)) => {
            values.len() == fields.len()
                && values
                    .iter()
                    .zip(fields)
                    .all(|((_, value), (_, expected))| value_matches_type(value, expected))
        }
        (
            Value::ArrayLiteral {
                values,
                fill: false,
            },
            TypeSpec::Record(fields),
        ) => {
            values.len() == fields.len()
                && values
                    .iter()
                    .zip(fields)
                    .all(|(value, (_, expected))| value_matches_type(value, expected))
        }
        _ => false,
    }
}

fn array_matches_type_spec(
    values: &[Value],
    shape: &[Option<usize>],
    element_type: &TypeSpec,
) -> bool {
    if shape.is_empty() || shape[0].is_some_and(|expected| values.len() != expected) {
        return false;
    }
    if shape.len() == 1 {
        values
            .iter()
            .all(|item| value_matches_type(item, element_type))
    } else {
        let nested_type = TypeSpec::Array(shape[1..].to_vec(), Box::new(element_type.clone()));
        values
            .iter()
            .all(|item| value_matches_type(item, &nested_type))
    }
}

fn array_literal_matches(
    values: &[Value],
    fill: bool,
    shape: &[Option<usize>],
    element_type: &TypeSpec,
) -> bool {
    let Some(expected_length) = shape.first().copied() else {
        return false;
    };
    match expected_length {
        Some(length) if fill && values.len() <= length => {}
        Some(length) if !fill && values.len() == length => {}
        None if !fill => {}
        _ => return false,
    }
    let item_type = if shape.len() == 1 {
        element_type.clone()
    } else {
        TypeSpec::Array(shape[1..].to_vec(), Box::new(element_type.clone()))
    };
    values
        .iter()
        .all(|value| value_matches_type(value, &item_type))
}

fn coerce_like(expected: &Value, replacement: Value) -> Result<Value, RuntimeError> {
    match (expected, replacement) {
        (
            Value::Record(fields),
            Value::ArrayLiteral {
                values,
                fill: false,
            },
        ) => {
            if fields.len() != values.len() {
                return Err(runtime_error(
                    "record literal has the wrong number of fields",
                ));
            }
            let mut result = Vec::with_capacity(fields.len());
            for ((name, expected), value) in fields.iter().zip(values) {
                result.push((name.clone(), coerce_like(expected, value)?));
            }
            Ok(Value::Record(result))
        }
        (Value::Record(fields), Value::Record(values)) => {
            if fields.len() != values.len() {
                return Err(runtime_error("record value has the wrong number of fields"));
            }
            let mut result = Vec::with_capacity(fields.len());
            for ((name, expected), (_, value)) in fields.iter().zip(values) {
                result.push((name.clone(), coerce_like(expected, value)?));
            }
            Ok(Value::Record(result))
        }
        (Value::Array(items), Value::ArrayLiteral { values, fill }) => {
            if items.is_empty() {
                if fill {
                    return Err(runtime_error(
                        "array fill marker requires an allocated array size",
                    ));
                }
                return Ok(Value::Array(values));
            }
            if values.len() > items.len() || !fill && items.len() != values.len() {
                return Err(runtime_error(
                    "array literal does not match the declared array",
                ));
            }
            let mut result = Vec::with_capacity(items.len());
            for index in 0..items.len() {
                if let Some(value) = values.get(index) {
                    result.push(coerce_like(&items[index], value.clone())?);
                } else {
                    result.push(default_like(&items[index]));
                }
            }
            Ok(Value::Array(result))
        }
        (Value::Array(items), Value::Array(values)) => {
            if items.is_empty() {
                return Ok(Value::Array(values));
            }
            if items.len() != values.len() {
                return Err(runtime_error(
                    "array value does not match the declared array",
                ));
            }
            items
                .iter()
                .zip(values)
                .map(|(expected, replacement)| coerce_like(expected, replacement))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        (expected, replacement) if same_kind(expected, &replacement) => Ok(replacement),
        _ => Err(runtime_error("value does not match the declared type")),
    }
}

fn default_like(value: &Value) -> Value {
    match value {
        Value::Number(_) => Value::Number(0.0),
        Value::String(_) => Value::String(String::new()),
        Value::Boolean(_) => Value::Boolean(false),
        Value::Array(values) => Value::Array(values.iter().map(default_like).collect()),
        Value::Record(fields) => Value::Record(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), default_like(value)))
                .collect(),
        ),
        Value::ArrayLiteral { values, fill } => Value::ArrayLiteral {
            values: values.iter().map(default_like).collect(),
            fill: *fill,
        },
    }
}

fn record_field<'a>(value: &'a Value, field: &str) -> Option<&'a Value> {
    let Value::Record(fields) = value else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == field)
        .map(|(_, value)| value)
}

fn indexed_value(value: Value, index: usize) -> Result<Value, RuntimeError> {
    match value {
        Value::Array(items) => items
            .get(index - 1)
            .cloned()
            .ok_or_else(|| runtime_error(format!("array index {index} out of bounds"))),
        Value::String(text) => text
            .chars()
            .nth(index - 1)
            .map(|character| Value::String(character.to_string()))
            .ok_or_else(|| runtime_error(format!("string index {index} out of bounds"))),
        _ => Err(runtime_error("value cannot be indexed")),
    }
}

fn split_input_fields(source: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return source
            .chars()
            .map(|character| character.to_string())
            .collect();
    }
    let separator = separator.chars().next().unwrap_or(',');
    let mut fields = Vec::new();
    let (mut start, mut quote) = (0, false);
    for (index, character) in source.char_indices() {
        if character == '"' {
            quote = !quote;
        } else if character == separator && !quote {
            fields.push(source[start..index].trim().to_owned());
            start = index + 1;
        }
    }
    fields.push(source[start..].trim().to_owned());
    fields
}

fn format_value(value: &Value, separator: &str, undimensioned_marker: &str) -> String {
    match value {
        Value::Array(values) if values.is_empty() => undimensioned_marker.to_owned(),
        Value::Array(values) => values
            .iter()
            .map(|value| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        Value::ArrayLiteral { values, .. } => values
            .iter()
            .map(|value| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        Value::Record(fields) => fields
            .iter()
            .map(|(_, value)| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        value => value.to_string(),
    }
}

fn is_environment_builtin(name: &str) -> bool {
    matches!(
        name,
        "beep"
            | "cls"
            | "eof"
            | "get_color"
            | "get_curpos"
            | "get_scrsize"
            | "readkey"
            | "set_color"
            | "set_curpos"
            | "set_stdin"
            | "set_stdout"
            | "runcmd"
            | "terminar"
    )
}

fn validate_environment_argument_types(name: &str, values: &[Value]) -> Result<(), RuntimeError> {
    let numeric = |value: &Value| matches!(value, Value::Number(_));
    let string = |value: &Value| matches!(value, Value::String(_));
    let valid = match name {
        "beep" => values.iter().all(numeric),
        "readkey" => values.first().is_none_or(numeric),
        "get_color" | "get_curpos" | "get_scrsize" | "set_color" | "set_curpos" => {
            values.iter().all(numeric)
        }
        "set_stdin" | "runcmd" | "terminar" => values.iter().all(string),
        "set_stdout" => values.iter().all(string)
            && values.get(1).is_none_or(
                |mode| matches!(mode, Value::String(mode) if matches!(mode.as_str(), "wt" | "at")),
            ),
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(runtime_error(format!(
            "`{name}` received an argument with the wrong type"
        )))
    }
}

fn validate_environment_result_type(name: &str, value: &Value) -> Result<(), RuntimeError> {
    let valid = match name {
        "eof" | "set_stdin" | "set_stdout" => matches!(value, Value::Boolean(_)),
        "readkey" | "runcmd" => matches!(value, Value::Number(_)),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(runtime_error(format!(
            "host `{name}` returned a value with the wrong type"
        )))
    }
}

fn parse_input_value(
    expected: &Value,
    fields: &[String],
    field_at: &mut usize,
) -> Result<Value, RuntimeError> {
    match expected {
        Value::Array(values) => Ok(Value::Array(
            values
                .iter()
                .map(|expected| parse_input_value(expected, fields, field_at))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Value::Record(record_fields) => Ok(Value::Record(
            record_fields
                .iter()
                .map(|(name, expected)| {
                    parse_input_value(expected, fields, field_at).map(|value| (name.clone(), value))
                })
                .collect::<Result<Vec<_>, _>>()?,
        )),
        scalar => {
            let field = fields
                .get(*field_at)
                .ok_or_else(|| runtime_error("not enough input fields for `leer`"))?;
            *field_at += 1;
            match scalar {
                Value::Number(_) => field
                    .parse()
                    .map(Value::Number)
                    .map_err(|_| runtime_error("numeric input expected")),
                Value::String(_) => {
                    let text = field
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(field);
                    Ok(Value::String(text.to_owned()))
                }
                Value::Boolean(_) => match field.as_str() {
                    "true" | "verdadero" => Ok(Value::Boolean(true)),
                    "false" | "falso" => Ok(Value::Boolean(false)),
                    _ => Err(runtime_error("boolean input expected")),
                },
                Value::Array(_) | Value::Record(_) | Value::ArrayLiteral { .. } => unreachable!(),
            }
        }
    }
}

fn set_nested(
    value: &mut Value,
    indices: &[usize],
    replacement: Value,
) -> Result<(), RuntimeError> {
    if indices.is_empty() {
        return Err(runtime_error("array index expected"));
    }
    if let Value::String(text) = value {
        if indices.len() != 1 {
            return Err(runtime_error("a string index takes one position"));
        }
        let Value::String(replacement) = replacement else {
            return Err(runtime_error("a string index accepts a character string"));
        };
        let mut replacement_chars = replacement.chars();
        let Some(character) = replacement_chars.next() else {
            return Err(runtime_error("a string index needs one character"));
        };
        if replacement_chars.next().is_some() {
            return Err(runtime_error("a string index needs one character"));
        }
        *text = replace_string_character(text, indices[0], character)
            .ok_or_else(|| runtime_error("string index out of bounds"))?;
        return Ok(());
    }
    let Value::Array(items) = value else {
        return Err(runtime_error("too many array indices"));
    };
    let position = indices[0];
    let slot = items
        .get_mut(position - 1)
        .ok_or_else(|| runtime_error(format!("array index {position} out of bounds")))?;
    if indices.len() == 1 {
        *slot = coerce_like(slot, replacement)?;
        Ok(())
    } else {
        set_nested(slot, &indices[1..], replacement)
    }
}

fn set_nested_unchecked(
    value: &mut Value,
    indices: &[usize],
    replacement: Value,
) -> Result<(), RuntimeError> {
    if indices.is_empty() {
        return Err(runtime_error("array index expected"));
    }
    let Value::Array(items) = value else {
        return Err(runtime_error("too many array indices"));
    };
    let position = indices[0];
    let slot = items
        .get_mut(position - 1)
        .ok_or_else(|| runtime_error(format!("array index {position} out of bounds")))?;
    if indices.len() == 1 {
        *slot = replacement;
        Ok(())
    } else {
        set_nested_unchecked(slot, &indices[1..], replacement)
    }
}

fn binary(left: Value, op: Op, right: Value) -> Result<Value, RuntimeError> {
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

fn number(value: Value) -> Result<f64, RuntimeError> {
    if let Value::Number(n) = value {
        Ok(n)
    } else {
        Err(runtime_error("numeric value expected"))
    }
}
fn boolean(value: Value) -> Result<bool, RuntimeError> {
    if let Value::Boolean(b) = value {
        Ok(b)
    } else {
        Err(runtime_error("boolean value expected"))
    }
}
fn to_index(number: f64) -> Result<usize, RuntimeError> {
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
