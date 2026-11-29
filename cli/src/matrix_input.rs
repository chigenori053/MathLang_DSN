use crate::{formula_input::enclosed, formula_input::split_top, Error, Result};
use mathlang_mirp::{
    exact::ExactRational,
    quantum::{ExactComplex, MAX_DIMENSION},
};
use mathlang_verification::ir::{identifier, Constant, Dimension, MathExpr as Expr, MathType};
use std::collections::BTreeMap;

type Scope = BTreeMap<String, MathType>;

const MATRIX: &str = r"\begin{bmatrix}";
const VECTOR: &str = r"\begin{pmatrix}";
const TRACE: &str = r"\operatorname{Tr}";

pub(crate) fn uses_matrix_notation(source: &str, scope: &Scope) -> bool {
    [MATRIX, VECTOR, TRACE, "Tr(", "Tr (", r"\dagger", "†"]
        .iter()
        .any(|marker| source.contains(marker))
        || source
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|name| {
                matches!(
                    scope.get(name),
                    Some(MathType::Vector(..) | MathType::Matrix(..))
                )
            })
}

pub(crate) fn domain(source: &str, scope: &Scope) -> Result<MathType> {
    use MathType::*;
    let (base, dimensions) = source
        .trim()
        .split_once("^{")
        .map_or((source.trim(), None), |(base, dimensions)| {
            (base.trim(), Some(dimensions))
        });
    let scalar = match base {
        r"\mathbb{N}" => Nat,
        r"\mathbb{Z}" => Int,
        r"\mathbb{Q}" => Rational,
        r"\mathbb{R}" => Real,
        r"\mathbb{C}" => Complex,
        _ => return Err(Error::new(3, "unsupported quantifier domain")),
    };
    let Some(dimensions) = dimensions else {
        return Ok(scalar);
    };
    let dimensions = dimensions
        .strip_suffix('}')
        .ok_or_else(|| Error::new(2, "expected braced dimensions"))?;
    let dimension = |text: &str| {
        let text = text.trim();
        if let Ok(size @ 1..) = text.parse::<u32>() {
            Ok(Dimension::Fixed(size))
        } else if scope.get(text) == Some(&Nat) {
            Ok(Dimension::Symbol(text.into()))
        } else {
            Err(Error::new(
                3,
                "dimension must be positive or a declared natural number",
            ))
        }
    };
    if let Some((rows, columns)) = dimensions
        .split_once(r"\times")
        .or_else(|| dimensions.split_once('×'))
    {
        Ok(Matrix(
            Box::new(scalar),
            dimension(rows)?,
            dimension(columns)?,
        ))
    } else {
        Ok(Vector(Box::new(scalar), dimension(dimensions)?))
    }
}

fn rational(source: &str) -> Result<ExactRational> {
    let negative = source.starts_with('-');
    let value = source.strip_prefix(['-', '+']).unwrap_or(source);
    let (n, d) = if let Some(fraction) = value
        .strip_prefix(r"\frac{")
        .and_then(|tail| tail.strip_suffix('}'))
    {
        fraction
            .split_once("}{")
            .ok_or_else(|| Error::new(2, "expected a numerator and denominator"))?
    } else {
        value.split_once('/').unwrap_or((value, "1"))
    };
    let numerator = match (negative, n.strip_prefix('-')) {
        (true, Some(unsigned)) => unsigned.into(),
        (true, None) => format!("-{n}"),
        (false, _) => n.into(),
    };
    ExactRational {
        numerator,
        denominator: d.into(),
    }
    .normalized()
    .map_err(|e| Error::new(3, e))
}

pub(crate) fn complex(source: &str) -> Result<ExactComplex> {
    let source: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(coefficient) = source.strip_suffix('i') else {
        return Ok(ExactComplex {
            real: rational(&source)?,
            imaginary: ExactRational::new(0, 1),
        });
    };
    let coefficient = coefficient
        .strip_suffix(r"\cdot")
        .or_else(|| coefficient.strip_suffix('*'))
        .unwrap_or(coefficient);
    let offset = usize::from(coefficient.starts_with(['+', '-']));
    let (real, imaginary) = match split_top(&coefficient[offset..], &["+", "-"])? {
        Some((before, _, _)) => {
            let end = offset + before.len();
            (rational(&coefficient[..end])?, &coefficient[end..])
        }
        None => (ExactRational::new(0, 1), coefficient),
    };
    let imaginary = match imaginary {
        "" | "+" => ExactRational::new(1, 1),
        "-" => ExactRational::new(-1, 1),
        text => rational(text)?,
    };
    Ok(ExactComplex { real, imaginary })
}

