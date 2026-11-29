use crate::{Error, Result};
use mathlang_mirp::{intent::AlgebraExpression as Algebra, pif::parse_dsn_expression};
use mathlang_verification::{
    ir::{identifier, Constant, Context, MathExpr as Expr, MathType as Type},
    proof::{FormalStatus, ProofKind, ProofObligation},
};
use std::collections::BTreeMap;

type Scope = BTreeMap<String, Type>;

pub(crate) fn obligation(source: &str) -> Result<ProofObligation> {
    if source.len() > 8192 {
        return Err(Error::new(6, "DSN proposition exceeds 8192 bytes"));
    }
    let goal = proposition(source, &Scope::new(), 0)?;
    Ok(from_goal(goal))
}

pub(crate) fn from_goal(goal: Expr) -> ProofObligation {
    let id = format!("dsn-{}", mathlang_verification::hash(&goal));
    ProofObligation {
        id,
        model_id: "DSN-Notation".into(),
        model_revision: 1,
        goal,
        context: Context::default(),
        assumptions: vec![],
        required_lemmas: vec![],
        dependencies: vec![],
        kind: ProofKind::Construction,
        verification_method: "Lean".into(),
        proof_status: FormalStatus::Unknown,
        evidence_refs: vec![],
    }
}

fn syntax(message: impl ToString) -> Error {
    Error::new(2, message)
}
fn semantic(message: impl ToString) -> Error {
    Error::new(3, message)
}

fn has_token(source: &str, token: &str) -> bool {
    source.strip_prefix(token).is_some_and(|tail| {
        !token.starts_with('\\')
            || !token.ends_with(|c: char| c.is_ascii_alphabetic())
            || !tail.starts_with(|c: char| c.is_ascii_alphabetic())
    })
}

pub(super) fn split_top<'a, 'b>(
    source: &'a str,
    tokens: &[&'b str],
) -> Result<Option<(&'a str, &'b str, &'a str)>> {
    let mut stack = Vec::new();
    for (i, ch) in source.char_indices() {
        if stack.is_empty() {
            if let Some(token) = tokens.iter().find(|token| has_token(&source[i..], token)) {
                return Ok(Some((&source[..i], *token, &source[i + token.len()..])));
            }
        }
        match ch {
            '(' => stack.push(')'),
            '{' => stack.push('}'),
            ')' | '}' if stack.pop() != Some(ch) => {
                return Err(syntax("mismatched formula delimiter"))
            }
            _ => {}
        }
    }
    if stack.is_empty() {
        Ok(None)
    } else {
        Err(syntax("unclosed formula delimiter"))
    }
}

pub(super) fn enclosed(source: &str) -> Result<Option<(&str, &str)>> {
    let (open, close) = match source.chars().next() {
        Some('(') => ('(', ")"),
        Some('{') => ('{', "}"),
        _ => return Ok(None),
    };
    let Some((inside, _, tail)) = split_top(&source[open.len_utf8()..], &[close])? else {
        return Err(syntax("unclosed proposition group"));
    };
    Ok(Some((inside, tail.trim())))
}

fn connective<'a, 'b>(source: &'a str, tokens: &[&'b str]) -> Result<Option<(&'a str, &'a str)>> {
    let candidates: Vec<_> = tokens
        .iter()
        .copied()
        .chain([r"\forall", r"\exists"])
        .collect();
    let mut rest = source;
    while let Some((left, token, right)) = split_top(rest, &candidates)? {
        if tokens.contains(&token) {
            let end = source.len() - rest.len() + left.len();
            return Ok(Some((&source[..end], right)));
        }
        let (_, _, body) = split_top(right, &[","])?
            .ok_or_else(|| syntax("expected ',' after quantified variable declaration"))?;
        let body = body.trim();
        if !body.starts_with('{') {
            return Ok(None);
        }
        let Some((_, tail)) = enclosed(body)? else {
            return Err(syntax("expected a quantified body"));
        };
        rest = tail;
    }
    Ok(None)
}

