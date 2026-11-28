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
    let id = format!("dsn-{}", mathlang_verification::hash(&goal));
    Ok(ProofObligation {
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
    })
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

fn split_top<'a, 'b>(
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

fn enclosed(source: &str) -> Result<Option<(&str, &str)>> {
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
            let domain = match domain.trim() {
                r"\mathbb{N}" => Type::Nat,
                r"\mathbb{Z}" => Type::Int,
                r"\mathbb{Q}" => Type::Rational,
                r"\mathbb{R}" => Type::Real,
                r"\mathbb{C}" => Type::Complex,
                _ => return Err(semantic("unsupported quantifier domain")),
            };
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
    let (a, op, b) = split_top(
        source,
        &[
            r"\leq", r"\geq", r"\neq", r"\le", r"\ge", r"\ne", "<=", ">=", "!=", "=", "<", ">",
        ],
    )?
    .ok_or_else(|| syntax("expected a comparison in proposition"))?;
    let left = parse_dsn_expression(a).map_err(syntax)?;
    let right = parse_dsn_expression(b).map_err(syntax)?;
    let mut domain = None;
    let rational = infer(&left, scope, &mut domain)? | infer(&right, scope, &mut domain)?;
    let domain = domain.unwrap_or(if rational { Type::Rational } else { Type::Int });
    let left = Box::new(lower(&left, &domain));
    let right = Box::new(lower(&right, &domain));
    Ok(match op {
        "=" => Expr::Equality(left, right),
        r"\ne" | r"\neq" | "!=" => Expr::LogicalNot(Box::new(Expr::Equality(left, right))),
        r"\le" | r"\leq" | "<=" => Expr::Inequality(left, right),
        r"\ge" | r"\geq" | ">=" => Expr::Inequality(right, left),
        "<" => Expr::LogicalNot(Box::new(Expr::Inequality(right, left))),
        _ => Expr::LogicalNot(Box::new(Expr::Inequality(left, right))),
    })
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

fn lower(expr: &Algebra, ty: &Type) -> Expr {
    use Algebra::*;
    let binary = |a: &Algebra, b: &Algebra, op: fn(Box<Expr>, Box<Expr>) -> Expr| {
        op(Box::new(lower(a, ty)), Box::new(lower(b, ty)))
    };
    match expr {
        Constant(n) => numeral(*n, ty),
        Variable => Expr::var("x"),
        NamedVariable(name) => Expr::var(name),
        Add(a, b) => binary(a, b, Expr::Add),
        Subtract(a, b) => {
            if let (Constant(0), Constant(n)) = (&**a, &**b) {
                if let Some(n) = n.checked_neg() {
                    return numeral(n, ty);
                }
            }
            binary(a, b, Expr::Subtract)
        }
        Multiply(a, b) => binary(a, b, Expr::Multiply),
        Divide(a, b) => binary(a, b, Expr::Divide),
        Square(a) | Power(a, _) => {
            let n = if let Power(_, n) = expr { *n } else { 2 };
            Expr::Power(
                Box::new(lower(a, ty)),
                Box::new(Expr::Constant(self::Constant::Natural(n.into()))),
            )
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