fn literal<'a>(source: &'a str, end: &str, vector: bool) -> Result<(Expr, &'a str)> {
    let (body, rest) = source
        .split_once(end)
        .ok_or_else(|| Error::new(2, "unclosed matrix or vector literal"))?;
    let rows: Vec<Vec<_>> = body
        .split(r"\\")
        .take(MAX_DIMENSION + 1)
        .map(|row| {
            row.split('&')
                .take(MAX_DIMENSION + 1)
                .map(complex)
                .collect()
        })
        .collect::<Result<_>>()?;
    let value = if vector {
        if !rows.iter().all(|row| row.len() == 1) {
            return Err(Error::new(3, "vector literal requires a single column"));
        }
        Constant::VectorLiteral(rows.into_iter().flatten().collect())
    } else {
        Constant::MatrixLiteral(rows)
    };
    Ok((Expr::Constant(value), rest))
}

pub(crate) fn term(source: &str) -> Result<Expr> {
    fn parse(source: &str, depth: usize) -> Result<Expr> {
        if depth > 64 {
            return Err(Error::new(6, "matrix expression nesting exceeds 64 levels"));
        }
        fn factor(source: &str, depth: usize) -> Result<(Expr, &str)> {
            let source = source.trim_start();
            let trace = source.strip_prefix(TRACE).or_else(|| {
                source
                    .strip_prefix("Tr")
                    .filter(|s| s.trim_start().starts_with('('))
            });
            let (mut expr, mut rest) = if let Some(trace) = trace {
                let (inner, rest) = enclosed(trace.trim_start())?
                    .ok_or_else(|| Error::new(2, "expected a group after Tr"))?;
                (Expr::Trace(Box::new(parse(inner, depth + 1)?)), rest)
            } else if let Some(matrix) = source.strip_prefix(MATRIX) {
                literal(matrix, r"\end{bmatrix}", false)?
            } else if let Some(vector) = source.strip_prefix(VECTOR) {
                literal(vector, r"\end{pmatrix}", true)?
            } else if let Some((inside, rest)) = enclosed(source)? {
                (parse(inside, depth + 1)?, rest)
            } else {
                let wrapped = source.strip_prefix(r"\mathrm");
                let (name, rest) = if let Some(wrapped) = wrapped {
                    enclosed(wrapped)?
                        .ok_or_else(|| Error::new(2, "expected an identifier after \\mathrm"))?
                } else {
                    let end = source
                        .bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                        .count();
                    source.split_at(end)
                };
                if !identifier(name) {
                    return Err(Error::new(2, "expected a vector, matrix or variable"));
                }
                (Expr::var(name), rest)
            };
            for _ in 0..64 {
                let remaining = rest.trim_start();
                let Some(tail) = [r"^{\dagger}", r"^\dagger", "†"]
                    .into_iter()
                    .find_map(|suffix| remaining.strip_prefix(suffix))
                else {
                    return Ok((expr, remaining));
                };
                expr = Expr::Adjoint(Box::new(expr));
                rest = tail;
            }
            Err(Error::new(6, "too many adjoints"))
        }
        let (mut expr, mut rest) = factor(source, depth)?;
        for _ in 0..64 {
            if rest.is_empty() {
                return Ok(expr);
            }
            let tail = [r"\cdot", "*"]
                .into_iter()
                .find_map(|operator| rest.strip_prefix(operator))
                .ok_or_else(|| Error::new(2, "expected a matrix product or end of expression"))?;
            let (right, tail) = factor(tail, depth)?;
            expr = Expr::MatrixMultiply(Box::new(expr), Box::new(right));
            rest = tail;
        }
        Err(Error::new(6, "too many matrix factors"))
    }
    parse(source, 0)
}