fn proposition(source: &str, scope: &Scope, depth: usize) -> Result<Expr> {
    if depth > 64 {
        return Err(Error::new(6, "DSN proposition nesting exceeds 64 levels"));
    }
    let source = source.trim();
    let nested = |text| proposition(text, scope, depth + 1);
    if let Some((inside, "")) = enclosed(source)? {
        return nested(inside);
    }

    if let Some(token) = [r"\forall", r"\exists"]
        .into_iter()
        .find(|token| has_token(source, token))
    {
        let rest = &source[token.len()..];
        let (declaration, _, body) = split_top(rest, &[","])?
            .ok_or_else(|| syntax("expected ',' after quantified variable declaration"))?;
        let body = body.trim();
        // A braced body may end before a connective. An unbraced body extends to the group boundary.
        if !body.starts_with('{') || matches!(enclosed(body)?, Some((_, ""))) {
            let (name, _, domain) = split_top(declaration, &[":", r"\in"])?
                .ok_or_else(|| syntax("expected quantified variable and domain"))?;
            let name = name.trim();
            if !identifier(name) || scope.contains_key(name) {
                return Err(semantic("invalid or shadowed quantifier binder"));
            }
            let domain = crate::matrix_input::domain(domain, scope)?;
            let mut inner = scope.clone();
            inner.insert(name.into(), domain.clone());
            let goal = Box::new(proposition(body, &inner, depth + 1)?);
            return Ok(if token == r"\forall" {
                Expr::ForAll(name.into(), domain, goal)
            } else {
                Expr::Exists(name.into(), domain, goal)
            });
        }
    }

    for (tokens, constructor) in [
        (
            &[r"\implies", r"\Rightarrow"][..],
            Expr::Implies as fn(Box<Expr>, Box<Expr>) -> Expr,
        ),
        (&[r"\lor"][..], Expr::LogicalOr),
        (&[r"\land"][..], Expr::LogicalAnd),
    ] {
        if let Some((left, right)) = connective(source, tokens)? {
            return Ok(constructor(
                Box::new(nested(left)?),
                Box::new(nested(right)?),
            ));
        }
    }
    if has_token(source, r"\neg") {
        return Ok(Expr::LogicalNot(Box::new(nested(
            &source[r"\neg".len()..],
        )?)));
    }
    if has_token(source, r"\int") || source.starts_with(r"\frac{d}") {
        let expr = calculus(source, None)?;
        return if matches!(expr, Expr::Equality(..) | Expr::DerivativeClaim(..)) {
            Ok(expr)
        } else {
            Err(syntax("expected an equality after the interval integral"))
        };
    }
    if has_token(source, r"\sum") {
        let expr = finite_sum(source, scope)?;
        return if matches!(expr, Expr::Equality(..)) {
            Ok(expr)
        } else {
            Err(syntax("expected an equality after finite sum"))
        };
    }
    let (a, op, b) = split_top(
        source,
        &[
            r"\leq", r"\geq", r"\neq", r"\le", r"\ge", r"\ne", "<=", ">=", "!=", "=", "<", ">",
        ],
    )?
    .ok_or_else(|| syntax("expected a comparison in proposition"))?;
    let names: Vec<_> = scope.keys().map(String::as_str).collect();
    use mathlang_mirp::algebra::scientific;
    let (left, right) = if crate::matrix_input::uses_matrix_notation(source, scope) {
        matrix_comparison(a, b, scope)?
    } else if scientific::uses_scientific_in_variables(source, &names) {
        let parse = |input| {
            scientific::parse_with_variables(input, &names)
                .map(|expr| mathlang_verification::ir::from_scientific(&expr))
                .map_err(syntax)
        };
        (parse(a)?, parse(b)?)
    } else if source.contains(r"\sqrt") {
        return crate::notation::parse_exact(source).map(|input| input.math_ir());
    } else {
        let left = parse_dsn_expression(a).map_err(syntax)?;
        let right = parse_dsn_expression(b).map_err(syntax)?;
        let mut domain = None;
        let rational = infer(&left, scope, &mut domain)? | infer(&right, scope, &mut domain)?;
        let domain = domain.unwrap_or(if rational { Type::Rational } else { Type::Int });
        (lower(&left, &domain)?, lower(&right, &domain)?)
    };
    let (left, right) = (Box::new(left), Box::new(right));
    Ok(match op {
        "=" => Expr::Equality(left, right),
        r"\ne" | r"\neq" | "!=" => Expr::LogicalNot(Box::new(Expr::Equality(left, right))),
        r"\le" | r"\leq" | "<=" => Expr::Inequality(left, right),
        r"\ge" | r"\geq" | ">=" => Expr::Inequality(right, left),
        "<" => Expr::LogicalNot(Box::new(Expr::Inequality(right, left))),
        _ => Expr::LogicalNot(Box::new(Expr::Inequality(left, right))),
    })
}

