use super::{
    derivative::{add, charge, depends_on_variable, div, mul, neg, pow, sub},
    exact, number, q, Exact, Expr, Number, Q,
};
use crate::algebra::{invalid, AlgebraAnswer};
use num_traits::{One, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

mod product;

#[derive(Debug, Serialize, Deserialize)]
pub struct Integral {
    pub variable: String,
    pub integrand: Expr,
    pub primitive: Expr,
    pub steps: Vec<IntegralStep>,
    pub definite: Option<DefiniteIntegral>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IntegralStep {
    pub integrand: Expr,
    pub primitive: Expr,
    pub rule: IntegralRule,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<IntegralDetail>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IntegralDetail {
    Substitution {
        argument: Expr,
        differential: Expr,
        factor: Expr,
        outer: Expr,
    },
    Parts {
        u: Expr,
        du: Expr,
        dv: Expr,
        v: Expr,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegralRule {
    Constant,
    Linear,
    ConstantFactor,
    Power,
    Trigonometric,
    Exponential,
    Parts,
    Substitution,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DefiniteIntegral {
    pub bounds: [Expr; 2],
    pub coordinates: [f64; 2],
    pub evaluations: [Expr; 2],
    pub value: Expr,
}

use Expr::*;

fn int(n: i64) -> Q {
    Q::from_integer(n.into())
}

fn rational(value: &Q) -> Option<Expr> {
    let numerator = Integer(value.numer().to_i64()?);
    Some(div(numerator, Integer(value.denom().to_i64()?)))
}

fn rational_expr(value: &Q) -> Result<Expr, String> {
    rational(value).ok_or_else(|| invalid("integration coefficient exceeds i64"))
}

fn endpoint(expr: Expr) -> Result<(Expr, Number, Exact), String> {
    if depends_on_variable(&expr) {
        return Err(invalid("integral limits must be closed expressions"));
    }
    let (number, value) = number(&expr, None)?;
    let value =
        value.ok_or_else(|| invalid("integral limit requires an exactly supported constant"))?;
    Ok((reduce(expr)?, number, value))
}

pub(in crate::algebra) fn integrate(
    integrand: Expr,
    variable: String,
    limits: Option<[Expr; 2]>,
) -> Result<(AlgebraAnswer, Value), String> {
    let mut variables = Default::default();
    integrand.variables(&mut variables);
    if variables.iter().any(|name| name != &variable) {
        return Err(invalid("unbound variable in integral"));
    }
    let endpoints = limits
        .map(|[a, b]| Ok::<_, String>([endpoint(a)?, endpoint(b)?]))
        .transpose()?;
    let interval = endpoints
        .as_ref()
        .map(|[a, b]| Ok::<_, String>([enclosure(&a.2)?, enclosure(&b.2)?]))
        .transpose()?;
    let mut integration = Integration {
        variable: Variable(variable.clone()),
        interval,
        steps: Vec::new(),
        budget: 8192,
    };
    charge(&integrand, 0, &mut integration.budget)?;
    let primitive = integration.primitive(&integrand)?;
    let definite = endpoints
        .map(|[(lower, a, _), (upper, b, _)]| {
            let at_a = reduce(substitute(&primitive, &lower)?)?;
            let at_b = reduce(substitute(&primitive, &upper)?)?;
            let value = if at_a == at_b {
                Integer(0)
            } else {
                reduce(sub(at_b.clone(), at_a.clone()))?
            };
            Ok::<_, String>(DefiniteIntegral {
                bounds: [lower, upper],
                coordinates: [a.approximate, b.approximate],
                evaluations: [at_a, at_b],
                value,
            })
        })
        .transpose()?;
    let operation = if definite.is_some() {
        "DEFINITE_INTEGRAL"
    } else {
        "ANTIDERIVATIVE"
    };
    Ok((
        AlgebraAnswer::ScientificIntegral {
            result: Box::new(Integral {
                variable: variable.clone(),
                integrand,
                primitive,
                steps: integration.steps,
                definite,
            }),
        },
        json!({"operation":operation,"variable":variable}),
    ))
}

// A rational enclosure keeps singularity checks independent of the plot's floating-point samples.
fn decimal_enclosure(lower: i64) -> [Q; 2] {
    let denominator = 1_000_000_000_000_000_i64;
    [
        Q::new(lower.into(), denominator.into()),
        Q::new((lower + 1).into(), denominator.into()),
    ]
}

fn pi_enclosure() -> [Q; 2] {
    decimal_enclosure(3_141_592_653_589_793)
}

fn ordered(a: Q, b: Q) -> [Q; 2] {
    if a <= b {
        [a, b]
    } else {
        [b, a]
    }
}

fn enclosure(value: &Exact) -> Result<[Q; 2], String> {
    if let Some(value) = q(value) {
        return Ok([value.clone(), value]);
    }
    match value {
        Exact::Pi(coefficient) => {
            let [a, b] = pi_enclosure();
            Ok(ordered(coefficient * a, coefficient * b))
        }
        Exact::Exponential(exponent) if exponent.is_one() => {
            Ok(decimal_enclosure(2_718_281_828_459_045))
        }
        _ => Err(invalid(
            "integral limits must simplify to rationals, rational multiples of pi, or e",
        )),
    }
}

type Affine = (Q, Q);

fn affine(expr: &Expr) -> Result<Option<Affine>, String> {
    let pair = match expr {
        Variable(_) => (Q::one(), Q::zero()),
        Neg(a) => {
            let Some((m, c)) = affine(a)? else {
                return Ok(None);
            };
            (-m, -c)
        }
        Add(a, b) | Sub(a, b) | Mul(a, b) | Div(a, b) => {
            let (Some((m, c)), Some((n, d))) = (affine(a)?, affine(b)?) else {
                return Ok(None);
            };
            match expr {
                Add(..) => (m + n, c + d),
                Sub(..) => (m - n, c - d),
                Mul(..) if m.is_zero() => (&c * n, c * d),
                Mul(..) if n.is_zero() => (m * &d, c * d),
                Div(..) if n.is_zero() && !d.is_zero() => (m / &d, c / d),
                _ => return Ok(None),
            }
        }
        _ => {
            let Some(value) = exact(expr, None)?.as_ref().and_then(q) else {
                return Ok(None);
            };
            (Q::zero(), value)
        }
    };
    Ok(Some(pair))
}

struct Integration {
    variable: Expr,
    interval: Option<[[Q; 2]; 2]>,
    steps: Vec<IntegralStep>,
    budget: usize,
}

impl Integration {
    fn primitive(&mut self, expr: &Expr) -> Result<Expr, String> {
        use IntegralRule::*;
        let (primitive, rule) = if !depends_on_variable(expr) && exact(expr, None)?.is_some() {
            (mul(reduce(expr.clone())?, self.variable.clone()), Constant)
        } else {
            match expr {
                Variable(_) => (div(pow(expr.clone(), Integer(2)), Integer(2)), Power),
                Neg(a) => (neg(self.primitive(a)?), Linear),
                Add(a, b) => (add(self.primitive(a)?, self.primitive(b)?), Linear),
                Sub(a, b) => (sub(self.primitive(a)?, self.primitive(b)?), Linear),
                Mul(a, b) if !depends_on_variable(a) => {
                    let factor = constant(a)?;
                    (mul(factor, self.primitive(b)?), ConstantFactor)
                }
                Mul(a, b) if !depends_on_variable(b) => {
                    let factor = constant(b)?;
                    (mul(factor, self.primitive(a)?), ConstantFactor)
                }
                Div(a, b) if !depends_on_variable(b) => {
                    let divisor = constant(b)?;
                    if matches!(divisor, Integer(0)) {
                        return Err(invalid("division by zero"));
                    }
                    (div(self.primitive(a)?, divisor), ConstantFactor)
                }
                Mul(..) => return self.product(expr),
                Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log(a) => self.elementary(expr, a)?,
                Pow(base, exponent) if matches!(base.as_ref(), E) => {
                    self.elementary(&Exp(exponent.clone()), exponent)?
                }
                Pow(base, exponent) if depends_on_variable(exponent) => {
                    let base = constant(base)?;
                    let value = exact(&base, None)?
                        .as_ref()
                        .and_then(q)
                        .ok_or_else(unsupported)?;
                    if value <= Q::zero() {
                        return Err(invalid("a constant exponential base must be positive"));
                    }
                    let (slope, _) = affine(exponent)?.ok_or_else(unsupported)?;
                    if value.is_one() {
                        (self.variable.clone(), Constant)
                    } else if slope.is_zero() {
                        (mul(expr.clone(), self.variable.clone()), Constant)
                    } else {
                        let factor = mul(rational_expr(&slope)?, Ln(Box::new(base)));
                        (div(expr.clone(), factor), Exponential)
                    }
                }
                Pow(base, exponent) => {
                    let power = exact(exponent, None)?
                        .as_ref()
                        .and_then(q)
                        .filter(|q| q.is_integer())
                        .and_then(|q| q.to_integer().to_i64())
                        .filter(|n| (0..=16).contains(n))
                        .ok_or_else(unsupported)?;
                    let (slope, _) = affine(base)?.ok_or_else(unsupported)?;
                    if slope.is_zero() {
                        (mul(reduce(expr.clone())?, self.variable.clone()), Constant)
                    } else {
                        let scale = rational_expr(&(slope * int(power + 1)).recip())?;
                        (
                            mul(scale, pow(base.as_ref().clone(), Integer(power + 1))),
                            Power,
                        )
                    }
                }
                _ => return Err(unsupported()),
            }
        };
        self.record(expr.clone(), primitive, rule, None)
    }

    fn record(
        &mut self,
        integrand: Expr,
        primitive: Expr,
        rule: IntegralRule,
        detail: Option<IntegralDetail>,
    ) -> Result<Expr, String> {
        charge(&integrand, 0, &mut self.budget)?;
        charge(&primitive, 0, &mut self.budget)?;
        self.steps.push(IntegralStep {
            integrand,
            primitive: primitive.clone(),
            rule,
            detail,
        });
        Ok(primitive)
    }

    fn elementary(&self, expr: &Expr, input: &Expr) -> Result<(Expr, IntegralRule), String> {
        use IntegralRule::*;
        let (slope, offset) = affine(input)?.ok_or_else(unsupported)?;
        self.validate_domain(expr, &slope, &offset)?;
        if slope.is_zero() {
            return Ok((mul(reduce(expr.clone())?, self.variable.clone()), Constant));
        }
        let (primitive, rule) = elementary_primitive(expr, input);
        Ok((mul(rational_expr(&slope.recip())?, primitive), rule))
    }

    fn interval(&self) -> Option<[Q; 2]> {
        self.interval.as_ref().map(|[a, b]| {
            [
                a[0].clone().min(b[0].clone()),
                a[1].clone().max(b[1].clone()),
            ]
        })
    }

    fn validate_domain(&self, expr: &Expr, slope: &Q, offset: &Q) -> Result<(), String> {
        let interval = match self.interval() {
            Some(interval) => interval,
            None if slope.is_zero() => [Q::zero(), Q::zero()],
            None => return Ok(()),
        };
        let [a, b] = interval.map(|x| slope * x + offset);
        validate_range(expr, ordered(a, b))
    }
}

fn elementary_primitive(expr: &Expr, input: &Expr) -> (Expr, IntegralRule) {
    use IntegralRule::*;
    let u = || input.clone();
    match expr {
        Sin(_) => (neg(Cos(Box::new(u()))), Trigonometric),
        Cos(_) => (Sin(Box::new(u())), Trigonometric),
        Tan(_) => (
            div(
                neg(Ln(Box::new(pow(Cos(Box::new(u())), Integer(2))))),
                Integer(2),
            ),
            Trigonometric,
        ),
        Exp(_) => (Exp(Box::new(u())), Exponential),
        Ln(_) | Log(_) => {
            let parts = sub(mul(u(), Ln(Box::new(u()))), u());
            let value = if matches!(expr, Log(_)) {
                div(parts, Ln(Box::new(Integer(10))))
            } else {
                parts
            };
            (value, Parts)
        }
        _ => unreachable!(),
    }
}

/// Certify the domain of a partial function over the entire closed, unordered interval.
pub fn validate_interval_function(
    function: &Expr,
    variable: &str,
    bounds: [&Expr; 2],
) -> Result<(), String> {
    let (Ln(argument) | Log(argument) | Tan(argument)) = function else {
        return Err(invalid(
            "expected logarithm or tangent for interval domain analysis",
        ));
    };
    let enclose = |expr: &Expr| {
        exact(expr, None)?
            .ok_or_else(|| invalid("integration interval domain requires exact closed endpoints"))
            .and_then(|value| enclosure(&value))
    };
    let [a, b] = [enclose(bounds[0])?, enclose(bounds[1])?];
    let interval = [
        a[0].clone().min(b[0].clone()),
        a[1].clone().max(b[1].clone()),
    ];
    let mut names = Default::default();
    argument.variables(&mut names);
    if names.iter().any(|name| name != variable) {
        return Err(invalid("integration interval domain requires a closed argument apart from the integration variable"));
    }
    let range = if let Some((slope, offset)) = affine(argument)? {
        let [a, b] = interval.map(|x| &slope * x + &offset);
        ordered(a, b)
    } else if let Some(polynomial) = product::polynomial(argument, variable) {
        product::range(&polynomial, interval)
    } else {
        return Err(invalid(
            "cannot establish the function domain throughout the integration interval",
        ));
    };
    validate_range(function, range)
}

fn validate_range(expr: &Expr, [a, b]: [Q; 2]) -> Result<(), String> {
    match expr {
        Ln(_) | Log(_) if a <= Q::zero() => Err(invalid(
            "logarithm requires a positive argument throughout the integration interval",
        )),
        Tan(_) => {
            let [p, q] = pi_enclosure();
            let lower = (&a / &p).min(a / &q);
            let upper = (&b / &p).max(b / &q);
            let half = Q::new(1.into(), 2.into());
            let first_pole = (lower - &half).ceil();
            let last_pole = (upper - &half).floor();
            if first_pole <= last_pole {
                Err(invalid(
                    "integration interval contains or cannot be separated from a tangent pole",
                ))
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

fn unsupported() -> String {
    invalid("unsupported exact integral: expression does not match a supported integration rule")
}

fn constant(expr: &Expr) -> Result<Expr, String> {
    let value = exact(expr, None)?
        .as_ref()
        .and_then(q)
        .ok_or_else(unsupported)?;
    rational_expr(&value)
}

fn map_children(
    expr: &Expr,
    mut visit: impl FnMut(&Expr) -> Result<Expr, String>,
) -> Result<Expr, String> {
    Ok(match expr {
        Neg(a) => neg(visit(a)?),
        Add(a, b) => add(visit(a)?, visit(b)?),
        Sub(a, b) => sub(visit(a)?, visit(b)?),
        Mul(a, b) => mul(visit(a)?, visit(b)?),
        Div(a, b) => div(visit(a)?, visit(b)?),
        Pow(a, b) => pow(visit(a)?, visit(b)?),
        Sqrt(a) => Sqrt(Box::new(visit(a)?)),
        Sin(a) => Sin(Box::new(visit(a)?)),
        Cos(a) => Cos(Box::new(visit(a)?)),
        Tan(a) => Tan(Box::new(visit(a)?)),
        Exp(a) => Exp(Box::new(visit(a)?)),
        Ln(a) => Ln(Box::new(visit(a)?)),
        Log(a) => Log(Box::new(visit(a)?)),
        Integer(_) | Variable(_) | Pi | E => expr.clone(),
    })
}

fn substitute(expr: &Expr, bound: &Expr) -> Result<Expr, String> {
    if matches!(expr, Variable(_)) {
        Ok(bound.clone())
    } else {
        map_children(expr, |child| substitute(child, bound))
    }
}

fn reduce(expr: Expr) -> Result<Expr, String> {
    let expr = map_children(&expr, |child| reduce(child.clone()))?;
    if matches!(&expr, Sub(a, b) if a == b) {
        return Ok(Integer(0));
    }
    let value = match exact(&expr, None)? {
        Some(Exact::Algebraic(algebraic)) => {
            algebraic.terms.iter().try_fold(Integer(0), |sum, term| {
                let coefficient = rational(&term.coefficient.canonical().ok()?)?;
                let term = if term.radicand == 1 {
                    coefficient
                } else {
                    mul(coefficient, Sqrt(Box::new(Integer(term.radicand))))
                };
                Some(add(sum, term))
            })
        }
        Some(Exact::Pi(coefficient)) => {
            rational(&coefficient).map(|coefficient| mul(coefficient, Pi))
        }
        Some(Exact::Exponential(exponent)) if exponent.is_one() => Some(E),
        _ => None,
    };
    Ok(value.unwrap_or(expr))
}
