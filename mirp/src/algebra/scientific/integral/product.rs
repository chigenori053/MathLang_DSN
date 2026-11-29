use super::{
    elementary_primitive, exact, int, mul, ordered, pow, q, rational_expr, sub, unsupported,
    validate_range, Expr, IntegralDetail, IntegralRule, Integration, Q,
};
use crate::{
    algebra::{evaluate, Bindings},
    intent::AlgebraExpression as PolynomialExpr,
};
use num_traits::{ToPrimitive, Zero};

use Expr::*;
type Polynomial = [Q; 6];

pub(super) fn polynomial(expr: &Expr, variable: &str) -> Option<Polynomial> {
    fn convert(expr: &Expr) -> Option<PolynomialExpr> {
        use PolynomialExpr as P;
        let boxed = |expr| Some(Box::new(convert(expr)?));
        Some(match expr {
            Integer(n) => P::Constant(*n),
            Variable(name) => P::NamedVariable(name.clone()),
            Neg(a) => P::Subtract(Box::new(P::Constant(0)), boxed(a)?),
            Add(a, b) => P::Add(boxed(a)?, boxed(b)?),
            Sub(a, b) => P::Subtract(boxed(a)?, boxed(b)?),
            Mul(a, b) => P::Multiply(boxed(a)?, boxed(b)?),
            Div(a, b) => P::Divide(boxed(a)?, boxed(b)?),
            Pow(a, b) => {
                let exponent = q(&exact(b, None).ok()??)?;
                let n = exponent.to_integer().to_u8()?;
                if !exponent.is_integer() || n > 5 {
                    return None;
                }
                P::Power(boxed(a)?, n)
            }
            _ => return None,
        })
    }
    let terms = evaluate(&convert(expr)?, &[variable.into()], &Bindings::new()).ok()?;
    Some(std::array::from_fn(|i| {
        terms.get(&[i as u8, 0]).cloned().unwrap_or_default()
    }))
}

fn differential(coefficients: &Polynomial) -> Polynomial {
    std::array::from_fn(|i| {
        coefficients
            .get(i + 1)
            .map_or_else(Q::zero, |q| q * int((i + 1) as i64))
    })
}

fn polynomial_expr(coefficients: &Polynomial, variable: &Expr) -> Result<Expr, String> {
    let mut result = Integer(0);
    for (power, coefficient) in coefficients.iter().enumerate().rev() {
        if coefficient.is_zero() {
            continue;
        }
        let exponent = pow(variable.clone(), Integer(power as i64));
        result = if coefficient < &Q::zero() {
            sub(result, mul(rational_expr(&-coefficient)?, exponent))
        } else {
            super::add(result, mul(rational_expr(coefficient)?, exponent))
        };
    }
    Ok(result)
}

fn split_factors<'a>(expr: &'a Expr, factors: &mut Vec<&'a Expr>) {
    if let Mul(a, b) = expr {
        split_factors(a, factors);
        split_factors(b, factors);
    } else {
        factors.push(expr);
    }
}

type Function = fn(Box<Expr>) -> Expr;

fn elementary_factor(expr: &Expr) -> Option<(Function, &Expr)> {
    let (function, argument): (Function, &Expr) = match expr {
        Exp(a) => (Exp, a),
        Sin(a) => (Sin, a),
        Cos(a) => (Cos, a),
        Tan(a) => (Tan, a),
        Ln(a) => (Ln, a),
        Log(a) => (Log, a),
        Pow(base, exponent) if matches!(base.as_ref(), E) => (Exp, exponent),
        _ => return None,
    };
    Some((function, argument))
}

fn proportional(polynomial: &Polynomial, derivative: &Polynomial) -> Option<Q> {
    let index = derivative.iter().position(|q| !q.is_zero())?;
    let factor = &polynomial[index] / &derivative[index];
    polynomial
        .iter()
        .zip(derivative)
        .all(|(a, b)| a == &(&factor * b))
        .then_some(factor)
}