fn matrix_comparison(left: &str, right: &str, scope: &Scope) -> Result<(Expr, Expr)> {
    use crate::matrix_input;
    let context = Context {
        variables: scope.clone(),
        ..Context::default()
    };
    let is_structured = |source: &str| matrix_input::uses_matrix_notation(source, scope);
    let scalar = |source: &str, ty: &Type| {
        if scope.contains_key(source.trim()) {
            Ok(Expr::var(source.trim()))
        } else if ty == &Type::Complex {
            let source = source.trim();
            let value =
                matrix_input::complex(source.strip_suffix(r"_{\mathbb{C}}").unwrap_or(source))?;
            let natural = |n| mathlang_mirp::exact::ExactRational::new(n, 1);
            let constant = if value.imaginary == natural(0) && value.real == natural(0) {
                Constant::Zero(Type::Complex)
            } else if value.imaginary == natural(0) && value.real == natural(1) {
                Constant::One(Type::Complex)
            } else {
                Constant::ComplexLiteral(value)
            };
            Ok(Expr::Constant(constant))
        } else if ty.scalar() {
            lower(&parse_dsn_expression(source).map_err(syntax)?, ty)
        } else {
            Err(semantic("expected a vector or matrix of matching type"))
        }
    };
    match (is_structured(left), is_structured(right)) {
        (true, true) => Ok((matrix_input::term(left)?, matrix_input::term(right)?)),
        (true, false) => {
            let left = matrix_input::term(left)?;
            let ty = context.infer(&left).map_err(semantic)?;
            Ok((left, scalar(right, &ty)?))
        }
        (false, true) => {
            let right = matrix_input::term(right)?;
            let ty = context.infer(&right).map_err(semantic)?;
            Ok((scalar(left, &ty)?, right))
        }
        _ => Err(syntax("expected a vector or matrix expression")),
    }
}

fn infer(expr: &Algebra, scope: &Scope, domain: &mut Option<Type>) -> Result<bool> {
    match expr {
        Algebra::Constant(_) => Ok(false),
        Algebra::Variable | Algebra::NamedVariable(_) => {
            let name = if let Algebra::NamedVariable(name) = expr {
                name.as_str()
            } else {
                "x"
            };
            let ty = scope
                .get(name)
                .ok_or_else(|| semantic(format!("unbound variable {name}")))?;
            if domain.as_ref().is_some_and(|known| known != ty) {
                return Err(semantic("mixed scalar types in comparison"));
            }
            *domain = Some(ty.clone());
            Ok(false)
        }
        Algebra::Square(a) | Algebra::Power(a, _) => infer(a, scope, domain),
        Algebra::Add(a, b)
        | Algebra::Subtract(a, b)
        | Algebra::Multiply(a, b)
        | Algebra::Divide(a, b) => Ok(infer(a, scope, domain)?
            | infer(b, scope, domain)?
            | matches!(expr, Algebra::Divide(..))),
    }
}

