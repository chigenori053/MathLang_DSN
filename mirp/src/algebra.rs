//! DSN algebra adapters for the bounded ReasonScript arithmetic.
mod calculus;
pub use calculus::{
    derivative_value, polynomial_antiderivative_value, CalculusInput, FiniteSumInput,
};
pub mod scientific;
use crate::exact::ExactRational;
use crate::intent::AlgebraExpression as Expr;
use crate::pif::parser::parse_expression;
use crate::session::run_reason_source;
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const CASES_START: &str = r"\begin{cases}";
const CASES_END: &str = r"\end{cases}";
const COEFFICIENT_LIMIT: i64 = 1_000_000;
type Terms = BTreeMap<[u8; 2], Q>;
type Bindings = BTreeMap<String, Q>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlgebraAnswer {
    Scientific {
        result: scientific::Scientific,
    },
    ScientificDerivative {
        result: Box<scientific::Derivative>,
    },
    ScientificIntegral {
        result: Box<scientific::Integral>,
    },
    Polynomial {
        variable: Option<String>,
        coefficients: [ExactRational; 6],
    },
    Antiderivative {
        variable: String,
        coefficients: [ExactRational; 6],
    },
    CalculusValue {
        value: ExactRational,
    },
    Function {
        name: String,
        variable: String,
        coefficients: [ExactRational; 6],
    },
    FunctionValue {
        name: String,
        argument: ExactRational,
        value: ExactRational,
    },
    LinearSystem {
        variables: [String; 2],
        status: SystemStatus,
        values: Option<[ExactRational; 2]>,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SystemStatus {
    Solved,
    InfiniteSolutions,
    Contradiction,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AlgebraResult {
    pub answer: AlgebraAnswer,
    pub verification: Value,
    pub trace: Value,
}

pub fn calculate(source: &str) -> Result<AlgebraResult, String> {
    let source = source.trim();
    if let Some(result) = calculus::calculate(source) {
        return result;
    }
    if !source.starts_with(CASES_START) && scientific::uses_scientific(source) {
        return scientific::calculate(source);
    }
    let (answer, trace, method) = if let Some(body) = source.strip_prefix(CASES_START) {
        let end = body
            .find(CASES_END)
            .ok_or_else(|| syntax("expected \\end{cases}"))?;
        let (body, suffix) = body.split_at(end);
        let tail = suffix[CASES_END.len()..].trim();
        let names = if tail.is_empty() {
            None
        } else {
            let list = tail
                .strip_prefix(r"\mid")
                .ok_or_else(|| syntax("expected \\mid after system"))?;
            let (a, b) = pair(list, ",")?;
            Some([name(a)?, name(b)?])
        };
        let (answer, trace) = system(body, names)?;
        (answer, trace, "exact substitution and rank")
    } else if let Some((definition, call)) = source.split_once(';') {
        let (answer, trace) = function(definition, call)?;
        (answer, trace, "exact polynomial evaluation")
    } else if source.contains('=') && !source.contains(r"\mid") {
        let (name, variable, expr) = function_definition(source)?;
        let (coefficients, trace) =
            polynomial(&expr, std::slice::from_ref(&variable), &Bindings::new())?;
        let answer = AlgebraAnswer::Function {
            name,
            variable,
            coefficients: coefficients.each_ref().map(ExactRational::from),
        };
        (answer, trace, "independent exact coefficients")
    } else {
        let (text, bindings) = if let Some((text, values)) = source.split_once(r"\mid") {
            (text, parse_bindings(values)?)
        } else {
            (source, Bindings::new())
        };
        let expr = parse(text)?;
        let mut names = variables(&expr);
        if bindings.keys().any(|key| !names.remove(key)) {
            return Err(invalid("binding names must occur in the expression"));
        }
        if names.len() > 1 {
            return Err(invalid(
                "bind variables with \\mid until at most one is free",
            ));
        }
        let names: Vec<_> = names.into_iter().collect();
        let (coefficients, trace) = polynomial(&expr, &names, &bindings)?;
        let answer = AlgebraAnswer::Polynomial {
            variable: names.into_iter().next(),
            coefficients: coefficients.each_ref().map(ExactRational::from),
        };
        (answer, trace, "independent exact coefficients")
    };
    Ok(AlgebraResult {
        answer,
        verification: json!({"status":"VERIFIED","method":method}),
        trace,
    })
}

fn syntax(s: impl std::fmt::Display) -> String {
    format!("INPUT_SYNTAX: {s}")
}
fn invalid(s: impl std::fmt::Display) -> String {
    format!("CAPABILITY_INPUT_INVALID: {s}")
}
fn bad() -> String {
    "CAPABILITY_OUTPUT_INVALID: algebra verification failed".into()
}

fn parse(s: &str) -> Result<Expr, String> {
    parse_expression(s, true).map_err(syntax)
}

fn pair<'a>(text: &'a str, separator: &str) -> Result<(&'a str, &'a str), String> {
    let (left, right) = text
        .split_once(separator)
        .ok_or_else(|| syntax(format!("expected '{separator}'")))?;
    if right.contains(separator) {
        return Err(syntax(format!("expected exactly one '{separator}'")));
    }
    Ok((left.trim(), right.trim()))
}

fn name(text: &str) -> Result<String, String> {
    if !text
        .trim()
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_{}".contains(&b))
    {
        return Err(syntax("expected an identifier"));
    }
    let name = match parse(text)? {
        Expr::Variable => "x".into(),
        Expr::NamedVariable(name) => name,
        _ => return Err(syntax("expected an identifier")),
    };
    if name.len() > 80 {
        return Err(invalid("identifier exceeds 80 characters"));
    }
    Ok(name)
}

fn variables(expr: &Expr) -> BTreeSet<String> {
    fn collect(expr: &Expr, names: &mut BTreeSet<String>) {
        match expr {
            Expr::Variable => {
                names.insert("x".into());
            }
            Expr::NamedVariable(name) => {
                names.insert(name.clone());
            }
            Expr::Constant(_) => {}
            Expr::Square(a) | Expr::Power(a, _) => collect(a, names),
            Expr::Add(a, b) | Expr::Subtract(a, b) | Expr::Multiply(a, b) | Expr::Divide(a, b) => {
                collect(a, names);
                collect(b, names);
            }
        }
    }
    let mut names = BTreeSet::new();
    collect(expr, &mut names);
    names
}

fn parse_bindings(text: &str) -> Result<Bindings, String> {
    let mut bindings = Bindings::new();
    for binding in text.split(',') {
        let (key, value) = pair(binding, "=")?;
        let key = name(key)?;
        if bindings.contains_key(&key) {
            return Err(invalid("duplicate variable binding"));
        }
        let value = evaluate(&parse(value)?, &[], &Bindings::new())?;
        bindings.insert(key, value.get(&[0, 0]).cloned().unwrap_or_default());
    }
    Ok(bindings)
}

fn integers<'a>(
    values: impl IntoIterator<Item = &'a Q> + Clone,
    limit: i64,
) -> Result<(Vec<i64>, i64), String> {
    let denominator = values
        .clone()
        .into_iter()
        .fold(BigInt::one(), |lcm, value| {
            &lcm * Q::new(lcm.clone(), value.denom().clone()).denom()
        });
    let den = denominator
        .to_i64()
        .filter(|n| *n <= COEFFICIENT_LIMIT)
        .ok_or_else(|| invalid("common denominator exceeds 1000000"))?;
    let nums = values
        .into_iter()
        .map(|v| {
            (v * &denominator)
                .to_integer()
                .to_i64()
                .filter(|n| n.unsigned_abs() <= limit as u64)
                .ok_or_else(|| invalid(format!("coefficient exceeds {limit}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((nums, den))
}

fn constant(q: Q) -> Terms {
    BTreeMap::from([([0, 0], q)])
}

fn multiply(a: &Terms, b: &Terms) -> Result<Terms, String> {
    let mut result = Terms::new();
    for (i, a) in a {
        for (j, b) in b {
            let exponent = [i[0] + j[0], i[1] + j[1]];
            *result.entry(exponent).or_default() += a * b;
        }
    }
    bounded(result)
}

fn bounded(mut terms: Terms) -> Result<Terms, String> {
    terms.retain(|_, v| !v.is_zero());
    if terms.keys().any(|e| e[0] + e[1] > 5) {
        return Err(invalid("polynomial degree exceeds five"));
    }
    integers(terms.values(), COEFFICIENT_LIMIT)?;
    Ok(terms)
}

fn evaluate(expr: &Expr, names: &[String], bindings: &Bindings) -> Result<Terms, String> {
    let terms = match expr {
        Expr::Constant(n) => constant(Q::from_integer((*n).into())),
        Expr::Variable | Expr::NamedVariable(_) => {
            let key = if let Expr::NamedVariable(name) = expr {
                name.as_str()
            } else {
                "x"
            };
            if let Some(value) = bindings.get(key) {
                constant(value.clone())
            } else if let Some(index) = names.iter().position(|name| name == key) {
                let mut power = [0, 0];
                power[index] = 1;
                BTreeMap::from([(power, Q::one())])
            } else {
                return Err(invalid(format!("unbound variable {key}")));
            }
        }
        Expr::Add(a, b) | Expr::Subtract(a, b) => {
            let mut terms = evaluate(a, names, bindings)?;
            for (e, value) in evaluate(b, names, bindings)? {
                let target = terms.entry(e).or_default();
                if matches!(expr, Expr::Add(..)) {
                    *target += value;
                } else {
                    *target -= value;
                }
            }
            terms
        }
        Expr::Multiply(a, b) => {
            return multiply(
                &evaluate(a, names, bindings)?,
                &evaluate(b, names, bindings)?,
            )
        }
        Expr::Divide(a, b) => {
            let divisor = evaluate(b, names, bindings)?;
            let Some(q) = divisor.get(&[0, 0]).filter(|_| divisor.len() == 1) else {
                return Err(invalid(
                    "fraction denominator must be a nonzero rational constant",
                ));
            };
            let mut terms = evaluate(a, names, bindings)?;
            for value in terms.values_mut() {
                *value /= q;
            }
            terms
        }
        Expr::Square(a) | Expr::Power(a, _) => {
            let exponent = if let Expr::Power(_, n) = expr { *n } else { 2 };
            let base = evaluate(a, names, bindings)?;
            let mut terms = constant(Q::one());
            for _ in 0..exponent {
                terms = multiply(&terms, &base)?;
            }
            terms
        }
    };
    bounded(terms)
}

#[derive(Default)]
struct Nodes {
    kinds: Vec<i64>,
    values: Vec<i64>,
    lefts: Vec<usize>,
    rights: Vec<usize>,
}

impl Nodes {
    fn push(&mut self, kind: i64, value: i64, left: usize, right: usize) -> Result<usize, String> {
        let index = self.kinds.len();
        if index == 64 {
            return Err(invalid("polynomial exceeds 64 evaluator nodes"));
        }
        self.kinds.push(kind);
        self.values.push(value);
        self.lefts.push(left);
        self.rights.push(right);
        Ok(index)
    }

    fn compile(&mut self, expr: &Expr, bindings: &Bindings) -> Result<usize, String> {
        match expr {
            Expr::Constant(n) => self.push(0, *n, 0, 0),
            Expr::Variable | Expr::NamedVariable(_) => {
                let key = if let Expr::NamedVariable(name) = expr {
                    name.as_str()
                } else {
                    "x"
                };
                if let Some(q) = bindings.get(key) {
                    let (nums, d) = integers([q], COEFFICIENT_LIMIT)?;
                    let n = self.push(0, nums[0], 0, 0)?;
                    if d == 1 {
                        return Ok(n);
                    }
                    let d = self.push(0, d, 0, 0)?;
                    self.push(5, 0, n, d)
                } else {
                    self.push(1, 0, 0, 0)
                }
            }
            Expr::Add(a, b) | Expr::Subtract(a, b) | Expr::Multiply(a, b) | Expr::Divide(a, b) => {
                let l = self.compile(a, bindings)?;
                let r = self.compile(b, bindings)?;
                let kind = match expr {
                    Expr::Add(..) => 2,
                    Expr::Subtract(..) => 3,
                    Expr::Multiply(..) => 4,
                    _ => 5,
                };
                self.push(kind, 0, l, r)
            }
            Expr::Square(a) | Expr::Power(a, _) => {
                let l = self.compile(a, bindings)?;
                let exponent = if let Expr::Power(_, n) = expr {
                    i64::from(*n)
                } else {
                    2
                };
                self.push(6, exponent, l, 0)
            }
        }
    }
}

fn execute(source: String) -> Result<Value, String> {
    run_reason_source(&source, &[]).map_err(|e| format!("CAPABILITY_EXECUTION_FAILED: {e}"))
}

fn polynomial(
    expr: &Expr,
    names: &[String],
    bindings: &Bindings,
) -> Result<([Q; 6], Value), String> {
    let (coefficients, source) = polynomial_request(expr, names, bindings)?;
    let trace = execute(source)?;
    verify_polynomial(&trace, &coefficients)?;
    Ok((coefficients, trace))
}

fn polynomial_request(
    expr: &Expr,
    names: &[String],
    bindings: &Bindings,
) -> Result<([Q; 6], String), String> {
    let terms = evaluate(expr, names, bindings)?;
    let coefficients =
        std::array::from_fn(|i| terms.get(&[i as u8, 0]).cloned().unwrap_or_default());
    let mut nodes = Nodes::default();
    nodes.compile(expr, bindings)?;
    let source = format!(
        "Polynomial::PolyEvaluate({:?}, {:?}, {:?}, {:?})",
        nodes.kinds, nodes.values, nodes.lefts, nodes.rights
    );
    Ok((coefficients, source))
}

fn verify_polynomial(trace: &Value, coefficients: &[Q; 6]) -> Result<(), String> {
    if trace["valid"] != true {
        return Err(bad());
    }
    let denominator = trace["denominator"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or_else(bad)?;
    let powers: [i64; 6] =
        serde_json::from_value(trace["coefficients"].clone()).map_err(|_| bad())?;
    if !powers
        .into_iter()
        .zip(coefficients)
        .all(|(n, q)| &Q::new(n.into(), denominator.into()) == q)
    {
        return Err(bad());
    }
    Ok(())
}

fn call(input: &str) -> Result<(String, &str), String> {
    let (f, arg) = input
        .trim()
        .split_once('(')
        .ok_or_else(|| syntax("expected function application"))?;
    let arg = arg
        .strip_suffix(')')
        .ok_or_else(|| syntax("expected closing ')'"))?;
    Ok((name(f)?, arg))
}

fn function_definition(definition: &str) -> Result<(String, String, Expr), String> {
    let (signature, body) = pair(definition, "=")?;
    let (f, parameter) = call(signature)?;
    Ok((f, name(parameter)?, parse(body)?))
}

fn function(definition: &str, invocation: &str) -> Result<(AlgebraAnswer, Value), String> {
    let (f, parameter, expr) = function_definition(definition)?;
    let (called, argument) = call(invocation)?;
    if called != f {
        return Err(invalid("function application must use the declared name"));
    }
    let terms = evaluate(&parse(argument)?, &[], &Bindings::new())?;
    let argument = terms.get(&[0, 0]).cloned().unwrap_or_default();
    let (x, xd) = integers([&argument], 20)?;
    if xd > 20 {
        return Err(invalid("function argument denominator exceeds 20"));
    }
    let (coeffs, trace) = polynomial(&expr, std::slice::from_ref(&parameter), &Bindings::new())?;
    let (nums, den) = integers(&coeffs, COEFFICIENT_LIMIT)?;
    let execution = execute(format!(
        "JuniorHigh::JFunctionValue({nums:?}, {den}, {}, {xd})",
        x[0]
    ))?;
    if execution["status"] == "RESOURCE_LIMIT" {
        return Err("RESOURCE_LIMIT: function evaluation".into());
    }
    let expected: Q = coeffs
        .into_iter()
        .enumerate()
        .map(|(power, coefficient)| coefficient * argument.pow(power as i32))
        .sum();
    if execution["status"] != "CALCULATED" || fraction(&execution["value"])? != expected {
        return Err(bad());
    }
    Ok((
        AlgebraAnswer::FunctionValue {
            name: f,
            argument: ExactRational::from(&argument),
            value: ExactRational::from(&expected),
        },
        json!({"polynomial":trace,"evaluation":execution,"variable":parameter}),
    ))
}

fn fraction(value: &Value) -> Result<Q, String> {
    let n = value["numerator"].as_i64().ok_or_else(bad)?;
    let d = value["denominator"]
        .as_i64()
        .filter(|d| *d > 0)
        .ok_or_else(bad)?;
    Ok(Q::new(n.into(), d.into()))
}

fn system(body: &str, declared: Option<[String; 2]>) -> Result<(AlgebraAnswer, Value), String> {
    let (first, second) = pair(body, r"\\")?;
    let (l1, r1) = pair(first, "=")?;
    let (l2, r2) = pair(second, "=")?;
    let rows = [(parse(l1)?, parse(r1)?), (parse(l2)?, parse(r2)?)];
    let mut names = BTreeSet::new();
    for (a, b) in &rows {
        names.extend(variables(a));
        names.extend(variables(b));
    }
    let names = match declared {
        Some(names) if names[0] != names[1] => names,
        Some(_) => return Err(invalid("system variables must be distinct")),
        None if names.len() == 2 => names.into_iter().collect::<Vec<_>>().try_into().unwrap(),
        None if names.iter().all(|name| name == "x" || name == "y") => ["x".into(), "y".into()],
        None => {
            return Err(invalid(
                "a system requires two variables declared by occurrence or with \\mid",
            ))
        }
    };
    let mut coefficients = Vec::new();
    for (left, right) in rows {
        let terms = evaluate(
            &Expr::Subtract(Box::new(left), Box::new(right)),
            &names,
            &Bindings::new(),
        )?;
        if terms.keys().any(|e| e[0] + e[1] > 1) {
            return Err(invalid("system equations must be linear"));
        }
        let values = [
            terms.get(&[1, 0]).cloned().unwrap_or_default(),
            terms.get(&[0, 1]).cloned().unwrap_or_default(),
            -terms.get(&[0, 0]).cloned().unwrap_or_default(),
        ];
        coefficients.extend(integers(&values, 10_000)?.0);
    }
    let [a, b, c, d, e, f]: [i64; 6] = coefficients.try_into().unwrap();
    let trace = execute(format!(
        "JuniorHigh::JSolveSystem({a}, {b}, {c}, {d}, {e}, {f})"
    ))?;
    let determinant = a * e - b * d;
    let (status, values) = if determinant != 0 {
        let x = fraction(&trace["x"])?;
        let y = fraction(&trace["y"])?;
        if &x * BigInt::from(a) + &y * BigInt::from(b) != Q::from_integer(c.into())
            || &x * BigInt::from(d) + &y * BigInt::from(e) != Q::from_integer(f.into())
        {
            return Err(bad());
        }
        (
            SystemStatus::Solved,
            Some([ExactRational::from(&x), ExactRational::from(&y)]),
        )
    } else if (a == 0 && b == 0 && c != 0)
        || (d == 0 && e == 0 && f != 0)
        || a * f != c * d
        || b * f != c * e
    {
        (SystemStatus::Contradiction, None)
    } else {
        (SystemStatus::InfiniteSolutions, None)
    };
    if trace["status"] != json!(status) {
        return Err(bad());
    }
    Ok((
        AlgebraAnswer::LinearSystem {
            variables: names,
            status,
            values,
        },
        json!({"coefficients":[[a,b,c],[d,e,f]],"evaluation":trace}),
    ))
}
