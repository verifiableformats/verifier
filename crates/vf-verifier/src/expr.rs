//! CEL expressions: compiled once, evaluated without a clock or a network, within a fixed budget.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use cel::objects::{Key, Map};
use cel::{Context, Env, Program, RuntimeOptions, Value, extensions};

use crate::functions;

/// The most iterations of comprehensions (`all`, `exists`, `map`, `filter`) one evaluation may perform. A count, not
/// a time, so that the same input always gives the same result.
const MAX_ITERATIONS: u64 = 1_000_000;

/// The names the engine binds itself, which values and graphs may not take.
pub(crate) const RESERVED: [&str; 5] = ["root", "self", "index", "path", "kinds"];

/// A standard CEL extension, added to an environment.
type Library = fn(&mut Env) -> Result<(), cel::DeclarationError>;

static ENV: LazyLock<Arc<Env>> = LazyLock::new(|| {
    let mut env = Env::stdlib();
    let libraries: [Library; 5] = [
        extensions::strings,
        extensions::lists,
        extensions::sets,
        extensions::bindings,
        extensions::two_var_comprehensions,
    ];
    for add in libraries {
        add(&mut env).expect("a standard CEL extension registers");
    }
    env.set_options(RuntimeOptions::default().with_max_iterations(MAX_ITERATIONS));
    Arc::new(env)
});

/// A compiled CEL expression.
#[derive(Clone, Debug)]
pub(crate) struct Expr {
    source: String,
    program: Arc<Program>,
}

impl Expr {
    /// Compiles an expression, or says why it does not compile.
    pub fn compile(source: &str) -> Result<Self, String> {
        let program = ENV.compile(source).map_err(|errors| errors.to_string())?;
        Ok(Self {
            source: source.to_owned(),
            program: Arc::new(program),
        })
    }

    /// The expression as written.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Evaluates the expression in a context, or says why it cannot be evaluated.
    pub fn eval(&self, context: &Context<'_, '_>) -> Result<Value, String> {
        self.program.execute(context).map_err(|error| error.to_string())
    }
}

/// A context with the verifier's functions and the whole file bound to `root`.
pub(crate) fn root_context(root: Value) -> Context<'static, 'static> {
    let mut context = Context::with_env(Arc::clone(&ENV));
    functions::add_to(&mut context);
    context.add_variable_from_value("root", root);
    context
}

/// Converts a JSON value to a CEL value. A whole number is an `int`, unless it only fits a `uint`; any other number
/// is a `double`.
pub(crate) fn to_cel(value: &serde_json::Value) -> Value {
    use serde_json::Value as Json;
    match value {
        Json::Null => Value::Null,
        Json::Bool(flag) => Value::Bool(*flag),
        Json::Number(number) => {
            if let Some(whole) = number.as_i64() {
                Value::Int(whole)
            } else if let Some(whole) = number.as_u64() {
                Value::UInt(whole)
            } else {
                Value::Float(number.as_f64().unwrap_or(f64::NAN))
            }
        }
        Json::String(text) => Value::String(Arc::new(text.clone())),
        Json::Array(items) => Value::List(Arc::new(items.iter().map(to_cel).collect())),
        Json::Object(fields) => {
            let map: HashMap<Key, Value> = fields
                .iter()
                .map(|(name, item)| (Key::String(Arc::new(name.clone())), to_cel(item)))
                .collect();
            Value::Map(Map { map: Arc::new(map) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(source: &str) -> Result<Value, String> {
        Expr::compile(source)?.eval(&root_context(Value::Null))
    }

    #[test]
    fn the_standard_extensions_are_there() {
        assert_eq!(
            eval("' a '.trim() + 'b.c'.split('.')[1]"),
            Ok(Value::String(Arc::new("ac".into())))
        );
        assert_eq!(eval("cel.bind(x, [1, 1, 2], x.distinct().size())"), Ok(Value::Int(2)));
        assert_eq!(eval("['a', 'b'].all(i, v, i == 0 || v == 'b')"), Ok(Value::Bool(true)));
    }

    #[test]
    fn a_syntax_error_does_not_compile() {
        assert!(Expr::compile("self.price >").is_err());
    }

    #[test]
    fn evaluation_stops_at_the_iteration_budget() {
        let ten = "[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]";
        let source = format!(
            "{ten}.all(a, {ten}.all(b, {ten}.all(c, {ten}.all(d, {ten}.all(e, {ten}.all(f, {ten}.all(g, true)))))))"
        );
        let result = eval(&source);
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn whole_numbers_are_ints() {
        let value = to_cel(&serde_json::json!({"n": 3, "x": 2.5, "big": u64::MAX}));
        let mut context = root_context(value);
        context.add_variable_from_value("unused", Value::Null);
        let check = |source: &str| Expr::compile(source).unwrap().eval(&context).unwrap();
        assert_eq!(
            check("type(root.n) == int && type(root.x) == double && type(root.big) == uint"),
            Value::Bool(true)
        );
    }

    #[test]
    fn there_is_no_clock() {
        assert!(eval("now()").is_err());
    }
}
