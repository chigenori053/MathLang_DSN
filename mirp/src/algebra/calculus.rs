use super::scientific::{self, Expr as Scientific};
use super::{
    evaluate, execute, invalid, name, pair, parse, parse_bindings, polynomial, polynomial_request,
    syntax, variables, verify_polynomial, AlgebraAnswer, AlgebraResult, Bindings, ExactRational,
    Expr, Q,
};
use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};
use serde_json::{json, Value};

pub(super) fn calculate(source: &str) -> Option<Result<AlgebraResult, String>> {
    let (operator, tail) = [r"\sum", r"\frac{d}", r"\int"]
        .into_iter()
        .find_map(|operator| source.strip_prefix(operator).map(|tail| (operator, tail)))?;
    Some(calculate_with_bindings(operator, tail))
}

fn with_bindings(input: &str) -> Result<(&str, Bindings), String> {
    match input.split_once(r"\mid") {
        Some((math, bindings)) => Ok((math.trim(), parse_bindings(bindings)?)),
        None => Ok((input.trim(), Bindings::new())),
    }
}

fn calculate_with_bindings(operator: &str, tail: &str) -> Result<AlgebraResult, String> {
    let (answer, trace) = if operator == r"\sum" {
        sum(FiniteSumInput::parse_tail(tail)?)?
    } else {
        let input = CalculusInput::parse_tail(operator, tail)?;
        let (answer, mut trace) = match input.kind {
            CalculusKind::Derivative => derivative(&input)?,
            CalculusKind::Integral { .. } => integral(&input)?,
        };
        if let Some(expected) = input.expected_expression()? {
            let equal = match input.kind {
                CalculusKind::Derivative => derivative_value(&answer)?
                    .filter(|value| *value == expected)
                    .map(|_| true),
                CalculusKind::Integral { .. } => match &answer {
                    AlgebraAnswer::ScientificIntegral { result } => {
                        let definite = result.definite.as_ref().ok_or_else(super::bad)?;
                        scientific::exact_equality(&definite.value, &expected)?
                    }
                    AlgebraAnswer::CalculusValue { value } => {
                        scientific::exact_equality(&rational_expression(value)?, &expected)?
                    }
                    _ => return Err(super::bad()),
                },
            };
            trace["relation_holds"] = json!(equal);
        }
        (answer, trace)
    };
    let verification = if trace.get("relation_holds").is_some_and(Value::is_null) {
        json!({"status":"UNKNOWN","method":"exact comparison could not establish the claim"})
    } else {
        match &answer {
            AlgebraAnswer::ScientificDerivative { .. } => {
                json!({"status":"EXACT","method":"symbolic differentiation rules"})
            }
            AlgebraAnswer::ScientificIntegral { .. } => {
                json!({"status":"EXACT","method":"symbolic integration rules"})
            }
            _ => json!({"status":"VERIFIED","method":"independent exact arithmetic"}),
        }
    };
    Ok(AlgebraResult {
        answer,
        verification,
        trace,
    })
}

fn group(input: &str) -> Result<(&str, &str), String> {
    let input = input.trim_start();
    let inner = input
        .strip_prefix('{')
        .ok_or_else(|| syntax("expected '{'"))?;
    let mut depth = 1;
    for (index, ch) in inner.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((&inner[..index], inner[index + 1..].trim_start()));
                }
            }
            _ => {}
        }
    }
    Err(syntax("unclosed group"))
}

fn bound(input: &str, marker: char) -> Result<(&str, &str), String> {
    let input = input
        .trim_start()
        .strip_prefix(marker)
        .ok_or_else(|| syntax(format!("expected '{marker}' bound")))?
        .trim_start();
    if input.starts_with('{') {
        group(input)
    } else {
        let end = input.bytes().take_while(u8::is_ascii_digit).count();
        if end == 0 {
            return Err(syntax("expected a numeral or braced bound"));
        }
        Ok(input.split_at(end))
    }
}

fn body(input: &str) -> Result<&str, String> {
    let input = input.trim();
    if input.starts_with('{') {
        let (inner, remaining) = group(input)?;
        if !remaining.is_empty() {
            return Err(syntax("unexpected tokens after braced body"));
        }
        Ok(inner)
    } else {
        Ok(input)
    }
}

fn binder(variable: &str, bindings: &Bindings) -> Result<String, String> {
    let variable = name(variable)?;
    if bindings.contains_key(&variable) {
        return Err(invalid(
            "bound variable cannot also have an outer assignment",
        ));
    }
    Ok(variable)
}

fn constant(text: &str, bindings: &Bindings) -> Result<Q, String> {
    constant_expr(&parse(text)?, bindings)
}