// Bound each monomial over the closed interval before combining the terms.
pub(super) fn range(coefficients: &Polynomial, [a, b]: [Q; 2]) -> [Q; 2] {
    let mut result = [Q::zero(), Q::zero()];
    for (i, q) in coefficients
        .iter()
        .enumerate()
        .filter(|(_, q)| !q.is_zero())
    {
        let [mut lo, hi] = ordered(a.pow(i as i32), b.pow(i as i32));
        if i > 0 && i % 2 == 0 && a <= Q::zero() && b >= Q::zero() {
            lo = Q::zero();
        }
        let [lo, hi] = ordered(lo * q, hi * q);
        result[0] += lo;
        result[1] += hi;
    }
    result
}

impl Integration {
    pub(super) fn product(&mut self, expr: &Expr) -> Result<Expr, String> {
        let mut factors = Vec::new();
        split_factors(expr, &mut factors);
        let Variable(variable) = &self.variable else {
            unreachable!("integration binder is a variable")
        };
        for (index, factor) in factors.iter().enumerate() {
            let Some((function, argument)) = elementary_factor(factor) else {
                continue;
            };
            let other = factors
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .fold(Integer(1), |product, (_, factor)| {
                    mul(product, (*factor).clone())
                });
            let (Some(p), Some(inner)) =
                (polynomial(&other, variable), polynomial(argument, variable))
            else {
                continue;
            };
            let outer = function(Box::new(Variable(
                if variable == "u" { "w" } else { "u" }.into(),
            )));
            let function_expr = function(Box::new(argument.clone()));
            let derivative = differential(&inner);
            if let Some(factor) = proportional(&p, &derivative) {
                if matches!(outer, Ln(_) | Log(_) | Tan(_)) {
                    if let Some(interval) = self.interval() {
                        validate_range(&outer, range(&inner, interval))?;
                    }
                }
                let coefficient = rational_expr(&factor)?;
                let (primitive, _) = elementary_primitive(&outer, argument);
                let detail = IntegralDetail::Substitution {
                    argument: argument.clone(),
                    differential: polynomial_expr(&derivative, &self.variable)?,
                    factor: coefficient.clone(),
                    outer,
                };
                return self.record(
                    expr.clone(),
                    mul(coefficient, primitive),
                    IntegralRule::Substitution,
                    Some(detail),
                );
            }
            if matches!(function_expr, Exp(_) | Sin(_) | Cos(_))
                && !inner[1].is_zero()
                && inner[2..].iter().all(Q::is_zero)
            {
                return self.by_parts(expr.clone(), p, function_expr, &inner[1]);
            }
        }
        Err(unsupported())
    }

    fn by_parts(
        &mut self,
        integrand: Expr,
        p: Polynomial,
        function: Expr,
        slope: &Q,
    ) -> Result<Expr, String> {
        let (next, scale) = match &function {
            Exp(a) => (Exp(a.clone()), slope.recip()),
            Sin(a) => (Cos(a.clone()), -slope.recip()),
            Cos(a) => (Sin(a.clone()), slope.recip()),
            _ => unreachable!("integration by parts expects exp, sin, or cos"),
        };
        let scale = rational_expr(&scale)?;
        let v = mul(scale.clone(), next.clone());
        let u = polynomial_expr(&p, &self.variable)?;
        let derivative = differential(&p);
        if derivative.iter().all(Q::is_zero) {
            return self.record(integrand, mul(u, v), IntegralRule::ConstantFactor, None);
        }
        let du = polynomial_expr(&derivative, &self.variable)?;
        let start = self.steps.len();
        let remainder = self.by_parts(mul(du.clone(), next.clone()), derivative, next, slope)?;
        let primitive = sub(mul(u.clone(), v.clone()), mul(scale, remainder));
        let detail = IntegralDetail::Parts {
            u,
            du,
            dv: function,
            v,
        };
        let answer = self.record(integrand, primitive, IntegralRule::Parts, Some(detail))?;
        self.steps[start..].rotate_right(1);
        Ok(answer)
    }
}
