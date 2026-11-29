use mathlang_mirp::algebra::scientific::{self, Expr as Scientific};
use mathlang_mirp::exact::{ExactExpression, ExactOrdering, ExactRational, RadicalTerm};
use mathlang_mirp::quantum::{ComplexMatrix, ExactComplex, MAX_DIMENSION};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Dimension {
    Fixed(u32),
    Symbol(String),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MathType {
    Bool,
    Nat,
    Int,
    Rational,
    Real,
    Complex,
    Proposition,
    Predicate,
    Universe,
    Abstract(String),
    Finite(u32),
    Vector(Box<MathType>, Dimension),
    Matrix(Box<MathType>, Dimension, Dimension),
    Tensor(Box<MathType>, Vec<Dimension>),
    HilbertSpace(Dimension),
    LinearOperator(Box<MathType>, Box<MathType>),
    DensityOperator(Dimension),
    Function(Box<MathType>, Box<MathType>),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Constant {
    Bool(bool),
    Natural(u64),
    Integer(i64),
    Rational(i64, u64),
    RealInteger(String),
    ComplexLiteral(ExactComplex),
    VectorLiteral(Vec<ExactComplex>),
    MatrixLiteral(ComplexMatrix),
    Pi,
    Euler,
    Zero(MathType),
    One(MathType),
    Identity(MathType),
    IdentityFunction(MathType),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MathExpr {
    Constant(Constant),
    Variable(String),
    Add(Box<Self>, Box<Self>),
    Subtract(Box<Self>, Box<Self>),
    Multiply(Box<Self>, Box<Self>),
    Divide(Box<Self>, Box<Self>),
    Power(Box<Self>, Box<Self>),
    IntToRational(Box<Self>),
    FiniteSum(String, Box<Self>, Box<Self>, Box<Self>),
    DerivativeClaim(String, Box<Self>, Box<Self>),
    IntervalIntegral(String, Box<Self>, Box<Self>, Box<Self>),
    Sqrt(Box<Self>),
    RealPower(Box<Self>, Box<Self>),
    Sin(Box<Self>),
    Cos(Box<Self>),
    Tan(Box<Self>),
    Exp(Box<Self>),
    Ln(Box<Self>),
    Log10(Box<Self>),
    Conjugate(Box<Self>),
    Norm(Box<Self>),
    InnerProduct(Box<Self>, Box<Self>),
    MatrixMultiply(Box<Self>, Box<Self>),
    Adjoint(Box<Self>),
    TensorProduct(Box<Self>, Box<Self>),
    Trace(Box<Self>),
    Equality(Box<Self>, Box<Self>),
    Inequality(Box<Self>, Box<Self>),
    LogicalAnd(Box<Self>, Box<Self>),
    LogicalOr(Box<Self>, Box<Self>),
    LogicalNot(Box<Self>),
    Implies(Box<Self>, Box<Self>),
    ForAll(String, MathType, Box<Self>),
    Exists(String, MathType, Box<Self>),
    PositiveSemidefinite(Box<Self>),
    Normalized(Box<Self>),
    Unitary(Box<Self>),
    Hermitian(Box<Self>),
    LinearMap(Box<Self>),
    StateTransition(Box<Self>, Box<Self>),
    Apply(Box<Self>, Box<Self>),
    TensorIndex(Box<Self>, Vec<u32>),
    Update(Box<Self>, Box<Self>, Box<Self>),
}
impl MathExpr {
    pub fn var(name: &str) -> Self {
        Self::Variable(name.into())
    }
    pub fn eq(a: Self, b: Self) -> Self {
        Self::Equality(Box::new(a), Box::new(b))
    }
    pub fn and(a: Self, b: Self) -> Self {
        Self::LogicalAnd(Box::new(a), Box::new(b))
    }
    pub fn implies(a: Self, b: Self) -> Self {
        Self::Implies(Box::new(a), Box::new(b))
    }
    pub fn forall(name: &str, ty: MathType, body: Self) -> Self {
        Self::ForAll(name.into(), ty, Box::new(body))
    }
    pub fn apply(f: Self, x: Self) -> Self {
        Self::Apply(Box::new(f), Box::new(x))
    }
}
/// Preserve the expression parsed by the scientific calculator before evaluation.
pub fn from_scientific(expr: &Scientific) -> MathExpr {
    use Constant as C;
    use MathExpr as E;
    let child = |a| Box::new(from_scientific(a));
    let zero = || E::Constant(C::Zero(MathType::Real));
    match expr {
        Scientific::Integer(0) => zero(),
        Scientific::Integer(1) => E::Constant(C::One(MathType::Real)),
        Scientific::Integer(n) => E::Constant(C::RealInteger(n.to_string())),
        Scientific::Variable(name) => E::var(name),
        Scientific::Pi => E::Constant(C::Pi),
        Scientific::E => E::Constant(C::Euler),
        Scientific::Neg(a) => E::Subtract(Box::new(zero()), child(a)),
        Scientific::Add(a, b) => E::Add(child(a), child(b)),
        Scientific::Sub(a, b) => E::Subtract(child(a), child(b)),
        Scientific::Mul(a, b) => E::Multiply(child(a), child(b)),
        Scientific::Div(a, b) => E::Divide(child(a), child(b)),
        Scientific::Pow(a, b) => match b.as_ref() {
            Scientific::Integer(n) if *n >= 0 => {
                E::Power(child(a), Box::new(E::Constant(C::Natural(*n as u64))))
            }
            _ => E::RealPower(child(a), child(b)),
        },
        Scientific::Sqrt(a) => E::Sqrt(child(a)),
        Scientific::Sin(a) => E::Sin(child(a)),
        Scientific::Cos(a) => E::Cos(child(a)),
        Scientific::Tan(a) => E::Tan(child(a)),
        Scientific::Exp(a) => E::Exp(child(a)),
        Scientific::Ln(a) => E::Ln(child(a)),
        Scientific::Log(a) => E::Log10(child(a)),
    }
}

fn as_scientific(expr: &MathExpr) -> Option<Scientific> {
    use crate::ir::Constant as C;
    use MathExpr::*;
    let child = |a| as_scientific(a).map(Box::new);
    Some(match expr {
        Constant(C::RealInteger(n)) => Scientific::Integer(n.parse().ok()?),
        Constant(C::Natural(n)) => Scientific::Integer((*n).try_into().ok()?),
        Constant(C::Zero(MathType::Real)) => Scientific::Integer(0),
        Constant(C::One(MathType::Real)) => Scientific::Integer(1),
        Constant(C::Pi) => Scientific::Pi,
        Constant(C::Euler) => Scientific::E,
        Variable(name) => Scientific::Variable(name.clone()),
        Add(a, b) => Scientific::Add(child(a)?, child(b)?),
        Subtract(a, b) if **a == Constant(C::Zero(MathType::Real)) => Scientific::Neg(child(b)?),
        Subtract(a, b) => Scientific::Sub(child(a)?, child(b)?),
        Multiply(a, b) => Scientific::Mul(child(a)?, child(b)?),
        Divide(a, b) => Scientific::Div(child(a)?, child(b)?),
        Power(a, b) | RealPower(a, b) => Scientific::Pow(child(a)?, child(b)?),
        Sqrt(a) => Scientific::Sqrt(child(a)?),
        Sin(a) => Scientific::Sin(child(a)?),
        Cos(a) => Scientific::Cos(child(a)?),
        Tan(a) => Scientific::Tan(child(a)?),
        Exp(a) => Scientific::Exp(child(a)?),
        Ln(a) => Scientific::Ln(child(a)?),
        Log10(a) => Scientific::Log(child(a)?),
        _ => return None,
    })
}

fn real_sign(expr: &MathExpr) -> Option<ExactOrdering> {
    use MathExpr::*;
    if matches!(expr, Exp(_)) {
        return Some(ExactOrdering::Greater);
    }
    if let Some(ordering) =
        as_scientific(expr).and_then(|value| scientific::exact_sign(&value).ok().flatten())
    {
        return Some(ordering);
    }
    exact_radical(expr)
        .and_then(|value| value.compare_values(&ExactExpression { terms: vec![] }))
        .ok()
        .map(|comparison| comparison.ordering)
}

fn check_complex_literal(value: &ExactComplex) -> Result<(), String> {
    for entry in [&value.real, &value.imaginary] {
        if entry.normalized()? != *entry {
            return Err("complex literal requires canonical rational components".into());
        }
    }
    Ok(())
}

fn real_integer(n: &str) -> bool {
    let digits = n.strip_prefix('-').unwrap_or(n);
    !digits.is_empty() && digits.len() <= 80 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Compile the closed real fragment to the existing exact calculation request format.
pub fn exact_radical(expr: &MathExpr) -> Result<ExactExpression, String> {
    use MathExpr::*;
    let term = |numerator, radicand| ExactExpression {
        terms: vec![RadicalTerm {
            coefficient: ExactRational {
                numerator,
                denominator: "1".into(),
            },
            radicand,
        }],
    };
    Ok(match expr {
        Constant(crate::ir::Constant::RealInteger(n)) if real_integer(n) => term(n.clone(), 1),
        Constant(crate::ir::Constant::RealInteger(_)) => {
            return Err("decimal integer is out of range".into())
        }
        Constant(crate::ir::Constant::Zero(MathType::Real)) => ExactExpression { terms: vec![] },
        Constant(crate::ir::Constant::One(MathType::Real)) => term("1".into(), 1),
        Sqrt(a) => {
            let Constant(crate::ir::Constant::RealInteger(n)) = &**a else {
                return Err("exact calculation requires an integer radicand".into());
            };
            let n = n
                .parse::<i64>()
                .ok()
                .filter(|n| (0..=200_000_000).contains(n))
                .ok_or("real radicand must be in 0..=200000000")?;
            term("1".into(), n)
        }
        Add(a, b) | Subtract(a, b) => {
            let mut left = exact_radical(a)?;
            let mut right = exact_radical(b)?;
            if matches!(expr, Subtract(..)) {
                for term in &mut right.terms {
                    let n = &mut term.coefficient.numerator;
                    if n.starts_with('-') {
                        n.remove(0);
                    } else {
                        n.insert(0, '-');
                    }
                }
            }
            left.terms.extend(right.terms);
            if left.terms.len() > 32 {
                return Err("at most 32 radical terms per expression".into());
            }
            left
        }
        Multiply(a, b) => exact_radical(a)?.multiply_terms(&exact_radical(b)?)?,
        Divide(a, b) => {
            let mut value = exact_radical(a)?;
            value.divide_by_constant(&exact_radical(b)?)?;
            value
        }
        Power(a, b) => {
            let Constant(crate::ir::Constant::Natural(n @ 0..=5)) = &**b else {
                return Err("exact calculation requires an exponent from 0 to 5".into());
            };
            let base = exact_radical(a)?;
            let mut value = term("1".into(), 1);
            for _ in 0..*n {
                value = value.multiply_terms(&base)?;
            }
            value
        }
        _ => return Err("expression is outside the closed exact real fragment".into()),
    })
}

pub fn identifier(s: &str) -> bool {
    // Prefixing emitted identifiers also avoids Lean keywords and command injection.
    !s.is_empty()
        && s.len() <= 80
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
impl MathType {
    pub fn scalar(&self) -> bool {
        matches!(
            self,
            Self::Nat | Self::Int | Self::Rational | Self::Real | Self::Complex
        )
    }
    pub fn validate(&self, ctx: &BTreeMap<String, MathType>) -> Result<(), String> {
        let dim = |d: &Dimension| match d {
            Dimension::Fixed(n) if *n > 0 => Ok(()),
            Dimension::Symbol(s) if ctx.get(s) == Some(&Self::Nat) => Ok(()),
            _ => Err("invalid or unbound dimension".into()),
        };
        match self {
            Self::Vector(t, n) => {
                if !t.scalar() {
                    return Err("vector field".into());
                }
                t.validate(ctx)?;
                dim(n)
            }
            Self::Matrix(t, n, m) => {
                if !t.scalar() {
                    return Err("matrix field".into());
                }
                t.validate(ctx)?;
                dim(n)?;
                dim(m)
            }
            Self::Tensor(t, ds) => {
                if !t.scalar() || ds.is_empty() {
                    return Err("tensor field/indices".into());
                }
                for d in ds {
                    dim(d)?
                }
                Ok(())
            }
            Self::HilbertSpace(n) | Self::DensityOperator(n) => dim(n),
            Self::LinearOperator(a, b) => {
                if !matches!((&**a, &**b), (Self::HilbertSpace(_), Self::HilbertSpace(_))) {
                    return Err("operator requires complex Hilbert spaces".into());
                }
                a.validate(ctx)?;
                b.validate(ctx)
            }
            Self::Function(a, b) => {
                a.validate(ctx)?;
                b.validate(ctx)
            }
            Self::Abstract(s) if ctx.get(s) == Some(&Self::Universe) => Ok(()),
            Self::Abstract(_) => Err("undefined abstract type".into()),
            Self::Finite(0) | Self::Predicate => {
                Err("empty finite type or undefined predicate signature".into())
            }
            _ => Ok(()),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Context {
    pub variables: BTreeMap<String, MathType>,
    pub assumptions: Vec<MathExpr>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationEvidence {
    pub source_ir_hash: String,
    pub valid: bool,
    pub diagnostics: Vec<String>,
}
impl Context {
    pub fn check(&self, goal: &MathExpr) -> ValidationEvidence {
        let result = (|| {
            for (name, t) in &self.variables {
                if !identifier(name) {
                    return Err("invalid variable".into());
                }
                t.validate(&self.variables)?;
            }
            for a in &self.assumptions {
                if self.infer(a)? != MathType::Proposition {
                    return Err("nonpropositional assumption".into());
                }
            }
            if self.infer(goal)? != MathType::Proposition {
                return Err("goal is not a proposition".into());
            }
            Ok(())
        })();
        ValidationEvidence {
            source_ir_hash: crate::hash(&(self, goal)),
            valid: result.is_ok(),
            diagnostics: result.err().into_iter().collect(),
        }
    }
    fn positive_real(&self, expr: &MathExpr) -> bool {
        match real_sign(expr) {
            Some(ordering) => ordering == ExactOrdering::Greater,
            None => {
                let zero = MathExpr::Constant(Constant::Zero(MathType::Real));
                self.assumptions
                    .contains(&MathExpr::LogicalNot(Box::new(MathExpr::Inequality(
                        Box::new(expr.clone()),
                        Box::new(zero),
                    ))))
            }
        }
    }

    fn calculus_scope(&self, variable: &str) -> Result<Self, String> {
        if !identifier(variable) || self.variables.contains_key(variable) {
            return Err("invalid/shadowed calculus variable".into());
        }
        let mut inner = self.clone();
        inner.variables.insert(variable.to_owned(), MathType::Real);
        Ok(inner)
    }

    // Domain facts are local to the integrand. They do not become premises of the Lean theorem.
    fn check_integral_domain(
        &mut self,
        expr: &MathExpr,
        variable: &str,
        bounds: [&MathExpr; 2],
    ) -> Result<(), String> {
        use MathExpr::*;
        match expr {
            Add(a, b)
            | Subtract(a, b)
            | Multiply(a, b)
            | Divide(a, b)
            | Power(a, b)
            | RealPower(a, b) => {
                self.check_integral_domain(a, variable, bounds)?;
                self.check_integral_domain(b, variable, bounds)?;
            }
            Sqrt(a) | Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log10(a) | Norm(a) => {
                self.check_integral_domain(a, variable, bounds)?;
                if matches!(expr, Tan(_) | Ln(_) | Log10(_)) && self.infer(expr).is_err() {
                    let [lower, upper] = bounds.map(as_scientific);
                    let (Some(function), Some(lower), Some(upper)) =
                        (as_scientific(expr), lower, upper)
                    else {
                        return Err("cannot establish the function domain throughout the integration interval".into());
                    };
                    scientific::validate_interval_function(&function, variable, [&lower, &upper])?;
                    let zero = Box::new(Constant(crate::ir::Constant::Zero(MathType::Real)));
                    let constraint = if matches!(expr, Tan(_)) {
                        Equality(Box::new(Cos(a.clone())), zero)
                    } else {
                        Inequality(a.clone(), zero)
                    };
                    self.assumptions.push(LogicalNot(Box::new(constraint)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn infer(&self, e: &MathExpr) -> Result<MathType, String> {
        use MathExpr::*;
        use MathType as T;
        let pair = |a: &MathExpr, b: &MathExpr| Ok::<_, String>((self.infer(a)?, self.infer(b)?));
        let same = |a: &MathExpr, b: &MathExpr| {
            let (x, y) = pair(a, b)?;
            if x == y {
                Ok(x)
            } else {
                Err(format!("type mismatch: {x:?} versus {y:?}"))
            }
        };
        let prop = |a: &MathExpr| {
            if self.infer(a)? == T::Proposition {
                Ok(T::Proposition)
            } else {
                Err("expected proposition".into())
            }
        };
        match e {
            Variable(n) => self
                .variables
                .get(n)
                .cloned()
                .ok_or_else(|| format!("undefined variable/function: {n}")),
            Constant(c) => {
                use crate::ir::Constant as C;
                let t = match c {
                    C::Bool(_) => T::Bool,
                    C::Natural(_) => T::Nat,
                    C::Integer(_) => T::Int,
                    C::Rational(_, 0) => return Err("zero rational denominator".into()),
                    C::Rational(_, _) => T::Rational,
                    C::RealInteger(n) if real_integer(n) => T::Real,
                    C::ComplexLiteral(value) => {
                        check_complex_literal(value)?;
                        T::Complex
                    }
                    C::VectorLiteral(values) => {
                        if !(1..=MAX_DIMENSION).contains(&values.len()) {
                            return Err("vector literal dimension is out of range".into());
                        }
                        for value in values {
                            check_complex_literal(value)?;
                        }
                        T::Vector(Box::new(T::Complex), Dimension::Fixed(values.len() as u32))
                    }
                    C::MatrixLiteral(rows) => {
                        let columns = rows.first().map_or(0, Vec::len);
                        if !(1..=MAX_DIMENSION).contains(&rows.len())
                            || !(1..=MAX_DIMENSION).contains(&columns)
                            || rows.iter().any(|row| row.len() != columns)
                        {
                            return Err("matrix literal requires a rectangular shape within the dimension limit".into());
                        }
                        for value in rows.iter().flatten() {
                            check_complex_literal(value)?;
                        }
                        T::Matrix(
                            Box::new(T::Complex),
                            Dimension::Fixed(rows.len() as u32),
                            Dimension::Fixed(columns as u32),
                        )
                    }
                    C::Pi | C::Euler => T::Real,
                    C::Zero(t) | C::One(t)
                        if t.scalar()
                            || matches!(
                                t,
                                T::Matrix(_, _, _)
                                    | T::HilbertSpace(_)
                                    | T::Vector(_, _)
                                    | T::LinearOperator(_, _)
                            ) =>
                    {
                        if matches!(c, C::One(_)) && !t.scalar() {
                            return Err("one only for scalars; use Identity for operators".into());
                        }
                        t.clone()
                    }
                    C::IdentityFunction(t) => T::Function(Box::new(t.clone()), Box::new(t.clone())),
                    C::Identity(t)
                        if matches!(t,T::Matrix(_,n,m) if n==m)
                            || matches!(t,T::LinearOperator(a,b) if a==b) =>
                    {
                        t.clone()
                    }
                    _ => return Err("undefined constant".into()),
                };
                t.validate(&self.variables)?;
                Ok(t)
            }
            Add(a, b) | Subtract(a, b) => {
                let t = same(a, b)?;
                if t.scalar()
                    || matches!(
                        t,
                        T::Vector(_, _)
                            | T::Matrix(_, _, _)
                            | T::Tensor(_, _)
                            | T::HilbertSpace(_)
                            | T::LinearOperator(_, _)
                    )
                {
                    Ok(t)
                } else {
                    Err("undefined addition".into())
                }
            }
            Multiply(a, b) => {
                let (x, y) = pair(a, b)?;
                if x == y && x.scalar() {
                    Ok(x)
                } else if x == T::Complex && matches!(y, T::HilbertSpace(_)) {
                    Ok(y)
                } else {
                    Err("undefined multiplication or coercion".into())
                }
            }
            Divide(a, b) => {
                let t = same(a, b)?;
                if !matches!(t, T::Rational | T::Real | T::Complex) {
                    return Err("division requires a field".into());
                }
                let zero = Constant(crate::ir::Constant::Zero(t.clone()));
                let needed = LogicalNot(Box::new(Equality(b.clone(), Box::new(zero))));
                let literal = matches!(&**b,Constant(crate::ir::Constant::Rational(n,d)) if *n!=0 && *d!=0)
                    || matches!(&**b, Constant(crate::ir::Constant::One(_)))
                    || (t == T::Real
                        && real_sign(b).is_some_and(|sign| sign != ExactOrdering::Equal));
                if !literal && !self.assumptions.contains(&needed) {
                    return Err("missing nonzero divisor premise".into());
                }
                Ok(t)
            }
            Power(a, b) => {
                let (x, y) = pair(a, b)?;
                if x.scalar() && y == T::Nat {
                    Ok(x)
                } else {
                    Err("power type".into())
                }
            }
            IntToRational(a) => {
                if self.infer(a)? != T::Int {
                    return Err("rational coercion requires an integer".into());
                }
                Ok(T::Rational)
            }
            FiniteSum(index, lower, upper, body) => {
                if pair(lower, upper)? != (T::Int, T::Int) {
                    return Err("finite sum requires integer bounds".into());
                }
                if !identifier(index) || self.variables.contains_key(index) {
                    return Err("invalid/shadowed finite-sum index".into());
                }
                let mut inner = self.clone();
                inner.variables.insert(index.clone(), T::Int);
                if inner.infer(body)? != T::Rational {
                    return Err("finite summand requires a rational value".into());
                }
                Ok(T::Rational)
            }
            DerivativeClaim(variable, function, derivative) => {
                let inner = self.calculus_scope(variable)?;
                if inner.infer(function)? != T::Real || inner.infer(derivative)? != T::Real {
                    return Err("derivative requires real-valued expressions".into());
                }
                Ok(T::Proposition)
            }
            IntervalIntegral(variable, lower, upper, body) => {
                if pair(lower, upper)? != (T::Real, T::Real) {
                    return Err("interval integral requires real endpoints".into());
                }
                let mut inner = self.calculus_scope(variable)?;
                inner.check_integral_domain(body, variable, [lower, upper])?;
                if inner.infer(body)? != T::Real {
                    return Err("interval integrand must be real-valued".into());
                }
                Ok(T::Real)
            }
            RealPower(a, b) => {
                if pair(a, b)? != (T::Real, T::Real) {
                    return Err("real power requires real operands".into());
                }
                if !self.positive_real(a) {
                    return Err("real power requires a positive base (or an explicit positive-base premise)".into());
                }
                Ok(T::Real)
            }
            Sqrt(a) | Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log10(a) => {
                if self.infer(a)? != T::Real {
                    return Err("real function requires a real argument".into());
                }
                let zero = || Box::new(Constant(crate::ir::Constant::Zero(T::Real)));
                match e {
                    Sqrt(_) => {
                        let nonnegative = match real_sign(a) {
                            Some(sign) => sign != ExactOrdering::Less,
                            None => self.assumptions.contains(&Inequality(zero(), a.clone())),
                        };
                        if !nonnegative {
                            return Err("square root requires a nonnegative argument".into());
                        }
                    }
                    Ln(_) | Log10(_) if !self.positive_real(a) => {
                        return Err("logarithm requires a positive argument (or an explicit positive-argument premise)".into());
                    }
                    Tan(_) => {
                        let cosine = Box::new(Cos(a.clone()));
                        let nonzero = |lhs, rhs| LogicalNot(Box::new(Equality(lhs, rhs)));
                        let defined = match as_scientific(a)
                            .and_then(|angle| scientific::cosine_nonzero(&angle).ok().flatten())
                        {
                            Some(known) => known,
                            None => {
                                self.assumptions.contains(&nonzero(cosine.clone(), zero()))
                                    || self.assumptions.contains(&nonzero(zero(), cosine))
                            }
                        };
                        if !defined {
                            return Err("tan requires nonzero cosine (or an explicit nonzero-cosine premise)".into());
                        }
                    }
                    _ => {}
                }
                Ok(T::Real)
            }
            Conjugate(a) => {
                if self.infer(a)? == T::Complex {
                    Ok(T::Complex)
                } else {
                    Err("conjugate type".into())
                }
            }
            Norm(a) => {
                if matches!(self.infer(a)?, T::Real | T::Complex | T::HilbertSpace(_)) {
                    Ok(T::Real)
                } else {
                    Err("undefined norm: use HilbertSpace for Euclidean norm".into())
                }
            }
            InnerProduct(a, b) => {
                let t = same(a, b)?;
                if matches!(t, T::HilbertSpace(_)) {
                    Ok(T::Complex)
                } else {
                    Err("inner product requires HilbertSpace".into())
                }
            }
            Adjoint(a) => match self.infer(a)? {
                T::Matrix(t, n, m) if matches!(*t, T::Real | T::Complex) => Ok(T::Matrix(t, m, n)),
                T::LinearOperator(a, b) => Ok(T::LinearOperator(b, a)),
                _ => Err("adjoint type".into()),
            },
            MatrixMultiply(a, b) => match pair(a, b)? {
                (T::Matrix(t, n, k), T::Matrix(u, l, m)) if t == u && k == l => {
                    Ok(T::Matrix(t, n, m))
                }
                (T::LinearOperator(a, b), T::LinearOperator(c, d)) if a == d => {
                    Ok(T::LinearOperator(c, b))
                }
                _ => Err("matrix product/operator domain mismatch".into()),
            },
            TensorProduct(a, b) => match pair(a, b)? {
                (T::Vector(t, n), T::Vector(u, m)) if t == u => Ok(T::Tensor(t, vec![n, m])),
                (T::Tensor(t, mut ns), T::Tensor(u, ms)) if t == u => {
                    ns.extend(ms);
                    Ok(T::Tensor(t, ns))
                }
                _ => Err("unsupported tensor product spaces".into()),
            },
            TensorIndex(a, indices) => match match self.infer(a)? {
                T::Vector(t, n) => T::Tensor(t, vec![n]),
                T::Matrix(t, n, m) => T::Tensor(t, vec![n, m]),
                t => t,
            } {
                T::Tensor(t, ds)
                    if ds.len() == indices.len()
                        && ds
                            .iter()
                            .zip(indices)
                            .all(|(d, i)| matches!(d,Dimension::Fixed(n) if i<n)) =>
                {
                    Ok(*t)
                }
                _ => Err("invalid tensor indices".into()),
            },
            Trace(a) => match self.infer(a)? {
                T::Matrix(t, n, m) if n == m => Ok(*t),
                T::DensityOperator(_) => Ok(T::Complex),
                _ => Err("trace requires square matrix".into()),
            },
            Equality(a, b) => {
                same(a, b)?;
                Ok(T::Proposition)
            }
            Inequality(a, b) => {
                let t = same(a, b)?;
                if matches!(t, T::Nat | T::Int | T::Rational | T::Real) {
                    Ok(T::Proposition)
                } else {
                    Err("unordered type".into())
                }
            }
            LogicalAnd(a, b) | LogicalOr(a, b) => {
                prop(a)?;
                prop(b)
            }
            Implies(a, b) => {
                prop(a)?;
                let mut ctx = self.clone();
                ctx.assumptions.push(*a.clone());
                if ctx.infer(b)? == T::Proposition {
                    Ok(T::Proposition)
                } else {
                    Err("implication conclusion".into())
                }
            }
            LogicalNot(a) => prop(a),
            ForAll(n, t, body) | Exists(n, t, body) => {
                if !identifier(n) || self.variables.contains_key(n) {
                    return Err("invalid/shadowed binder".into());
                }
                t.validate(&self.variables)?;
                let mut c = self.clone();
                c.variables.insert(n.clone(), t.clone());
                if c.infer(body)? == T::Proposition {
                    Ok(T::Proposition)
                } else {
                    Err("quantifier body".into())
                }
            }
            PositiveSemidefinite(a) | Hermitian(a) => {
                if matches!(self.infer(a)?,T::Matrix(t,n,m) if n==m && *t==T::Complex) {
                    Ok(T::Proposition)
                } else {
                    Err("matrix predicate type".into())
                }
            }
            Normalized(a) => {
                self.infer(&Norm(a.clone()))?;
                Ok(T::Proposition)
            }
            Unitary(a) => {
                if matches!(self.infer(a)?,T::Matrix(t,n,m) if n==m && *t==T::Complex)
                    || matches!(self.infer(a)?,T::LinearOperator(x,y) if x==y)
                {
                    Ok(T::Proposition)
                } else {
                    Err("unitary type".into())
                }
            }
            LinearMap(a) => {
                if matches!(self.infer(a)?, T::LinearOperator(_, _)) {
                    Ok(T::Proposition)
                } else {
                    Err("linearity requires typed linear operator".into())
                }
            }
            Update(state, key, value) => match self.infer(state)? {
                T::Function(a, b) if self.infer(key)? == *a && self.infer(value)? == *b => {
                    Ok(T::Function(a, b))
                }
                _ => Err("update domain/value mismatch".into()),
            },
            Apply(f, x) | StateTransition(f, x) => match pair(f, x)? {
                (T::Function(a, b) | T::LinearOperator(a, b), t) if *a == t => Ok(*b),
                _ => Err("application domain mismatch".into()),
            },
        }
    }
}
/// Canonical JSON retains ordered premises and syntax; it never rewrites a theorem.
pub fn normalized(e: &MathExpr) -> Result<String, String> {
    fn norm(e: &mut serde_json::Value) -> Result<(), String> {
        match e {
            serde_json::Value::Object(m) => {
                if let Some(serde_json::Value::Array(ns)) = m.get_mut("Rational") {
                    let n = ns[0].as_i64().ok_or("rational numerator")?;
                    let d = ns[1].as_u64().ok_or("rational denominator")?;
                    if d == 0 {
                        return Err("zero denominator".into());
                    }
                    let mut a = n.unsigned_abs();
                    let mut b = d;
                    while b != 0 {
                        let r = a % b;
                        a = b;
                        b = r;
                    }
                    ns[0] = serde_json::json!((n as i128 / a as i128) as i64);
                    ns[1] = serde_json::json!(d / a);
                }
                for v in m.values_mut() {
                    norm(v)?;
                }
            }
            serde_json::Value::Array(xs) => {
                for x in xs {
                    norm(x)?
                }
            }
            _ => {}
        }
        Ok(())
    }
    let mut v = serde_json::to_value(e).map_err(|e| e.to_string())?;
    norm(&mut v)?;
    serde_json::to_string(&v).map_err(|e| e.to_string())
}