fn constant_expr(expr: &Expr, bindings: &Bindings) -> Result<Q, String> {
    let terms = evaluate(expr, &[], bindings)?;
    Ok(terms.get(&[0, 0]).cloned().unwrap_or_default())
}

fn integer_bound(expr: &Expr, bindings: &Bindings) -> Result<i64, String> {
    let n = constant_expr(expr, bindings)?;
    n.is_integer()
        .then(|| n.to_integer().to_i64())
        .flatten()
        .ok_or_else(|| invalid("sum bounds must be exact integers"))
}

fn value_at(coefficients: &[Q; 6], argument: &Q) -> Q {
    coefficients
        .iter()
        .rev()
        .fold(Q::zero(), |value, c| value * argument + c)
}

// For every integer n, these moments have P_k(0)=0 and P_k(n+1)-P_k(n)=n^k.
fn moments(n: i64) -> [BigInt; 6] {
    let n = BigInt::from(n);
    let mut moments: [BigInt; 6] = std::array::from_fn(|_| BigInt::zero());
    for k in 0..6 {
        let mut term = n.pow(k as u32 + 1);
        let mut binomial = 1;
        for (j, previous) in moments[..k].iter().enumerate() {
            term -= previous * binomial;
            binomial = binomial * (k + 1 - j) / (j + 1);
        }
        moments[k] = term / (k + 1);
    }
    moments
}

/// The parsed finite-sum notation shared by exact calculation and formal input.
pub struct FiniteSumInput {
    pub variable: String,
    pub lower: Expr,
    pub upper: Expr,
    pub body: Expr,
    pub expected: Option<Expr>,
    bindings: Bindings,
}

impl FiniteSumInput {
    pub fn parse(source: &str) -> Result<Self, String> {
        let tail = source
            .trim()
            .strip_prefix(r"\sum")
            .ok_or_else(|| syntax("expected a finite sum"))?;
        Self::parse_tail(tail)
    }

    fn parse_tail(tail: &str) -> Result<Self, String> {
        let (tail, bindings) = with_bindings(tail)?;
        // Also accept a literal escaped underscore in Markdown's sum notation.
        let tail = if tail.starts_with(r"\_") {
            &tail[1..]
        } else {
            tail
        };
        let (lower, after_lower) = bound(tail, '_')?;
        let (var, lower) = pair(lower, "=")?;
        let variable = binder(var, &bindings)?;
        let (upper, input) = bound(after_lower, '^')?;
        let (input, expected) = input
            .split_once('=')
            .map_or((input, None), |(body, rhs)| (body, Some(rhs)));
        Ok(Self {
            variable,
            lower: parse(lower)?,
            upper: parse(upper)?,
            body: parse(body(input)?)?,
            expected: expected.map(parse).transpose()?,
            bindings,
        })
    }

    pub fn closed_rational(&self, expression: &Expr) -> Result<Option<ExactRational>, String> {
        if variables(expression)
            .iter()
            .all(|name| self.bindings.contains_key(name))
        {
            return constant_expr(expression, &self.bindings)
                .map(|value| Some(ExactRational::from(&value)));
        }
        Ok(None)
    }

    pub fn binding(&self, name: &str) -> Option<ExactRational> {
        self.bindings.get(name).map(ExactRational::from)
    }

    /// A bound with free variables is interpreted in the surrounding formal context instead.
    pub fn closed_bound(&self, bound: &Expr) -> Result<Option<i64>, String> {
        if variables(bound)
            .iter()
            .all(|name| self.bindings.contains_key(name))
        {
            return integer_bound(bound, &self.bindings).map(Some);
        }
        Ok(None)
    }
}

fn sum(input: FiniteSumInput) -> Result<(AlgebraAnswer, Value), String> {
    let lower = integer_bound(&input.lower, &input.bindings)?;
    let upper = integer_bound(&input.upper, &input.bindings)?;
    if upper - lower >= 4096 {
        return Err("RESOURCE_LIMIT: sum has more than 4096 terms".into());
    }
    let (coefficients, polynomial) = polynomial(
        &input.body,
        std::slice::from_ref(&input.variable),
        &input.bindings,
    )?;
    let value: Q = (lower..=upper)
        .map(|n| value_at(&coefficients, &Q::from_integer(n.into())))
        .sum();
    let checked = if lower <= upper {
        let before = moments(lower);
        let after = moments(upper + 1);
        coefficients
            .iter()
            .zip(before.into_iter().zip(after))
            .map(|(coefficient, (a, b))| coefficient * (b - a))
            .sum()
    } else {
        Q::zero()
    };
    if value != checked {
        return Err(super::bad());
    }
    let mut trace = json!({"operation":"SUM","variable":input.variable,"lower":lower,"upper":upper,"polynomial":polynomial});
    if let Some(rhs) = &input.expected {
        trace["relation_holds"] = json!(value == constant_expr(rhs, &input.bindings)?);
    }
    Ok((
        AlgebraAnswer::CalculusValue {
            value: ExactRational::from(&value),
        },
        trace,
    ))
}

