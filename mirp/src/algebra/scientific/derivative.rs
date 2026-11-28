use super::{exact, parse_with_bindings, positive_log_input, Expr};
use crate::algebra::{invalid, AlgebraAnswer, Bindings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Serialize, Deserialize)]
pub struct Derivative {
    pub variable: String,
    pub original: Expr,
    pub derivative: Expr,
    pub steps: Vec<DerivativeStep>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DerivativeStep {
    pub original: Expr,
    pub derivative: Expr,
    pub rule: DerivativeRule,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerivativeRule {
    Constant,
    Identity,
    Linear,
    Product,
    Quotient,
    Power,
    Exponential,
    GeneralPower,
    Chain,
}

pub(in crate::algebra) fn differentiate(
    source: &str,
    variable: String,
    bindings: &Bindings,
) -> Result<(AlgebraAnswer, Value), String> {
    let original = parse_with_bindings(source, Some(&variable), Some(bindings))?;
    let mut variables = Default::default();
    original.variables(&mut variables);
    if variables.iter().any(|name| name != &variable) {
        return Err(invalid("unbound variable in derivative"));
    }
    let mut steps = Vec::new();
    let mut budget = 8192;
    charge(&original, 0, &mut budget)?;
    let (derivative, rule) = derive(&original, &mut steps, &mut budget)?;
    if steps.is_empty() {
        steps.push(DerivativeStep {
            original: original.clone(),
            derivative: derivative.clone(),
            rule,
        });
    }
    Ok((
        AlgebraAnswer::ScientificDerivative {
            result: Box::new(Derivative {
                variable: variable.clone(),
                original,
                derivative,
                steps,
            }),
        },
        json!({"operation":"DIFFERENTIATE","variable":variable}),
    ))
}

use Expr::*;
type Binary = fn(Box<Expr>, Box<Expr>) -> Expr;

pub(super) fn binary(op: Binary, a: Expr, b: Expr) -> Expr {
    op(Box::new(a), Box::new(b))
}

pub(super) fn neg(a: Expr) -> Expr {
    match a {
        Integer(n) if n != i64::MIN => Integer(-n),
        Neg(a) => *a,
        a => Neg(Box::new(a)),
    }
}

pub(super) fn add(a: Expr, b: Expr) -> Expr {
    match (a, b) {
        (Integer(0), a) | (a, Integer(0)) => a,
        (a, b) => binary(Add, a, b),
    }
}

pub(super) fn sub(a: Expr, b: Expr) -> Expr {
    match (a, b) {
        (a, Integer(0)) => a,
        (Integer(0), b) => neg(b),
        (Integer(a), Integer(b)) if a.checked_sub(b).is_some() => Integer(a - b),
        (a, b) => binary(Sub, a, b),
    }
}

pub(super) fn mul(a: Expr, b: Expr) -> Expr {
    match (a, b) {
        (Integer(0), _) | (_, Integer(0)) => Integer(0),
        (Integer(1), a) | (a, Integer(1)) => a,
        (Integer(-1), a) | (a, Integer(-1)) => neg(a),
        (a, b) => binary(Mul, a, b),
    }
}

pub(super) fn div(a: Expr, b: Expr) -> Expr {
    match (a, b) {
        (Integer(0), _) => Integer(0),
        (a, Integer(1)) => a,
        (a, b) => binary(Div, a, b),
    }
}

pub(super) fn pow(a: Expr, b: Expr) -> Expr {
    match (a, b) {
        (_, Integer(0)) => Integer(1),
        (a, Integer(1)) => a,
        (a, b) => binary(Pow, a, b),
    }
}

pub(super) fn depends_on_variable(expr: &Expr) -> bool {
    match expr {
        Variable(_) => true,
        Neg(a) | Sqrt(a) | Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log(a) => {
            depends_on_variable(a)
        }
        Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Pow(a, b) => {
            depends_on_variable(a) || depends_on_variable(b)
        }
        Integer(_) | Pi | E => false,
    }
}

pub(super) fn charge(expr: &Expr, depth: usize, budget: &mut usize) -> Result<(), String> {
    if depth > 48 || *budget == 0 {
        return Err("RESOURCE_LIMIT: symbolic derivative or its steps are too large".into());
    }
    *budget -= 1;
    match expr {
        Neg(a) | Sqrt(a) | Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log(a) => {
            charge(a, depth + 1, budget)?;
        }
        Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) | Pow(a, b) => {
            charge(a, depth + 1, budget)?;
            charge(b, depth + 1, budget)?;
        }
        Integer(_) | Variable(_) | Pi | E => {}
    }
    Ok(())
}

fn derive(
    expr: &Expr,
    steps: &mut Vec<DerivativeStep>,
    budget: &mut usize,
) -> Result<(Expr, DerivativeRule), String> {
    use DerivativeRule::*;
    if !depends_on_variable(expr) {
        exact(expr, None)?;
        return Ok((Integer(0), Constant));
    }
    let copy = |a: &Box<Expr>| a.as_ref().clone();
    let mut d = |a: &Expr| derive(a, steps, budget).map(|(value, _)| value);
    let (derivative, rule) = match expr {
        Variable(_) => return Ok((Integer(1), Identity)),
        Neg(a) => (neg(d(a)?), Linear),
        Add(a, b) => (add(d(a)?, d(b)?), Linear),
        Sub(a, b) => (sub(d(a)?, d(b)?), Linear),
        Mul(a, b) => (add(mul(d(a)?, copy(b)), mul(copy(a), d(b)?)), Product),
        Div(a, b) => {
            let da = d(a)?;
            if matches!(exact(b, None)?.as_ref().and_then(super::q), Some(q) if q == super::Q::default())
            {
                return Err(invalid("division by zero"));
            }
            let db = d(b)?;
            let derivative = if !depends_on_variable(b) {
                div(da, copy(b))
            } else {
                let numerator = sub(mul(da, copy(b)), mul(copy(a), db));
                div(numerator, pow(copy(b), Integer(2)))
            };
            (derivative, Quotient)
        }
        Pow(a, b) => {
            let da = d(a)?;
            let db = d(b)?;
            if !depends_on_variable(b) {
                let exponent = copy(b);
                (
                    mul(
                        mul(exponent.clone(), pow(copy(a), sub(exponent, Integer(1)))),
                        da,
                    ),
                    Power,
                )
            } else if !depends_on_variable(a) {
                if let Some(base) = exact(a, None)? {
                    positive_log_input(&base)
                        .map_err(|_| invalid("a constant exponential base must be positive"))?;
                }
                let logarithm = if matches!(a.as_ref(), E) {
                    Integer(1)
                } else {
                    Ln(a.clone())
                };
                (mul(mul(expr.clone(), logarithm), db), Exponential)
            } else {
                let logarithm = mul(db, Ln(a.clone()));
                let base = div(mul(copy(b), da), copy(a));
                (mul(expr.clone(), add(logarithm, base)), GeneralPower)
            }
        }
        Sqrt(a) => (div(d(a)?, mul(Integer(2), Sqrt(a.clone()))), Chain),
        Sin(a) => (mul(d(a)?, Cos(a.clone())), Chain),
        Cos(a) => (mul(d(a)?, neg(Sin(a.clone()))), Chain),
        Tan(a) => (div(d(a)?, pow(Cos(a.clone()), Integer(2))), Chain),
        Exp(a) => (mul(Exp(a.clone()), d(a)?), Chain),
        Ln(a) => (div(d(a)?, copy(a)), Chain),
        Log(a) => (div(d(a)?, mul(copy(a), Ln(Box::new(Integer(10))))), Chain),
        Integer(_) | Pi | E => unreachable!("constant handled above"),
    };
    charge(expr, 0, budget)?;
    charge(&derivative, 0, budget)?;
    steps.push(DerivativeStep {
        original: expr.clone(),
        derivative: derivative.clone(),
        rule,
    });
    Ok((derivative, rule))
}
