use mathlang_verification::ir::{Constant, Dimension, MathExpr, MathType};

pub(crate) fn render(expr: &MathExpr) -> String {
    use MathExpr::*;
    let binary =
        |a: &MathExpr, op: &str, b: &MathExpr| format!("({} {op} {})", render(a), render(b));
    let unary = |name: &str, a: &MathExpr| format!(r"\operatorname{{{name}}}({})", render(a));
    match expr {
        Constant(value) => constant(value),
        Variable(name) => identifier(name),
        Add(a, b) => binary(a, "+", b),
        Subtract(a, b) => binary(a, "-", b),
        Multiply(a, b) => binary(a, r"\cdot", b),
        Divide(a, b) => format!(r"\frac{{{}}}{{{}}}", render(a), render(b)),
        Power(a, b) => format!("({})^{{{}}}", render(a), render(b)),
        IntToRational(a) => render(a),
        FiniteSum(index, lower, upper, body) => format!(
            r"\sum_{{{}={}}}^{{{}}}{{{}}}",
            identifier(index),
            render(lower),
            render(upper),
            render(body)
        ),
        DerivativeClaim(variable, function, derivative) => format!(
            r"\frac{{d}}{{d{}}}{{{}}} = {}",
            identifier(variable),
            render(function),
            render(derivative)
        ),
        IntervalIntegral(variable, lower, upper, body) => format!(
            r"\int_{{{}}}^{{{}}}{{{}}}\,d{}",
            render(lower),
            render(upper),
            render(body),
            identifier(variable)
        ),
        RealPower(a, b) => format!("({})^{{{}}}", render(a), render(b)),
        Sin(a) => format!(r"\sin({})", render(a)),
        Cos(a) => format!(r"\cos({})", render(a)),
        Tan(a) => format!(r"\tan({})", render(a)),
        Exp(a) => format!(r"\exp({})", render(a)),
        Ln(a) => format!(r"\ln({})", render(a)),
        Log10(a) => format!(r"\log({})", render(a)),
        Sqrt(a) => format!(r"\sqrt{{{}}}", render(a)),
        Conjugate(a) => format!(r"\overline{{{}}}", render(a)),
        Norm(a) => format!(r"\|{}\|", render(a)),
        InnerProduct(a, b) => format!(r"\langle {}, {} \rangle", render(a), render(b)),
        MatrixMultiply(a, b) => binary(a, r"\cdot", b),
        Adjoint(a) => format!(r"({})^{{\dagger}}", render(a)),
        TensorProduct(a, b) => binary(a, r"\otimes", b),
        Trace(a) => unary("Tr", a),
        Equality(a, b) => binary(a, "=", b),
        Inequality(a, b) => binary(a, r"\le", b),
        LogicalAnd(a, b) => binary(a, r"\land", b),
        LogicalOr(a, b) => binary(a, r"\lor", b),
        LogicalNot(a) => format!(r"\neg ({})", render(a)),
        Implies(a, b) => binary(a, r"\implies", b),
        ForAll(name, ty, body) | Exists(name, ty, body) => {
            let quantifier = if matches!(expr, ForAll(..)) {
                r"\forall"
            } else {
                r"\exists"
            };
            format!(
                r"({quantifier} {} : {},\; {})",
                identifier(name),
                math_type(ty),
                render(body)
            )
        }
        PositiveSemidefinite(a) => format!(r"({} \succeq 0)", render(a)),
        Normalized(a) => unary("Normalized", a),
        Unitary(a) => unary("Unitary", a),
        Hermitian(a) => unary("Hermitian", a),
        LinearMap(a) => unary("Linear", a),
        StateTransition(f, x) | Apply(f, x) => format!("{}({})", render(f), render(x)),
        TensorIndex(a, indices) => {
            let indices = indices
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            format!("({})_{{{indices}}}", render(a))
        }
        Update(a, key, value) => format!(
            r"\operatorname{{Update}}({}, {}, {})",
            render(a),
            render(key),
            render(value)
        ),
    }
}

pub(crate) fn identifier(value: &str) -> String {
    // MathIR identifiers may contain underscores; escape them as literal name characters.
    format!(
        r"\mathrm{{{}}}",
        value
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_string()
                } else if c == '_' {
                    r"\_".into()
                } else {
                    format!(r"\char{}", u32::from(c))
                }
            })
            .collect::<String>()
    )
}

fn constant(value: &Constant) -> String {
    match value {
        Constant::Bool(b) => if *b {
            r"\mathrm{true}"
        } else {
            r"\mathrm{false}"
        }
        .into(),
        Constant::Pi => r"\pi".into(),
        Constant::Euler => r"\mathrm{e}".into(),
        Constant::ComplexLiteral(value) => crate::calculation_display::complex(value),
        Constant::VectorLiteral(values) => format!(
            r"\begin{{pmatrix}}{}\end{{pmatrix}}",
            values
                .iter()
                .map(crate::calculation_display::complex)
                .collect::<Vec<_>>()
                .join(r" \\ ")
        ),
        Constant::MatrixLiteral(rows) => crate::calculation_display::matrix(rows),
        Constant::RealInteger(n) => n.clone(),
        Constant::Natural(n) => n.to_string(),
        Constant::Integer(n) => n.to_string(),
        Constant::Rational(n, d) => format!(r"\frac{{{n}}}{{{d}}}"),
        Constant::Zero(ty) => format!("0_{{{}}}", math_type(ty)),
        Constant::One(ty) => format!("1_{{{}}}", math_type(ty)),
        Constant::Identity(ty) => format!("I_{{{}}}", math_type(ty)),
        Constant::IdentityFunction(ty) => format!(r"\mathrm{{id}}_{{{}}}", math_type(ty)),
    }
}

fn dimension(d: &Dimension) -> String {
    match d {
        Dimension::Fixed(n) => n.to_string(),
        Dimension::Symbol(name) => identifier(name),
    }
}

fn math_type(ty: &MathType) -> String {
    use MathType::*;
    match ty {
        Nat => r"\mathbb{N}".into(),
        Int => r"\mathbb{Z}".into(),
        Rational => r"\mathbb{Q}".into(),
        Real => r"\mathbb{R}".into(),
        Complex => r"\mathbb{C}".into(),
        Bool => identifier("Bool"),
        Proposition => identifier("Prop"),
        Predicate => identifier("Predicate"),
        Universe => identifier("Type"),
        Abstract(name) => identifier(name),
        Finite(n) => format!(r"\mathrm{{Fin}}({n})"),
        Vector(ty, d) => format!("{}^{{{}}}", math_type(ty), dimension(d)),
        Matrix(ty, n, m) => format!(
            r"{}^{{{} \times {}}}",
            math_type(ty),
            dimension(n),
            dimension(m)
        ),
        Tensor(ty, shape) => {
            let shape = shape
                .iter()
                .map(dimension)
                .collect::<Vec<_>>()
                .join(r" \times ");
            format!(r"\operatorname{{Tensor}}({}, {shape})", math_type(ty))
        }
        HilbertSpace(d) => format!(r"\mathcal{{H}}_{{{}}}", dimension(d)),
        LinearOperator(a, b) => format!(r"\mathcal{{L}}({}, {})", math_type(a), math_type(b)),
        DensityOperator(d) => format!(r"\operatorname{{Density}}({})", dimension(d)),
        Function(a, b) => format!(r"({} \to {})", math_type(a), math_type(b)),
    }
}