#[derive(Clone, Copy)]
enum CalculusKind<'a> {
    Derivative,
    Integral { limits: Option<[&'a str; 2]> },
}

/// Calculus binders, endpoints and comparisons as read by the calculation engine.
pub struct CalculusInput<'a> {
    pub variable: String,
    kind: CalculusKind<'a>,
    body: &'a str,
    expected: Option<&'a str>,
    bindings: Bindings,
}

impl<'a> CalculusInput<'a> {
    pub fn parse(source: &'a str) -> Result<Self, String> {
        let source = source.trim();
        let (operator, tail) = [r"\frac{d}", r"\int"]
            .into_iter()
            .find_map(|operator| source.strip_prefix(operator).map(|tail| (operator, tail)))
            .ok_or_else(|| syntax("expected differentiation or integration"))?;
        Self::parse_tail(operator, tail)
    }

    fn parse_tail(operator: &str, tail: &'a str) -> Result<Self, String> {
        let (tail, bindings) = with_bindings(tail)?;
        let (left, expected) = tail
            .split_once('=')
            .map_or((tail, None), |(a, b)| (a, Some(b)));
        let (kind, variable, input) = if operator == r"\frac{d}" {
            let (denominator, input) = group(left)?;
            (CalculusKind::Derivative, differential(denominator)?, input)
        } else {
            let (limits, input) = if left.trim_start().starts_with('_') {
                let (lower, tail) = bound(left, '_')?;
                let (upper, tail) = bound(tail, '^')?;
                (Some([lower, upper]), tail)
            } else {
                (None, left)
            };
            if limits.is_none() && expected.is_some() {
                return Err(syntax("integral equality requires two endpoints"));
            }
            let (input, suffix) = input
                .rsplit_once(r"\,")
                .ok_or_else(|| syntax(r"expected differential such as \,dx"))?;
            (
                CalculusKind::Integral { limits },
                differential(suffix)?,
                input,
            )
        };
        Ok(Self {
            kind,
            variable: binder(variable, &bindings)?,
            body: body(input)?,
            expected,
            bindings,
        })
    }

    pub fn is_derivative(&self) -> bool {
        matches!(self.kind, CalculusKind::Derivative)
    }

    pub fn is_antiderivative(&self) -> bool {
        matches!(self.kind, CalculusKind::Integral { limits: None })
    }

    pub fn expression(&self) -> Result<Scientific, String> {
        scientific::parse_with_bindings(self.body, Some(&self.variable), Some(&self.bindings))
    }

    pub fn endpoints(&self) -> Result<Option<[Scientific; 2]>, String> {
        let CalculusKind::Integral {
            limits: Some([a, b]),
        } = self.kind
        else {
            return Ok(None);
        };
        let parse = |source| scientific::parse_with_bindings(source, None, Some(&self.bindings));
        Ok(Some([parse(a)?, parse(b)?]))
    }

    pub fn expected_expression(&self) -> Result<Option<Scientific>, String> {
        self.expected
            .map(|source| {
                let bound = self.is_derivative().then_some(self.variable.as_str());
                scientific::parse_with_bindings(source, bound, Some(&self.bindings))
            })
            .transpose()
    }
}

fn rational_expression(value: &ExactRational) -> Result<Scientific, String> {
    let to_int = |text: &str| {
        text.parse::<i64>()
            .map(Scientific::Integer)
            .map_err(|_| invalid("calculus result exceeds the scientific literal range"))
    };
    let n = to_int(&value.numerator)?;
    Ok(if value.denominator == "1" {
        n
    } else {
        Scientific::Div(Box::new(n), Box::new(to_int(&value.denominator)?))
    })
}

fn polynomial_expression(
    name: &str,
    coefficients: &[ExactRational; 6],
) -> Result<Scientific, String> {
    use Scientific::*;
    let mut sum = None;
    for (power, coefficient) in coefficients.iter().enumerate().rev() {
        if coefficient.numerator == "0" {
            continue;
        }
        let factor = rational_expression(coefficient)?;
        let term = if power == 0 {
            factor
        } else {
            let base = Variable(name.to_owned());
            let monomial = if power == 1 {
                base
            } else {
                Pow(Box::new(base), Box::new(Integer(power as i64)))
            };
            if factor == Integer(1) {
                monomial
            } else {
                Mul(Box::new(factor), Box::new(monomial))
            }
        };
        sum = Some(match sum {
            None => term,
            Some(sum) => Add(Box::new(sum), Box::new(term)),
        });
    }
    Ok(sum.unwrap_or(Integer(0)))
}

