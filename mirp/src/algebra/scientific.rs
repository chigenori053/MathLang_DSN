mod derivative;
mod integral;
pub(super) use derivative::differentiate;
pub use derivative::{Derivative, DerivativeRule};
pub(super) use integral::integrate;
pub use integral::{validate_interval_function, Integral, IntegralDetail, IntegralRule};

use super::{call, invalid, name, syntax, AlgebraAnswer, AlgebraResult, Bindings, Q};
use crate::exact::{ExactExpression, ExactOrdering, ExactRational, RadicalTerm};
use num_bigint::BigInt;
use num_traits::{One, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", content = "args", rename_all = "snake_case")]
pub enum Expr {
    Integer(i64),
    Variable(String),
    Pi,
    E,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Sqrt(Box<Expr>),
    Sin(Box<Expr>),
    Cos(Box<Expr>),
    Tan(Box<Expr>),
    Exp(Box<Expr>),
    Ln(Box<Expr>),
    Log(Box<Expr>),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Number {
    pub approximate: f64,
    pub exact: Option<ExactExpression>,
    pub constant: Option<NamedConstant>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum NamedConstant {
    Pi(ExactRational),
    Euler,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Scientific {
    pub expression: Expr,
    pub variable: Option<String>,
    pub name: Option<String>,
    pub argument: Option<Number>,
    pub value: Option<Number>,
    pub claim: Option<Claim>,
}

impl Scientific {
    pub fn exact_symbol(&self) -> Option<&NamedConstant> {
        match (&self.expression, self.value.as_ref()?.constant.as_ref()?) {
            (Expr::Exp(_) | Expr::Ln(_), constant) => Some(constant),
            _ => None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claim {
    pub right: Expr,
    pub equal: Option<bool>,
}

fn builtin(word: &str) -> bool {
    matches!(word, "sin" | "cos" | "tan" | "exp" | "ln" | "log")
}

pub fn uses_scientific(source: &str) -> bool {
    uses_scientific_unless_bound(source, |word| explicit_variable(source, word))
}

pub fn uses_scientific_in_variables(source: &str, variables: &[&str]) -> bool {
    uses_scientific_unless_bound(source, |word| variables.contains(&word))
}

pub(super) fn uses_scientific_in_scope(source: &str, variable: &str, bindings: &Bindings) -> bool {
    uses_scientific_unless_bound(source, |word| {
        word == variable || bindings.contains_key(word)
    })
}

fn uses_scientific_unless_bound(source: &str, bound: impl Fn(&str) -> bool) -> bool {
    let mut remaining = source;
    while !remaining.is_empty() {
        let n = remaining
            .find(|c: char| c == '\\' || c == 'π' || c == 'ℯ' || c.is_ascii_alphabetic())
            .unwrap_or(remaining.len());
        remaining = &remaining[n..];
        if remaining.starts_with(['π', 'ℯ'])
            || [
                r"\pi",
                r"\mathrm{e}",
                r"\sin",
                r"\cos",
                r"\tan",
                r"\exp",
                r"\ln",
                r"\log",
            ]
            .into_iter()
            .any(|token| {
                remaining
                    .strip_prefix(token)
                    .is_some_and(|tail| !tail.starts_with(|c: char| c.is_ascii_alphabetic()))
            })
        {
            return true;
        }
        if remaining.is_empty() {
            break;
        }
        if remaining.starts_with('\\') {
            remaining = &remaining[1..];
        }
        if remaining.is_empty() {
            break;
        }
        let len = remaining
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
            .count();
        if len == 0 {
            remaining = &remaining[remaining.chars().next().unwrap().len_utf8()..];
            continue;
        }
        let (word, tail) = remaining.split_at(len);
        if builtin(word) && tail.trim_start().starts_with(['(', '{', '²']) {
            return true;
        }
        if matches!(word, "e" | "pi") && !bound(word) {
            return true;
        }
        remaining = tail;
    }
    false
}

fn explicit_variable(source: &str, symbol: &str) -> bool {
    source.split_once(r"\mid").is_some_and(|(_, assignments)| {
        assignments.split(',').any(|assignment| {
            assignment
                .split_once('=')
                .is_some_and(|(left, _)| left.trim() == symbol)
        })
    }) || source
        .split_once('=')
        .is_some_and(|(signature, _)| call(signature).is_ok_and(|(_, arg)| arg.trim() == symbol))
}

fn lex(input: &str) -> Result<Vec<&str>, String> {
    let mut source = input.trim();
    let mut tokens = Vec::new();
    while !source.is_empty() {
        if tokens.len() == 128 {
            return Err(invalid("scientific expression exceeds 128 tokens"));
        }
        let first = source.chars().next().unwrap();
        let size = match first {
            '\\' => {
                if source.starts_with(r"\mathrm{e}") {
                    r"\mathrm{e}".len()
                } else {
                    1 + source[1..]
                        .bytes()
                        .take_while(u8::is_ascii_alphabetic)
                        .count()
                }
            }
            '0'..='9' => source.bytes().take_while(u8::is_ascii_digit).count(),
            'a'..='z' | 'A'..='Z' => source
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count(),
            _ => first.len_utf8(),
        };
        let (token, tail) = source.split_at(size);
        tokens.push(token);
        source = tail.trim_start();
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: &'a [&'a str],
    bound: &'a [&'a str],
    bindings: Option<&'a Bindings>,
}
impl Parser<'_> {
    fn peek(&self) -> &str {
        self.tokens.first().copied().unwrap_or("")
    }
    fn take(&mut self) -> Option<&str> {
        let (token, rest) = self.tokens.split_first()?;
        self.tokens = rest;
        Some(*token)
    }
    fn group(&mut self) -> Result<Expr, String> {
        let close = match self.take() {
            Some("(") => ")",
            Some("{") => "}",
            _ => return Err(syntax("expected parenthesized or braced expression")),
        };
        let inner = self.expression(0)?;
        if self.take() != Some(close) {
            return Err(syntax("unclosed scientific expression group"));
        }
        Ok(inner)
    }
    fn trig(&mut self, function: fn(Box<Expr>) -> Expr) -> Result<Expr, String> {
        if self.peek() != "²" {
            return Ok(function(Box::new(self.group()?)));
        }
        self.take();
        // In sin²x the exponent belongs to sin(x), ahead of following multiplication.
        let value = function(Box::new(self.expression(5)?));
        Ok(Expr::Pow(Box::new(value), Box::new(Expr::Integer(2))))
    }

    fn expression(&mut self, min: u8) -> Result<Expr, String> {
        let mut value = match self.peek() {
            "(" | "{" => self.group()?,
            "+" | "-" => {
                let negative = self.take() == Some("-");
                let item = self.expression(3)?;
                if negative {
                    Expr::Neg(Box::new(item))
                } else {
                    item
                }
            }
            _ => {
                let token = *self
                    .tokens
                    .first()
                    .ok_or_else(|| syntax("expected expression"))?;
                self.take();
                match token {
                    r"\frac" => Expr::Div(Box::new(self.group()?), Box::new(self.group()?)),
                    r"\sqrt" => Expr::Sqrt(Box::new(self.group()?)),
                    "sin" | r"\sin" => self.trig(Expr::Sin)?,
                    "cos" | r"\cos" => self.trig(Expr::Cos)?,
                    "tan" | r"\tan" => self.trig(Expr::Tan)?,
                    "exp" | r"\exp" => Expr::Exp(Box::new(self.group()?)),
                    "ln" | r"\ln" => Expr::Ln(Box::new(self.group()?)),
                    "log" | r"\log" => Expr::Log(Box::new(self.group()?)),
                    token if self.bound.contains(&token) => Expr::Variable(token.into()),
                    token
                        if self
                            .bindings
                            .is_some_and(|bindings| bindings.contains_key(token)) =>
                    {
                        let value = &self.bindings.unwrap()[token];
                        let integer = |value: &BigInt| {
                            value
                                .to_i64()
                                .map(Expr::Integer)
                                .ok_or_else(|| invalid("binding exceeds i64"))
                        };
                        let numerator = integer(value.numer())?;
                        if value.is_integer() {
                            numerator
                        } else {
                            Expr::Div(Box::new(numerator), Box::new(integer(value.denom())?))
                        }
                    }
                    r"\pi" | "π" | "pi" => Expr::Pi,
                    r"\mathrm{e}" | "ℯ" | "e" => Expr::E,
                    token if token.starts_with(|c: char| c.is_ascii_digit()) => Expr::Integer(
                        token
                            .parse()
                            .map_err(|_| invalid("integer literal exceeds i64"))?,
                    ),
                    token if token.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                        Expr::Variable(name(token)?)
                    }
                    _ => return Err(syntax(format!("unsupported scientific token {token}"))),
                }
            }
        };
        loop {
            if self.peek() == "²" && min <= 4 {
                self.take();
                value = Expr::Pow(Box::new(value), Box::new(Expr::Integer(2)));
                continue;
            }
            type Build = fn(Box<Expr>, Box<Expr>) -> Expr;
            let (priority, right, op, implicit): (u8, u8, Build, bool) = match self.peek() {
                "+" => (1, 2, Expr::Add, false),
                "-" => (1, 2, Expr::Sub, false),
                "*" | r"\cdot" => (2, 3, Expr::Mul, false),
                "/" => (2, 3, Expr::Div, false),
                "^" => (4, 4, Expr::Pow, false),
                t if t.starts_with(|c: char| {
                    c.is_ascii_alphabetic() || matches!(c, '(' | 'π' | 'ℯ' | '\\')
                }) =>
                {
                    (2, 3, Expr::Mul, true)
                }
                _ => break,
            };
            if priority < min {
                break;
            }
            if !implicit {
                self.take();
            }
            value = op(Box::new(value), Box::new(self.expression(right)?));
        }
        Ok(value)
    }
}

fn parse_expr(text: &str, bound: Option<&str>) -> Result<Expr, String> {
    parse_with_bindings(text, bound, None)
}

pub(super) fn parse_with_bindings(
    text: &str,
    bound: Option<&str>,
    bindings: Option<&Bindings>,
) -> Result<Expr, String> {
    parse_scoped(text, bound.as_slice(), bindings)
}

pub fn parse_with_variables(text: &str, variables: &[&str]) -> Result<Expr, String> {
    parse_scoped(text, variables, None)
}

fn parse_scoped(text: &str, bound: &[&str], bindings: Option<&Bindings>) -> Result<Expr, String> {
    let tokens = lex(text)?;
    let mut parser = Parser {
        tokens: &tokens,
        bound,
        bindings,
    };
    let expr = parser.expression(0)?;
    if parser.tokens.is_empty() {
        Ok(expr)
    } else {
        Err(syntax("trailing scientific expression tokens"))
    }
}

impl Expr {
    fn variables(&self, names: &mut BTreeSet<String>) {
        use Expr::*;
        match self {
            Variable(n) => {
                names.insert(n.clone());
            }
            Neg(a) | Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log(a) | Sqrt(a) => {
                a.variables(names)
            }
            Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Pow(a, b) => {
                a.variables(names);
                b.variables(names);
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
enum Exact {
    Algebraic(ExactExpression),
    Pi(Q),
    Exponential(Q),
}

fn term(q: Q, radicand: i64) -> ExactExpression {
    ExactExpression {
        terms: vec![RadicalTerm {
            coefficient: ExactRational::from(&q),
            radicand,
        }],
    }
}
fn rational(n: i64, d: i64) -> Exact {
    Exact::Algebraic(term(Q::new(n.into(), d.into()), 1))
}
fn q(e: &Exact) -> Option<Q> {
    let Exact::Algebraic(value) = e else {
        return None;
    };
    match value.terms.as_slice() {
        [] => Some(Q::zero()),
        [t] if t.radicand == 1 => t.coefficient.canonical().ok(),
        _ => None,
    }
}

fn normalized(value: ExactExpression) -> Result<Exact, String> {
    Ok(Exact::Algebraic(value.exact_normal_form()?))
}

fn scale(mut value: ExactExpression, scalar: &Q) -> Result<ExactExpression, String> {
    for t in &mut value.terms {
        t.coefficient = ExactRational::from(&(t.coefficient.canonical()? * scalar));
    }
    Ok(value)
}

fn sine(mut angle: Q) -> Option<ExactExpression> {
    let period = angle.denom() * BigInt::from(2);
    let reduced = (angle.numer() % &period + &period) % &period;
    angle = Q::new(reduced, angle.denom().clone());
    let sign = if angle >= Q::one() {
        angle -= Q::one();
        -1
    } else {
        1
    };
    if angle > Q::new(1.into(), 2.into()) {
        angle = Q::one() - angle;
    }
    let (n, d, radicand) = match (angle.numer().to_i64()?, angle.denom().to_i64()?) {
        (0, 1) => (0, 1, 1),
        (1, 6) => (1, 2, 1),
        (1, 4) => (1, 2, 2),
        (1, 3) => (1, 2, 3),
        (1, 2) => (1, 1, 1),
        _ => return None,
    };
    Some(term(Q::new(BigInt::from(sign * n), d.into()), radicand))
}

fn divide(mut a: ExactExpression, b: ExactExpression) -> Result<Option<Exact>, String> {
    let [t] = b.terms.as_slice() else {
        return Ok(None);
    };
    let coefficient = t.coefficient.canonical()?;
    if coefficient.is_zero() {
        return Err(invalid("division by zero"));
    }
    if t.radicand != 1 {
        a = a.multiply_terms(&term(Q::one(), t.radicand))?;
    }
    Ok(Some(normalized(scale(
        a,
        &(coefficient * BigInt::from(t.radicand)).recip(),
    )?)?))
}

fn log10_power(value: &BigInt) -> Option<i64> {
    let decimal = value.to_string();
    let zeros = decimal.strip_prefix('1')?;
    zeros
        .bytes()
        .all(|digit| digit == b'0')
        .then_some(zeros.len() as i64)
}

fn decimal_exponent(value: &Exact) -> Option<i64> {
    let value = q(value)?;
    Some(log10_power(value.numer())? - log10_power(value.denom())?)
}

fn positive_log_input(value: &Exact) -> Result<(), String> {
    let positive = match value {
        Exact::Exponential(_) => true,
        Exact::Pi(coefficient) => coefficient > &Q::zero(),
        Exact::Algebraic(value) => {
            value.compare_values(&term(Q::zero(), 1))?.ordering == ExactOrdering::Greater
        }
    };
    if positive {
        Ok(())
    } else {
        Err(invalid("logarithm requires a positive argument"))
    }
}

fn exact(expr: &Expr, argument: Option<&Exact>) -> Result<Option<Exact>, String> {
    use Expr::*;
    let value = match expr {
        Integer(n) => rational(*n, 1),
        Variable(_) => return Ok(argument.cloned()),
        Pi => Exact::Pi(Q::one()),
        E => Exact::Exponential(Q::one()),
        Neg(a) => match exact(a, argument)? {
            Some(Exact::Pi(q)) => Exact::Pi(-q),
            Some(Exact::Algebraic(a)) => normalized(scale(a, &-Q::one())?)?,
            _ => return Ok(None),
        },
        Sin(a) | Cos(a) | Tan(a) => {
            let angle = match exact(a, argument)? {
                Some(Exact::Pi(q)) => q,
                Some(a) if q(&a).is_some_and(|q| q.is_zero()) => Q::zero(),
                _ => return Ok(None),
            };
            let cos_angle = &angle + Q::new(1.into(), 2.into());
            if matches!(expr, Tan(_)) {
                if let Some(cosine) = sine(cos_angle) {
                    if cosine.terms[0].coefficient.numerator == "0" {
                        return Err(invalid("tan is undefined at this angle"));
                    }
                    return match sine(angle) {
                        Some(s) => divide(s, cosine),
                        None => Ok(None),
                    };
                }
                return Ok(None);
            }
            let target = if matches!(expr, Cos(_)) {
                cos_angle
            } else {
                angle
            };
            return sine(target).map(|v| normalized(v)).transpose();
        }
        Exp(a) => {
            if let Ln(input) = a.as_ref() {
                let input = exact(input, argument)?;
                if let Some(input) = &input {
                    positive_log_input(input)?;
                }
                return Ok(input);
            }
            let Some(exponent) = exact(a, argument)?.as_ref().and_then(q) else {
                return Ok(None);
            };
            Exact::Exponential(exponent)
        }
        Ln(a) | Log(a) => {
            if let (Ln(_), Exp(input)) = (expr, a.as_ref()) {
                return exact(input, argument);
            }
            if let (Log(_), Pow(base, exponent)) = (expr, a.as_ref()) {
                if let (Some(power), Some(exponent)) = (
                    exact(base, argument)?.as_ref().and_then(decimal_exponent),
                    exact(exponent, argument)?.as_ref().and_then(q),
                ) {
                    return normalized(term(exponent * BigInt::from(power), 1)).map(Some);
                }
            }
            let Some(input) = exact(a, argument)? else {
                return Ok(None);
            };
            positive_log_input(&input)?;
            if let Ln(_) = expr {
                match input {
                    Exact::Exponential(exponent) => normalized(term(exponent, 1))?,
                    _ if q(&input).is_some_and(|value| value.is_one()) => rational(0, 1),
                    _ => return Ok(None),
                }
            } else {
                let Some(power) = decimal_exponent(&input) else {
                    return Ok(None);
                };
                rational(power, 1)
            }
        }
        Sqrt(a) => {
            let Some(n) = exact(a, argument)?.and_then(|v| q(&v)) else {
                return Ok(None);
            };
            if n < Q::zero() {
                return Err(invalid("square root requires a nonnegative value"));
            }
            let Some(r) = (n.numer() * n.denom())
                .to_i64()
                .filter(|r| *r <= 200_000_000)
            else {
                return Ok(None);
            };
            normalized(term(Q::new(BigInt::one(), n.denom().clone()), r))?
        }
        Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Pow(a, b) => {
            let (a, b) = (exact(a, argument)?, exact(b, argument)?);
            if matches!(expr, Div(..)) && b.as_ref().and_then(q).is_some_and(|q| q.is_zero()) {
                return Err(invalid("division by zero"));
            }
            if matches!(expr, Pow(..)) && b.as_ref().and_then(q).is_some_and(|q| q.is_zero()) {
                return Ok(Some(rational(1, 1)));
            }
            let (Some(a), Some(b)) = (a, b) else {
                return Ok(None);
            };
            if matches!(expr, Add(..) | Sub(..)) && q(&b).is_some_and(|q| q.is_zero()) {
                return Ok(Some(a));
            }
            if matches!(expr, Add(..)) && q(&a).is_some_and(|q| q.is_zero()) {
                return Ok(Some(b));
            }
            match (expr, a, b) {
                (Add(..), Exact::Pi(a), Exact::Pi(b)) => Exact::Pi(a + b),
                (Sub(..), Exact::Pi(a), Exact::Pi(b)) => Exact::Pi(a - b),
                (Div(..), Exact::Pi(a), Exact::Pi(b)) if !b.is_zero() => {
                    normalized(term(a / b, 1))?
                }
                (Mul(..), Exact::Pi(p), a) | (Mul(..), a, Exact::Pi(p)) => {
                    let Some(q) = q(&a) else { return Ok(None) };
                    Exact::Pi(p * q)
                }
                (Div(..), Exact::Pi(p), a) => {
                    let Some(q) = q(&a) else { return Ok(None) };
                    Exact::Pi(p / q)
                }
                (Pow(..), Exact::Exponential(base), exponent) => {
                    let Some(exponent) = q(&exponent) else {
                        return Ok(None);
                    };
                    Exact::Exponential(base * exponent)
                }
                (Mul(..), Exact::Exponential(a), Exact::Exponential(b)) => {
                    Exact::Exponential(a + b)
                }
                (Div(..), Exact::Exponential(a), Exact::Exponential(b)) => {
                    Exact::Exponential(a - b)
                }
                (Add(..) | Sub(..), Exact::Algebraic(mut a), Exact::Algebraic(b)) => {
                    a.terms.extend(
                        if matches!(expr, Sub(..)) {
                            scale(b, &-Q::one())?
                        } else {
                            b
                        }
                        .terms,
                    );
                    normalized(a)?
                }
                (Mul(..), Exact::Algebraic(a), Exact::Algebraic(b)) => {
                    normalized(a.multiply_terms(&b)?)?
                }
                (Div(..), Exact::Algebraic(a), Exact::Algebraic(b)) => return divide(a, b),
                (Pow(..), Exact::Algebraic(a), b) => {
                    let Some(n) = q(&b)
                        .filter(|n| n.is_integer())
                        .and_then(|n| n.to_integer().to_i32())
                        .filter(|n| n.unsigned_abs() <= 16)
                    else {
                        return Ok(None);
                    };
                    let mut result = term(Q::one(), 1);
                    for _ in 0..n.unsigned_abs() {
                        let Exact::Algebraic(normal) = normalized(result.multiply_terms(&a)?)?
                        else {
                            unreachable!()
                        };
                        result = normal;
                    }
                    if n < 0 {
                        return divide(term(Q::one(), 1), result);
                    }
                    Exact::Algebraic(result)
                }
                _ => return Ok(None),
            }
        }
    };
    Ok(Some(match &value {
        Exact::Pi(q) if q.is_zero() => rational(0, 1),
        Exact::Exponential(q) if q.is_zero() => rational(1, 1),
        _ => value,
    }))
}

/// Compare a scientific value with zero using only the exact evaluator.
pub fn exact_sign(expr: &Expr) -> Result<Option<ExactOrdering>, String> {
    let ordering = match exact(expr, None)? {
        Some(Exact::Pi(value)) if value < Q::zero() => ExactOrdering::Less,
        Some(Exact::Pi(value)) if value.is_zero() => ExactOrdering::Equal,
        Some(Exact::Pi(_) | Exact::Exponential(_)) => ExactOrdering::Greater,
        Some(Exact::Algebraic(value)) => value.compare_values(&term(Q::zero(), 1))?.ordering,
        None => return Ok(None),
    };
    Ok(Some(ordering))
}

/// For exact rational multiples of pi, poles occur at half-integer multiples.
pub fn cosine_nonzero(expr: &Expr) -> Result<Option<bool>, String> {
    Ok(match exact(expr, None)? {
        Some(Exact::Pi(value)) => Some(value.denom() != &BigInt::from(2)),
        Some(value) if q(&value).is_some_and(|q| q.is_zero()) => Some(true),
        _ => None,
    })
}

fn approximate(expr: &Expr, argument: Option<f64>) -> Result<f64, String> {
    use Expr::*;
    let sub = |a| approximate(a, argument);
    let value = match expr {
        Integer(n) => *n as f64,
        Pi => std::f64::consts::PI,
        E => std::f64::consts::E,
        Variable(_) => argument.ok_or_else(|| invalid("unbound scientific variable"))?,
        Neg(a) => -sub(a)?,
        Add(a, b) => sub(a)? + sub(b)?,
        Sub(a, b) => sub(a)? - sub(b)?,
        Mul(a, b) => sub(a)? * sub(b)?,
        Div(a, b) => sub(a)? / sub(b)?,
        Pow(a, b) => sub(a)?.powf(sub(b)?),
        Sqrt(a) => sub(a)?.sqrt(),
        Sin(a) => sub(a)?.sin(),
        Cos(a) => sub(a)?.cos(),
        Tan(a) => sub(a)?.tan(),
        Exp(a) => sub(a)?.exp(),
        Ln(a) | Log(a) => {
            let input = sub(a)?;
            if input <= 0.0 {
                return Err(invalid("logarithm requires a positive argument"));
            }
            if matches!(expr, Ln(_)) {
                input.ln()
            } else {
                input.log10()
            }
        }
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(invalid(
            "value is undefined or outside the finite real range",
        ))
    }
}

fn number(
    expr: &Expr,
    binding: Option<(&Number, Option<&Exact>)>,
) -> Result<(Number, Option<Exact>), String> {
    let exact = exact(expr, binding.and_then(|(_, e)| e))?;
    let algebraic = if let Some(Exact::Algebraic(a)) = &exact {
        Some(a.clone())
    } else {
        None
    };
    let approximate = if let Some(a) = &algebraic {
        a.terms.iter().try_fold(0.0, |total, term| {
            let coefficient = term
                .coefficient
                .canonical()?
                .to_f64()
                .ok_or_else(|| invalid("value exceeds numerical range"))?;
            Ok::<_, String>(total + coefficient * (term.radicand as f64).sqrt())
        })?
    } else if let Some(Exact::Exponential(exponent)) = &exact {
        exponent
            .to_f64()
            .ok_or_else(|| invalid("exponent exceeds numerical range"))?
            .exp()
    } else if let Some(Exact::Pi(coefficient)) = &exact {
        coefficient
            .to_f64()
            .ok_or_else(|| invalid("coefficient exceeds numerical range"))?
            * std::f64::consts::PI
    } else {
        approximate(expr, binding.map(|(n, _)| n.approximate))?
    };
    if !approximate.is_finite() {
        return Err(invalid("value exceeds numerical range"));
    }
    let constant = match &exact {
        Some(Exact::Pi(q)) => Some(NamedConstant::Pi(ExactRational::from(q))),
        Some(Exact::Exponential(q)) if q.is_one() => Some(NamedConstant::Euler),
        _ => None,
    };
    Ok((
        Number {
            approximate,
            exact: algebraic,
            constant,
        },
        exact,
    ))
}

pub(super) fn calculate(source: &str) -> Result<AlgebraResult, String> {
    let (definition, invocation) = source
        .split_once(';')
        .map_or((source, None), |(a, b)| (a, Some(b)));
    let mut graph_name = None;
    let mut variable = None;
    let mut claim = None;
    let mut argument = None;
    let expression;
    let mut value = None;
    if let Some((left, right)) = definition.split_once('=') {
        if let Some((f, parameter)) = call(left).ok().filter(|(f, _)| !builtin(f)) {
            if let Ok(parameter) = name(parameter) {
                graph_name = Some(f.clone());
                variable = Some(parameter.clone());
                expression = parse_expr(right, Some(&parameter))?;
                if let Some(invocation) = invocation {
                    let (called, text) = call(invocation)?;
                    if called != f {
                        return Err(invalid("function application must use the declared name"));
                    }
                    let (input, binding) = number(&parse_expr(text, None)?, None)?;
                    value = Some(number(&expression, Some((&input, binding.as_ref())))?.0);
                    argument = Some(input);
                }
            } else {
                expression = comparison(left, right, &mut claim, &mut value)?;
            }
        } else {
            expression = comparison(left, right, &mut claim, &mut value)?;
        }
    } else {
        expression = parse_expr(definition, None)?;
    }
    if invocation.is_some() && argument.is_none() {
        return Err(syntax("expected a function definition before ';'"));
    }
    let mut names = BTreeSet::new();
    expression.variables(&mut names);
    if let Some(variable) = &variable {
        if names.iter().any(|n| n != variable) {
            return Err(invalid("unbound variable in function definition"));
        }
    } else if claim.is_none() {
        if names.len() > 1 {
            return Err(invalid(
                "scientific graphs require at most one free variable",
            ));
        }
        variable = names.pop_first();
        if variable.is_none() {
            value = Some(number(&expression, None)?.0);
        }
    }
    let result = Scientific {
        expression,
        variable,
        name: graph_name,
        argument,
        value,
        claim,
    };
    let status = match (&result.claim, &result.value) {
        (Some(Claim { equal: None, .. }), _) => "UNKNOWN",
        (Some(_), _) => "VERIFIED",
        (_, Some(value)) if value.exact.is_some() || result.exact_symbol().is_some() => "VERIFIED",
        (_, Some(_)) => "APPROXIMATE",
        _ => "SYMBOLIC",
    };
    Ok(AlgebraResult {
        answer: AlgebraAnswer::Scientific { result },
        verification: json!({"status":status,"method":"exact arithmetic and elementary function identities, or binary64 evaluation"}),
        trace: json!({"operation":"SCIENTIFIC"}),
    })
}

fn comparison(
    left: &str,
    right: &str,
    claim: &mut Option<Claim>,
    value: &mut Option<Number>,
) -> Result<Expr, String> {
    let expr = parse_expr(left, None)?;
    let right = parse_expr(right, None)?;
    let (left, a) = number(&expr, None)?;
    let equal = equality(a, number(&right, None)?.1)?;
    *value = Some(left);
    *claim = Some(Claim { right, equal });
    Ok(expr)
}

pub(super) fn exact_equality(left: &Expr, right: &Expr) -> Result<Option<bool>, String> {
    equality(exact(left, None)?, exact(right, None)?)
}

fn equality(a: Option<Exact>, b: Option<Exact>) -> Result<Option<bool>, String> {
    Ok(match (a, b) {
        (Some(Exact::Algebraic(a)), Some(Exact::Algebraic(b))) => Some(a.compare_values(&b)?.equal),
        (Some(Exact::Pi(a)), Some(Exact::Pi(b))) => Some(a == b),
        (Some(Exact::Exponential(a)), Some(Exact::Exponential(b))) => Some(a == b),
        _ => None,
    })
}