pub(crate) fn calculus(
    source: &str,
    computed_derivative: Option<mathlang_mirp::algebra::scientific::Expr>,
) -> Result<Expr> {
    use mathlang_mirp::algebra::CalculusInput;
    use mathlang_verification::ir::from_scientific;
    let diagnostic = |message: String| {
        if message.starts_with("INPUT_SYNTAX:") {
            syntax(message)
        } else {
            semantic(message)
        }
    };
    let input = CalculusInput::parse(source).map_err(diagnostic)?;
    let expression = input.expression().map_err(diagnostic)?;
    let expected = input.expected_expression().map_err(diagnostic)?;
    if input.is_derivative() {
        let derivative = expected
            .or(computed_derivative)
            .ok_or_else(|| syntax("expected an equality after the derivative"))?;
        return Ok(Expr::DerivativeClaim(
            input.variable,
            Box::new(from_scientific(&expression)),
            Box::new(from_scientific(&derivative)),
        ));
    }
    let [lower, upper] = input
        .endpoints()
        .map_err(diagnostic)?
        .ok_or_else(|| syntax("two endpoints are required for the interval integral"))?;
    let integral = Expr::IntervalIntegral(
        input.variable,
        Box::new(from_scientific(&lower)),
        Box::new(from_scientific(&upper)),
        Box::new(from_scientific(&expression)),
    );
    Ok(match expected {
        Some(value) => Expr::eq(integral, from_scientific(&value)),
        None => integral,
    })
}

pub(crate) fn antiderivative(
    source: &str,
    answer: &mathlang_mirp::algebra::AlgebraAnswer,
) -> Result<ProofObligation> {
    use mathlang_mirp::algebra::{polynomial_antiderivative_value, AlgebraAnswer, CalculusInput};
    use mathlang_verification::ir::from_scientific;
    let goal = match answer {
        AlgebraAnswer::ScientificIntegral { result } if result.definite.is_none() => {
            Expr::DerivativeClaim(
                result.variable.clone(),
                Box::new(from_scientific(&result.primitive)),
                Box::new(from_scientific(&result.integrand)),
            )
        }
        AlgebraAnswer::Antiderivative { variable, .. } => {
            let input = CalculusInput::parse(source).map_err(semantic)?;
            let integrand = input.expression().map_err(semantic)?;
            let primitive = polynomial_antiderivative_value(answer)
                .map_err(semantic)?
                .ok_or_else(|| semantic("missing polynomial antiderivative"))?;
            Expr::DerivativeClaim(
                variable.clone(),
                Box::new(from_scientific(&primitive)),
                Box::new(from_scientific(&integrand)),
            )
        }
        _ => return Err(semantic("expected a calculated antiderivative")),
    };
    let obligation = from_goal(goal);
    obligation.validate().map_err(semantic)?;
    Ok(obligation)
}

pub(crate) fn finite_sum(source: &str, scope: &Scope) -> Result<Expr> {
    use mathlang_mirp::algebra::FiniteSumInput;
    use mathlang_mirp::exact::ExactRational;
    let input = FiniteSumInput::parse(source).map_err(|error| {
        if error.starts_with("INPUT_SYNTAX:") {
            syntax(error)
        } else {
            semantic(error)
        }
    })?;
    if scope.contains_key(&input.variable) {
        return Err(semantic("invalid/shadowed finite-sum index"));
    }
    let rational = |value: ExactRational| {
        let n = value.numerator.parse().map_err(semantic)?;
        let d = value.denominator.parse().map_err(semantic)?;
        Ok(Expr::Constant(Constant::Rational(n, d)))
    };
    let variable = |name: &str, scope: &Scope, target: &Type| {
        if let Some(value) = input.binding(name) {
            return if target == &Type::Int {
                let n = value.numerator.parse().map_err(semantic)?;
                if value.denominator != "1" {
                    return Err(semantic("sum bounds require integer bindings"));
                }
                Ok(numeral(n, target))
            } else {
                rational(value)
            };
        }
        let ty = scope
            .get(name)
            .ok_or_else(|| semantic(format!("unbound variable {name}")))?;
        match (ty, target) {
            (Type::Int, Type::Rational) => Ok(Expr::IntToRational(Box::new(Expr::var(name)))),
            (ty, target) if ty == target => Ok(Expr::var(name)),
            _ => Err(semantic(format!(
                "finite-sum variable {name} has an incompatible type"
            ))),
        }
    };
    let bound = |bound: &Algebra| match input.closed_bound(bound).map_err(semantic)? {
        Some(value) => Ok(numeral(value, &Type::Int)),
        None => lower_mapped(
            bound,
            &Type::Int,
            &|name| variable(name, scope, &Type::Int),
            &|_| Ok(None),
        ),
    };
    let lower_bound = bound(&input.lower)?;
    let upper_bound = bound(&input.upper)?;
    let mut body_scope = scope.clone();
    body_scope.insert(input.variable.clone(), Type::Int);
    let lower_rational = |expr, scope: &Scope| {
        lower_mapped(
            expr,
            &Type::Rational,
            &|name| variable(name, scope, &Type::Rational),
            &|denominator| {
                input
                    .closed_rational(denominator)
                    .map_err(semantic)?
                    .map(rational)
                    .transpose()
            },
        )
    };
    let sum = Expr::FiniteSum(
        input.variable.clone(),
        Box::new(lower_bound),
        Box::new(upper_bound),
        Box::new(lower_rational(&input.body, &body_scope)?),
    );
    match input.expected.as_ref() {
        Some(rhs) => Ok(Expr::eq(sum, lower_rational(rhs, scope)?)),
        None => Ok(sum),
    }
}