pub fn derivative_value(answer: &AlgebraAnswer) -> Result<Option<Scientific>, String> {
    Ok(match answer {
        AlgebraAnswer::ScientificDerivative { result } => Some(result.derivative.clone()),
        AlgebraAnswer::Polynomial {
            variable: Some(name),
            coefficients,
        } => Some(polynomial_expression(name, coefficients)?),
        _ => None,
    })
}

pub fn polynomial_antiderivative_value(
    answer: &AlgebraAnswer,
) -> Result<Option<Scientific>, String> {
    match answer {
        AlgebraAnswer::Antiderivative {
            variable,
            coefficients,
        } => polynomial_expression(variable, coefficients).map(Some),
        _ => Ok(None),
    }
}

fn derivative(request: &CalculusInput<'_>) -> Result<(AlgebraAnswer, Value), String> {
    let (input, variable, bindings) = (request.body, request.variable.clone(), &request.bindings);
    if super::scientific::uses_scientific_in_scope(input, &variable, bindings)
        || input.contains(r"\sqrt")
    {
        return scientific::differentiate(request.expression()?, variable);
    }
    let expression = match parse(input) {
        Err(_) if input.contains('^') => {
            return scientific::differentiate(request.expression()?, variable);
        }
        result => result?,
    };
    let (coefficients, source) = polynomial_request(&expression, &[variable.clone()], bindings)?;
    let expected = std::array::from_fn(|i| {
        if i == 5 {
            Q::zero()
        } else {
            &coefficients[i + 1] * BigInt::from(i + 1)
        }
    });
    let trace = execute(format!("Polynomial::PolyDifferentiate({source})"))?;
    verify_polynomial(&trace, &expected)?;
    Ok((
        AlgebraAnswer::Polynomial {
            variable: Some(variable.clone()),
            coefficients: expected.each_ref().map(ExactRational::from),
        },
        json!({"operation":"DIFFERENTIATE","variable":variable,"polynomial":trace}),
    ))
}

fn differential(text: &str) -> Result<&str, String> {
    text.trim()
        .strip_prefix('d')
        .ok_or_else(|| syntax("expected differential d followed by a variable"))
}

fn integral(request: &CalculusInput<'_>) -> Result<(AlgebraAnswer, Value), String> {
    let (input, variable, bindings) = (request.body, request.variable.clone(), &request.bindings);
    let CalculusKind::Integral { limits } = request.kind else {
        unreachable!("integral dispatch")
    };
    let limits = limits.map(|[a, b]| (a, b));
    if super::scientific::uses_scientific_in_scope(input, &variable, bindings)
        || limits.is_some_and(|(a, b)| {
            [a, b]
                .into_iter()
                .any(|limit| super::scientific::uses_scientific_in_scope(limit, "", bindings))
        })
    {
        return scientific::integrate(request.expression()?, variable, request.endpoints()?);
    }
    let expression = match parse(input) {
        Err(_) if input.contains('^') => {
            return scientific::integrate(request.expression()?, variable, request.endpoints()?);
        }
        result => result?,
    };
    let limits = limits
        .map(|(a, b)| Ok::<_, String>((constant(a, bindings)?, constant(b, bindings)?)))
        .transpose()?;
    let (coefficients, source) = polynomial_request(&expression, &[variable.clone()], bindings)?;
    if !coefficients[5].is_zero() {
        return Err(invalid("integration accepts degree at most four"));
    }
    let expected: [Q; 6] = std::array::from_fn(|i| {
        if i == 0 {
            Q::zero()
        } else {
            &coefficients[i - 1] / BigInt::from(i)
        }
    });
    let trace = execute(format!("Polynomial::PolyIntegrate({source})"))?;
    verify_polynomial(&trace, &expected)?;
    if let Some((lower, upper)) = limits {
        let value = value_at(&expected, &upper) - value_at(&expected, &lower);
        let checked: Q = coefficients
            .into_iter()
            .enumerate()
            .map(|(i, q)| {
                let power = i as i32 + 1;
                q * (upper.pow(power) - lower.pow(power)) / BigInt::from(power)
            })
            .sum();
        if value != checked {
            return Err(super::bad());
        }
        Ok((
            AlgebraAnswer::CalculusValue {
                value: ExactRational::from(&value),
            },
            json!({"operation":"DEFINITE_INTEGRAL","variable":variable,"lower":ExactRational::from(&lower),
            "upper":ExactRational::from(&upper),"polynomial":trace}),
        ))
    } else {
        Ok((
            AlgebraAnswer::Antiderivative {
                variable: variable.clone(),
                coefficients: expected.each_ref().map(ExactRational::from),
            },
            json!({"operation":"ANTIDERIVATIVE","variable":variable,"polynomial":trace}),
        ))
    }
}
