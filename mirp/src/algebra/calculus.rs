use super::{
    evaluate, execute, invalid, name, pair, parse, parse_bindings, polynomial, polynomial_request,
    syntax, verify_polynomial, AlgebraAnswer, AlgebraResult, Bindings, ExactRational, Q,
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

fn calculate_with_bindings(operator: &str, tail: &str) -> Result<AlgebraResult, String> {
    let (tail, bindings) = match tail.split_once(r"\mid") {
        Some((math, bindings)) => (math.trim(), parse_bindings(bindings)?),
        None => (tail.trim(), Bindings::new()),
    };
    let (answer, trace) = match operator {
        r"\sum" => sum(tail, &bindings)?,
        r"\frac{d}" => derivative(tail, &bindings)?,
        _ => integral(tail, &bindings)?,
    };
    let verification = match &answer {
        AlgebraAnswer::ScientificDerivative { .. } => {
            json!({"status":"EXACT","method":"symbolic differentiation rules"})
        }
        AlgebraAnswer::ScientificIntegral { .. } => {
            json!({"status":"EXACT","method":"symbolic integration rules"})
        }
        _ => json!({"status":"VERIFIED","method":"independent exact arithmetic"}),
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
    let terms = evaluate(&parse(text)?, &[], bindings)?;
    Ok(terms.get(&[0, 0]).cloned().unwrap_or_default())
}

fn integer_bound(text: &str, bindings: &Bindings) -> Result<i64, String> {
    let n = constant(text, bindings)?;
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

fn sum(input: &str, bindings: &Bindings) -> Result<(AlgebraAnswer, Value), String> {
    let (lower, after_lower) = bound(input, '_')?;
    let (var, lower) = pair(lower, "=")?;
    let variable = binder(var, bindings)?;
    let (upper, input) = bound(after_lower, '^')?;
    let lower = integer_bound(lower, bindings)?;
    let upper = integer_bound(upper, bindings)?;
    if upper - lower >= 4096 {
        return Err("RESOURCE_LIMIT: sum has more than 4096 terms".into());
    }
    let expression = parse(body(input)?)?;
    let (coefficients, polynomial) = polynomial(&expression, &[variable.clone()], bindings)?;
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
    Ok((
        AlgebraAnswer::CalculusValue {
            value: ExactRational::from(&value),
        },
        json!({"operation":"SUM","variable":variable,"lower":lower,"upper":upper,"polynomial":polynomial}),
    ))
}

fn derivative(input: &str, bindings: &Bindings) -> Result<(AlgebraAnswer, Value), String> {
    let (denominator, input) = group(input)?;
    let variable = binder(differential(denominator)?, bindings)?;
    let input = body(input)?;
    if super::scientific::uses_scientific_in_scope(input, &variable, bindings)
        || input.contains(r"\sqrt")
    {
        return super::scientific::differentiate(input, variable, bindings);
    }
    let expression = match parse(input) {
        Err(_) if input.contains('^') => {
            return super::scientific::differentiate(input, variable, bindings);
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

fn integral(input: &str, bindings: &Bindings) -> Result<(AlgebraAnswer, Value), String> {
    let (limits, input) = if input.trim_start().starts_with('_') {
        let (lower, tail) = bound(input, '_')?;
        let (upper, tail) = bound(tail, '^')?;
        (Some((lower, upper)), tail)
    } else {
        (None, input)
    };
    let (input, suffix) = input
        .rsplit_once(r"\,")
        .ok_or_else(|| syntax(r"expected differential such as \,dx"))?;
    let variable = binder(differential(suffix)?, bindings)?;
    let input = body(input)?;
    if super::scientific::uses_scientific_in_scope(input, &variable, bindings)
        || limits.is_some_and(|(a, b)| {
            [a, b]
                .into_iter()
                .any(|limit| super::scientific::uses_scientific_in_scope(limit, "", bindings))
        })
    {
        return super::scientific::integrate(input, variable, bindings, limits);
    }
    let expression = match parse(input) {
        Err(_) if input.contains('^') => {
            return super::scientific::integrate(input, variable, bindings, limits);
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