fn lower(expr: &Algebra, ty: &Type) -> Result<Expr> {
    lower_mapped(expr, ty, &|name| Ok(Expr::var(name)), &|_| Ok(None))
}

fn lower_mapped(
    expr: &Algebra,
    ty: &Type,
    variable: &impl Fn(&str) -> Result<Expr>,
    divisor: &impl Fn(&Algebra) -> Result<Option<Expr>>,
) -> Result<Expr> {
    use Algebra::*;
    let child = |item| lower_mapped(item, ty, variable, divisor).map(Box::new);
    let binary = |a, b, op: fn(Box<Expr>, Box<Expr>) -> Expr| Ok(op(child(a)?, child(b)?));
    match expr {
        Constant(n) => Ok(numeral(*n, ty)),
        Variable => variable("x"),
        NamedVariable(name) => variable(name),
        Add(a, b) => binary(a, b, Expr::Add),
        Subtract(a, b) => {
            if let (Constant(0), Constant(n)) = (&**a, &**b) {
                if let Some(n) = n.checked_neg() {
                    return Ok(numeral(n, ty));
                }
            }
            binary(a, b, Expr::Subtract)
        }
        Multiply(a, b) => binary(a, b, Expr::Multiply),
        Divide(a, b) => {
            let b = match divisor(b)? {
                Some(value) => Box::new(value),
                None => child(b)?,
            };
            Ok(Expr::Divide(child(a)?, b))
        }
        Square(a) | Power(a, _) => {
            let n = if let Power(_, n) = expr { *n } else { 2 };
            Ok(Expr::Power(
                child(a)?,
                Box::new(Expr::Constant(self::Constant::Natural(n.into()))),
            ))
        }
    }
}

fn numeral(n: i64, ty: &Type) -> Expr {
    let atom = |c| Expr::Constant(c);
    let zero = || atom(Constant::Zero(ty.clone()));
    let one = || atom(Constant::One(ty.clone()));
    if n == 0 {
        return zero();
    }
    if n == 1 {
        return one();
    }
    match ty {
        Type::Int => atom(Constant::Integer(n)),
        Type::Rational => atom(Constant::Rational(n, 1)),
        Type::Nat if n < 0 => Expr::Subtract(
            Box::new(zero()),
            Box::new(atom(Constant::Natural(n.unsigned_abs()))),
        ),
        Type::Nat => atom(Constant::Natural(n as u64)),
        _ => {
            let mut value = one();
            let magnitude = n.unsigned_abs();
            for index in (0..(63 - magnitude.leading_zeros())).rev() {
                let two = Expr::Add(Box::new(one()), Box::new(one()));
                value = Expr::Multiply(Box::new(value), Box::new(two));
                if magnitude & (1 << index) != 0 {
                    value = Expr::Add(Box::new(value), Box::new(one()));
                }
            }
            if n < 0 {
                Expr::Subtract(Box::new(zero()), Box::new(value))
            } else {
                value
            }
        }
    }
}
