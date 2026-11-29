use crate::{Error, Result};
use mathlang_mirp::algebra::scientific::{
    Derivative, DerivativeRule, Expr as ScientificExpr, Integral, IntegralDetail, IntegralRule,
    NamedConstant, Scientific,
};
use mathlang_mirp::algebra::{AlgebraAnswer, SystemStatus};
use mathlang_mirp::calculation::CalculationRequest;
use mathlang_mirp::exact::{
    ExactComparison, ExactExpression, ExactOrdering, ExactRational, RadicalTerm,
};
use mathlang_mirp::native::{MathLangResult, QuadraticRoot};
use mathlang_verification::ir::{exact_radical, Constant, MathExpr, MathType};

pub(crate) fn render_algebra(answer: &AlgebraAnswer, math_output: bool) -> String {
    use crate::calculation_display::rational;
    let symbol = |name: &str| {
        if !math_output || name.len() == 1 {
            return name.to_owned();
        }
        let identifier = crate::formula_display::identifier;
        if let Some((base, index)) = name.rsplit_once('_') {
            if !index.is_empty() && index.bytes().all(|c| c.is_ascii_digit()) {
                return format!("{}_{{{index}}}", identifier(base));
            }
        }
        identifier(name)
    };
    match answer {
        AlgebraAnswer::Scientific { result } => render_scientific(result),
        AlgebraAnswer::ScientificDerivative { result } => render_derivative(result),
        AlgebraAnswer::ScientificIntegral { result } => render_integral(result),
        AlgebraAnswer::Polynomial {
            variable,
            coefficients,
        } => render_algebra_polynomial(&symbol(variable.as_deref().unwrap_or("x")), coefficients),
        AlgebraAnswer::Antiderivative {
            variable,
            coefficients,
        } => {
            let text = render_algebra_polynomial(&symbol(variable), coefficients);
            let constant = if variable == "C" { "C_0" } else { "C" };
            if text == "0" {
                constant.into()
            } else {
                format!("{text} + {constant}")
            }
        }
        AlgebraAnswer::CalculusValue { value } => rational(value),
        AlgebraAnswer::Function {
            name,
            variable,
            coefficients,
        } => format!(
            "{}({}) = {}",
            symbol(name),
            symbol(variable),
            render_algebra_polynomial(&symbol(variable), coefficients)
        ),
        AlgebraAnswer::FunctionValue {
            name,
            argument,
            value,
        } => format!(
            "{}({}) = {}",
            symbol(name),
            rational(argument),
            rational(value)
        ),
        AlgebraAnswer::LinearSystem {
            variables: [x, y],
            status,
            values,
        } => match (status, values) {
            (_, Some([a, b])) => format!(
                r"{} = {},\quad {} = {}",
                symbol(x),
                rational(a),
                symbol(y),
                rational(b)
            ),
            (SystemStatus::InfiniteSolutions, None) => r"\text{解は無限個}".into(),
            (_, None) => r"\varnothing".into(),
        },
    }
}

fn render_derivative(result: &Derivative) -> String {
    let variable = scientific_expr(&ScientificExpr::Variable(result.variable.clone()), true);
    let mut rows = vec![format!(
        "f({variable}) = {}",
        scientific_expr(&result.original, true)
    )];
    rows.extend(result.steps.iter().map(|step| {
        let rule = match step.rule {
            DerivativeRule::Constant => "定数の微分",
            DerivativeRule::Identity => "変数の微分",
            DerivativeRule::Linear => "微分の線形性",
            DerivativeRule::Product => "積の微分",
            DerivativeRule::Quotient => "商の微分",
            DerivativeRule::Power => "べき乗の微分",
            DerivativeRule::Exponential => "指数関数の微分",
            DerivativeRule::GeneralPower => "対数微分",
            DerivativeRule::Chain => "合成関数の微分",
        };
        format!(
            r"\frac{{d}}{{d{variable}}}\left[{}\right] = {}\quad\text{{{rule}}}",
            scientific_expr(&step.original, true),
            scientific_expr(&step.derivative, true)
        )
    }));
    rows.push(format!(
        "f'({variable}) = {}",
        scientific_expr(&result.derivative, true)
    ));
    rows.join("\n")
}

fn render_integral(result: &Integral) -> String {
    let expr = |expression: &ScientificExpr| scientific_expr(expression, true);
    let variable = expr(&ScientificExpr::Variable(result.variable.clone()));
    let mut rows = Vec::new();
    let u = if result.variable == "u" { "w" } else { "u" };
    let v_symbol = if result.variable == "v" { "z" } else { "v" };
    for step in &result.steps {
        match &step.detail {
            Some(IntegralDetail::Substitution {
                argument,
                differential,
                factor,
                outer,
            }) => {
                rows.push(format!(
                    r"{u} = {},\quad d{u} = {}\,d{variable}\quad\text{{置換積分}}",
                    expr(argument),
                    expr(differential)
                ));
                let factor = match factor {
                    ScientificExpr::Integer(1) => String::new(),
                    ScientificExpr::Integer(-1) => "-".into(),
                    _ => format!(r"{}\,", expr(factor)),
                };
                rows.push(format!(
                    r"\int {}\,d{variable} = {factor}\int {}\,d{u}",
                    expr(&step.integrand),
                    expr(outer)
                ));
            }
            Some(IntegralDetail::Parts {
                u: choice,
                du,
                dv,
                v,
            }) => {
                rows.push(format!(r"{u} = {},\quad d{u} = {}\,d{variable},\quad d{v_symbol} = {}\,d{variable},\quad {v_symbol} = {}\quad\text{{部分積分}}", expr(choice), expr(du), expr(dv), expr(v)));
                rows.push(format!(r"\int {u}\,d{v_symbol} = {u}{v_symbol} - \int {v_symbol}\,d{u} = {}\cdot {} - \int {}\cdot {}\,d{variable}", expr(choice), expr(v), expr(v), expr(du)));
            }
            None => {}
        }
        rows.push({
            let rule = match step.rule {
                IntegralRule::Constant => "定数の積分",
                IntegralRule::Linear => "積分の線形性",
                IntegralRule::ConstantFactor => "定数倍の積分",
                IntegralRule::Power => "べき乗の積分",
                IntegralRule::Trigonometric => "三角関数の積分・置換",
                IntegralRule::Exponential => "指数関数の積分・置換",
                IntegralRule::Parts if step.detail.is_some() => "部分積分の結果",
                IntegralRule::Parts => "部分積分・置換",
                IntegralRule::Substitution => "置換を戻す",
            };
            format!(
                r"\frac{{d}}{{d{variable}}}\left[{}\right] = {}\quad\text{{{rule}}}",
                expr(&step.primitive),
                expr(&step.integrand)
            )
        });
    }
    let integrand = expr(&result.integrand);
    let primitive = expr(&result.primitive);
    if let Some(definite) = &result.definite {
        let [lower, upper] = definite.bounds.each_ref().map(expr);
        let [a, b] = definite.evaluations.each_ref().map(expr);
        rows.push(format!(r"\left[{primitive}\right]_{{{lower}}}^{{{upper}}} = \left({b}\right) - \left({a}\right)"));
        rows.push(format!(
            r"\int_{{{lower}}}^{{{upper}}} {integrand}\,d{variable} = {}",
            expr(&definite.value)
        ));
    } else {
        let constant = if result.variable == "C" { "C_0" } else { "C" };
        let primitive = if matches!(&result.primitive, ScientificExpr::Integer(0)) {
            constant.into()
        } else {
            format!("{primitive} + {constant}")
        };
        rows.push(format!(r"\int {integrand}\,d{variable} = {primitive}"));
    }
    rows.join("\n")
}

fn render_scientific(result: &Scientific) -> String {
    let expression = scientific_expr(&result.expression, true);
    let value_text = |value: &mathlang_mirp::algebra::scientific::Number| {
        value
            .exact
            .as_ref()
            .map(render)
            .unwrap_or_else(|| approximation(value.approximate))
    };
    let named = result.name.as_deref().unwrap_or("f");
    let left = if let Some(argument) = &result.argument {
        format!(
            "{}({})",
            crate::formula_display::identifier(named),
            argument
                .constant
                .as_ref()
                .map(|value| named_constant(value, true))
                .unwrap_or_else(|| value_text(argument))
        )
    } else if let Some(variable) = &result.variable {
        return format!(
            "{}({}) = {expression}",
            crate::formula_display::identifier(named),
            crate::formula_display::identifier(variable)
        );
    } else {
        expression.clone()
    };
    let answer = if let Some(constant) = result.exact_symbol() {
        format!("{left} = {}", named_constant(constant, true))
    } else if let Some(value) = &result.value {
        let relation = if value.exact.is_some() {
            "="
        } else {
            r"\approx"
        };
        format!("{left} {relation} {}", value_text(value))
    } else {
        expression.clone()
    };
    if let Some(claim) = &result.claim {
        let submitted = format!("{expression} = {}", scientific_expr(&claim.right, true));
        return if submitted == answer {
            answer
        } else {
            format!("{submitted}\n{answer}")
        };
    }
    if result.argument.is_some() {
        let variable = result.variable.as_deref().unwrap_or("x");
        format!(
            "{}({}) = {expression}\n{answer}",
            crate::formula_display::identifier(named),
            crate::formula_display::identifier(variable)
        )
    } else {
        answer
    }
}

pub(crate) fn named_constant(value: &NamedConstant, tex: bool) -> String {
    let NamedConstant::Pi(coefficient) = value else {
        return if tex { r"\mathrm{e}" } else { "e" }.into();
    };
    let (sign, magnitude) = coefficient
        .numerator
        .strip_prefix('-')
        .map_or(("", coefficient.numerator.as_str()), |value| ("-", value));
    let pi = if tex { r"\pi" } else { "π" };
    let numerator = if magnitude == "1" {
        pi.into()
    } else {
        format!("{magnitude}{pi}")
    };
    let denominator = &coefficient.denominator;
    if denominator == "1" {
        format!("{sign}{numerator}")
    } else if tex {
        format!(r"{sign}\frac{{{numerator}}}{{{denominator}}}")
    } else {
        format!("{sign}{numerator}/{denominator}")
    }
}

fn approximation(value: f64) -> String {
    if value != 0.0 && (value.abs() < 1e-6 || value.abs() >= 1e12) {
        let scientific = format!("{value:.10e}");
        let (coefficient, exponent) = scientific.split_once('e').unwrap();
        format!(
            r"{} \times 10^{{{exponent}}}",
            coefficient.trim_end_matches('0').trim_end_matches('.')
        )
    } else {
        format!("{value:.12}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

pub(crate) fn scientific_expr(expr: &ScientificExpr, tex: bool) -> String {
    use ScientificExpr::*;
    let inner = |expr| scientific_expr(expr, tex);
    let binary = |a, op, b| format!("({} {op} {})", inner(a), inner(b));
    let apply = |name, a| format!("{}{name}({})", if tex { r"\" } else { "" }, inner(a));
    match expr {
        Integer(n) => n.to_string(),
        Variable(name) if tex && name.len() != 1 => crate::formula_display::identifier(name),
        Variable(name) => name.clone(),
        Pi => if tex { r"\pi" } else { "π" }.into(),
        E => if tex { r"\mathrm{e}" } else { "e" }.into(),
        Neg(a) => format!("-({})", inner(a)),
        Add(a, b) => binary(a, "+", b),
        Sub(a, b) => binary(a, "-", b),
        Mul(a, b) => binary(a, if tex { r"\cdot" } else { "·" }, b),
        Div(a, b) if tex => format!(r"\frac{{{}}}{{{}}}", inner(a), inner(b)),
        Div(a, b) => binary(a, "/", b),
        Pow(a, b) if tex => format!("({})^{{{}}}", inner(a), inner(b)),
        Pow(a, b) => binary(a, "^", b),
        Sqrt(a) if tex => format!(r"\sqrt{{{}}}", inner(a)),
        Sqrt(a) => format!("√({})", inner(a)),
        Sin(a) => apply("sin", a),
        Cos(a) => apply("cos", a),
        Tan(a) => apply("tan", a),
        Exp(a) => apply("exp", a),
        Ln(a) => apply("ln", a),
        Log(a) => apply("log", a),
    }
}

fn render_algebra_polynomial(variable: &str, coefficients: &[ExactRational; 6]) -> String {
    use crate::calculation_display::rational;
    let mut terms = String::new();
    for (power, value) in coefficients.iter().enumerate().rev() {
        if value.numerator == "0" {
            continue;
        }
        let coefficient = rational(value);
        let (negative, magnitude) = coefficient
            .strip_prefix('-')
            .map_or((false, coefficient.as_str()), |s| (true, s));
        if !terms.is_empty() {
            terms.push_str(if negative { " - " } else { " + " });
        } else if negative {
            terms.push('-');
        }
        if power == 0 || magnitude != "1" {
            terms.push_str(magnitude);
            if power != 0 {
                terms.push_str(r" \cdot ");
            }
        }
        if power != 0 {
            terms.push_str(variable);
            if power > 1 {
                terms.push_str(&format!("^{{{power}}}"));
            }
        }
    }
    if terms.is_empty() {
        "0".into()
    } else {
        terms
    }
}

pub(crate) fn parse_solution_set(source: &str) -> Result<Vec<ExactExpression>> {
    let mut parser = Parser::new(source);
    parser.expect("x")?;
    parser.expect(r"\in")?;
    let mut roots = Vec::new();
    if !parser.take(r"\varnothing") {
        parser.expect(r"\{")?;
        if !parser.take(r"\}") {
            loop {
                if roots.len() == 32 {
                    return Err(parser.error(4, "at most 32 solution entries"));
                }
                roots.push(parser.exact()?);
                if parser.take(r"\}") {
                    break;
                }
                parser.expect(",")?;
            }
        }
    }
    if !parser.rest.trim_start().is_empty() {
        return Err(parser.error(2, "expected end of solution set"));
    }
    Ok(roots)
}

pub(crate) fn solution_expressions(result: &MathLangResult) -> Result<Vec<ExactExpression>> {
    if result.status != mathlang_mirp::native::ReasoningStatus::Complete {
        return Err(Error::new(
            4,
            "the solver has no verified complete solution set",
        ));
    }
    if let Some(roots) = &result.exact_answer {
        return Ok(roots
            .iter()
            .map(|root| root_expression(root, root.denominator))
            .collect());
    }
    let roots = result
        .answer
        .as_ref()
        .ok_or_else(|| Error::new(9, "missing solution set"))?;
    Ok(roots
        .iter()
        .map(|&n| ExactExpression {
            terms: vec![RadicalTerm {
                coefficient: ExactRational::new(n, 1),
                radicand: 1,
            }],
        })
        .collect())
}

pub(crate) struct Interval {
    lower: ExactExpression,
    upper: ExactExpression,
    open_left: bool,
    open_right: bool,
}

pub(crate) fn parse_interval(source: &str) -> Result<Interval> {
    let mut parser = Parser::new(source);
    parser.expect("x")?;
    parser.expect(r"\in")?;
    let open_left = parser.take("(");
    if !open_left {
        parser.expect("[")?;
    }
    let lower = parser.exact()?;
    parser.expect(",")?;
    let upper = parser.exact()?;
    let open_right = parser.take(")");
    if !open_right {
        parser.expect("]")?;
    }
    if !parser.rest.trim_start().is_empty() {
        return Err(parser.error(2, "expected end of interval"));
    }
    if lower
        .compare_values(&upper)
        .map_err(comparison_error)?
        .ordering
        == ExactOrdering::Greater
    {
        return Err(parser.error(4, "interval lower bound exceeds upper bound"));
    }
    Ok(Interval {
        lower,
        upper,
        open_left,
        open_right,
    })
}

impl Interval {
    pub(crate) fn contains(&self, value: &ExactExpression) -> Result<bool> {
        let left = value
            .compare_values(&self.lower)
            .map_err(comparison_error)?
            .ordering;
        let right = value
            .compare_values(&self.upper)
            .map_err(comparison_error)?
            .ordering;
        Ok(left != ExactOrdering::Less
            && (left != ExactOrdering::Equal || !self.open_left)
            && right != ExactOrdering::Greater
            && (right != ExactOrdering::Equal || !self.open_right))
    }
}

fn comparison_error(message: String) -> Error {
    let code = if message.starts_with("RESOURCE_LIMIT") {
        6
    } else {
        4
    };
    Error::new(code, message)
}

#[derive(Clone, Copy)]
pub(crate) enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl Comparison {
    pub(crate) fn holds(self, ordering: ExactOrdering) -> bool {
        match self {
            Self::Equal => ordering == ExactOrdering::Equal,
            Self::NotEqual => ordering != ExactOrdering::Equal,
            Self::Less => ordering == ExactOrdering::Less,
            Self::LessOrEqual => ordering != ExactOrdering::Greater,
            Self::Greater => ordering == ExactOrdering::Greater,
            Self::GreaterOrEqual => ordering != ExactOrdering::Less,
        }
    }
}

pub(crate) struct ExactInput {
    left: MathExpr,
    comparison: Option<(Comparison, MathExpr)>,
}

impl ExactInput {
    pub(crate) fn math_ir(&self) -> MathExpr {
        let Some((relation, right)) = &self.comparison else {
            return self.left.clone();
        };
        let left = Box::new(self.left.clone());
        let right = Box::new(right.clone());
        use MathExpr::*;
        match relation {
            Comparison::Equal => Equality(left, right),
            Comparison::NotEqual => LogicalNot(Box::new(Equality(left, right))),
            Comparison::LessOrEqual => Inequality(left, right),
            Comparison::GreaterOrEqual => Inequality(right, left),
            Comparison::Less => LogicalNot(Box::new(Inequality(right, left))),
            Comparison::Greater => LogicalNot(Box::new(Inequality(left, right))),
        }
    }

    pub(crate) fn calculation(&self) -> Result<(CalculationRequest, Option<Comparison>)> {
        let left = exact_radical(&self.left).map_err(comparison_error)?;
        let Some((relation, right)) = &self.comparison else {
            return Ok((
                CalculationRequest::NormalizeExact { expression: left },
                None,
            ));
        };
        let right = exact_radical(right).map_err(comparison_error)?;
        let request = match relation {
            Comparison::Equal | Comparison::NotEqual => {
                CalculationRequest::ExactEqual { left, right }
            }
            _ => CalculationRequest::ExactCompare { left, right },
        };
        Ok((request, Some(*relation)))
    }
}

pub(crate) fn parse_exact(source: &str) -> Result<ExactInput> {
    let mut parser = Parser::new(source);
    let left = parser.sum(0)?;
    if parser.rest.trim_start().is_empty() {
        return Ok(ExactInput {
            left,
            comparison: None,
        });
    }
    let relation = [
        (r"\leq", Comparison::LessOrEqual),
        (r"\le", Comparison::LessOrEqual),
        ("<=", Comparison::LessOrEqual),
        (r"\geq", Comparison::GreaterOrEqual),
        (r"\ge", Comparison::GreaterOrEqual),
        (">=", Comparison::GreaterOrEqual),
        (r"\neq", Comparison::NotEqual),
        (r"\ne", Comparison::NotEqual),
        ("!=", Comparison::NotEqual),
        ("<", Comparison::Less),
        (">", Comparison::Greater),
        ("=", Comparison::Equal),
    ]
    .into_iter()
    .find_map(|(token, relation)| parser.take(token).then_some(relation))
    .ok_or_else(|| parser.error(2, "expected a comparison or end of expression"))?;
    let right = parser.sum(0)?;
    if !parser.rest.trim_start().is_empty() {
        return Err(parser.error(2, "expected end of comparison"));
    }
    Ok(ExactInput {
        left,
        comparison: Some((relation, right)),
    })
}

struct Parser<'a> {
    source: &'a str,
    rest: &'a str,
    nodes: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            rest: source,
            nodes: 0,
        }
    }

    fn exact(&mut self) -> Result<ExactExpression> {
        exact_radical(&self.sum(0)?).map_err(|error| self.error(4, &error))
    }

    fn charge(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > 512 {
            return Err(self.error(4, "expression exceeds 512 nodes"));
        }
        Ok(())
    }

    fn byte(&self) -> usize {
        self.source.len() - self.rest.trim_start().len() + 1
    }

    fn error(&self, code: i32, message: &str) -> Error {
        Error::new(
            code,
            format!("DSN notation at byte {}: {message}", self.byte()),
        )
    }

    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.trim_start().strip_prefix(token) {
            self.rest = rest;
            return true;
        }
        false
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error(2, &format!("expected '{token}'")))
        }
    }

    fn digits(&mut self) -> Result<&'a str> {
        self.rest = self.rest.trim_start();
        let end = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        if end == 0 {
            return Err(self.error(2, "expected decimal digits"));
        }
        let (digits, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(digits)
    }

    fn braced_digits(&mut self) -> Result<&'a str> {
        self.expect("{")?;
        let digits = self.digits()?;
        self.expect("}")?;
        Ok(digits)
    }

    fn sum(&mut self, depth: usize) -> Result<MathExpr> {
        if depth > 64 {
            return Err(self.error(4, "expression nesting exceeds 64 levels"));
        }
        let negative = self.take("-");
        if !negative {
            self.take("+");
        }
        let mut left = self.product(depth)?;
        if negative {
            left = MathExpr::Subtract(
                Box::new(MathExpr::Constant(Constant::Zero(MathType::Real))),
                Box::new(left),
            );
        }
        loop {
            let operator = if self.take("+") {
                MathExpr::Add
            } else if self.take("-") {
                MathExpr::Subtract
            } else {
                return Ok(left);
            };
            self.charge()?;
            left = operator(Box::new(left), Box::new(self.product(depth)?));
        }
    }

    fn product(&mut self, depth: usize) -> Result<MathExpr> {
        let mut left = self.power(depth)?;
        // In exact notation, a radical can immediately follow its coefficient.
        while self.take(r"\cdot") || self.rest.trim_start().starts_with(r"\sqrt") {
            self.charge()?;
            left = MathExpr::Multiply(Box::new(left), Box::new(self.power(depth)?));
        }
        Ok(left)
    }

    fn power(&mut self, depth: usize) -> Result<MathExpr> {
        let atom = self.atom(depth)?;
        if !self.take("^") {
            return Ok(atom);
        }
        self.charge()?;
        let exponent = self
            .braced_digits()?
            .parse::<u64>()
            .map_err(|_| self.error(4, "exponent is out of range"))?;
        Ok(MathExpr::Power(
            Box::new(atom),
            Box::new(MathExpr::Constant(Constant::Natural(exponent))),
        ))
    }

    fn group(&mut self, open: &str, close: &str, depth: usize) -> Result<MathExpr> {
        self.expect(open)?;
        let expression = self.sum(depth + 1)?;
        self.expect(close)?;
        Ok(expression)
    }

    fn atom(&mut self, depth: usize) -> Result<MathExpr> {
        self.charge()?;
        if self.take(r"\frac") {
            let numerator = self.group("{", "}", depth)?;
            let denominator = self.group("{", "}", depth)?;
            return Ok(MathExpr::Divide(Box::new(numerator), Box::new(denominator)));
        }
        if self.rest.trim_start().starts_with('(') {
            return self.group("(", ")", depth);
        }
        if self.take(r"\sqrt") {
            self.expect("{")?;
            let negative = self.take("-");
            let digits = self.digits()?;
            self.expect("}")?;
            let value = if negative {
                format!("-{digits}")
            } else {
                digits.to_owned()
            };
            return Ok(MathExpr::Sqrt(Box::new(MathExpr::Constant(
                Constant::RealInteger(value),
            ))));
        }
        Ok(MathExpr::Constant(Constant::RealInteger(
            self.digits()?.into(),
        )))
    }
}

pub(crate) fn render(expression: &ExactExpression) -> String {
    let mut output = String::new();
    for term in &expression.terms {
        let numerator = &term.coefficient.numerator;
        let denominator = &term.coefficient.denominator;
        let magnitude = numerator.strip_prefix('-').unwrap_or(numerator);
        let negative = magnitude != numerator;
        if output.is_empty() {
            if negative {
                output.push('-');
            }
        } else {
            output.push_str(if negative { " - " } else { " + " });
        }
        let has_radical = term.radicand != 1;
        if !(has_radical && magnitude == "1" && denominator == "1") {
            if denominator == "1" {
                output.push_str(magnitude);
            } else {
                output.push_str(&format!(r"\frac{{{magnitude}}}{{{denominator}}}"));
            }
            if has_radical {
                output.push_str(r" \cdot ");
            }
        }
        if has_radical {
            output.push_str(&format!(r"\sqrt{{{}}}", term.radicand));
        }
    }
    if output.is_empty() {
        output.push('0');
    }
    output
}

pub(crate) fn render_comparison(value: &ExactComparison) -> String {
    let relation = match value.ordering {
        ExactOrdering::Less => "<",
        ExactOrdering::Equal => "=",
        ExactOrdering::Greater => ">",
    };
    format!(
        "{} {relation} {}",
        render(&value.left),
        render(&value.right)
    )
}

pub(crate) fn render_solution(result: &MathLangResult) -> Result<String> {
    let recognition = result
        .trace
        .iter()
        .find(|step| step.ru_ref == "QuadraticEquationRecognitionRU")
        .ok_or_else(|| Error::new(9, "missing quadratic equation trace"))?;
    let [c, b, a]: [i64; 3] =
        serde_json::from_value(recognition.ruo["output"]["coefficients"].clone())
            .map_err(|e| Error::new(9, e))?;
    let mut equations = Vec::new();
    if let Some(step) = result
        .trace
        .iter()
        .find(|step| step.ru_ref == "ClearDenominatorsRU")
    {
        let output = &step.ruo["output"];
        let source = output["equation"]
            .as_str()
            .ok_or_else(|| Error::new(9, "missing source equation"))?;
        let multiplier = output["multiplier"]
            .as_str()
            .ok_or_else(|| Error::new(9, "missing denominator multiplier"))?;
        equations.push(source.split_whitespace().collect::<Vec<_>>().join(" "));
        equations.push(format!(
            r"\text{{移項して両辺を }} {multiplier} \text{{ 倍}}"
        ));
    }
    equations.push(format!("{} = 0", polynomial(a, b, c)));
    if let Some(step) = result
        .trace
        .iter()
        .rev()
        .find(|step| step.ruo["source"] == "MathLang_DSN/knowledge-runtime")
        .filter(|step| step.ruo["result"]["verified"] == true || result.exact_answer.is_some())
    {
        match step.ruo["capability_id"].as_str() {
            Some("FACTOR_QUADRATIC_INTEGER") => {
                let factors: Vec<i64> =
                    serde_json::from_value(step.ruo["result"]["factors"].clone())
                        .map_err(|e| Error::new(9, e))?;
                let (leading, product) = match factors.as_slice() {
                    [leading, root] => (*leading, format!("{}^{{2}}", factor(*root))),
                    [leading, left, right] => (
                        *leading,
                        format!(r"{} \cdot {}", factor(*left), factor(*right)),
                    ),
                    _ => return Err(Error::new(9, "invalid quadratic factor trace")),
                };
                let prefix = match leading {
                    1 => String::new(),
                    -1 => "-".into(),
                    _ => format!(r"{leading} \cdot "),
                };
                equations.push(format!("{prefix}{product} = 0"));
            }
            Some("SOLVE_QUADRATIC") => {
                let discriminant = i128::from(b).pow(2) - 4 * i128::from(a) * i128::from(c);
                equations.push(format!(
                    r"D = ({b})^{{2}} - 4 \cdot ({a}) \cdot ({c}) = {discriminant}"
                ));
                if result.exact_answer.is_some() {
                    equations.push(format!(
                        r"x = \frac{{-b \pm \sqrt{{D}}}}{{2 \cdot a}} = \frac{{{neg_b} \pm \sqrt{{{discriminant}}}}}{{{two_a}}}",
                        neg_b = -i128::from(b),
                        two_a = 2 * i128::from(a),
                    ));
                }
            }
            _ => {}
        }
    }
    equations.push(match (&result.exact_answer, &result.answer) {
        (Some(roots), _) => solution_set(roots.iter().map(render_root).collect()),
        (None, Some(roots)) => solution_set(roots.iter().map(i64::to_string).collect()),
        (None, None) => format!(
            r"\text{{{}}}",
            format!("{:?}", result.status).to_uppercase()
        ),
    });
    Ok(equations.join("\n"))
}

pub(crate) fn solution_set(values: Vec<String>) -> String {
    if values.is_empty() {
        r"x \in \varnothing".into()
    } else {
        format!(r"x \in \{{{}\}}", values.join(", "))
    }
}

fn render_root(root: &QuadraticRoot) -> String {
    let numerator = render(&root_expression(root, 1));
    if root.denominator == 1 {
        numerator
    } else {
        format!(r"\frac{{{numerator}}}{{{}}}", root.denominator)
    }
}

fn root_expression(root: &QuadraticRoot, denominator: i64) -> ExactExpression {
    let terms = [
        (root.numerator, 1),
        (root.radical_coefficient, root.radicand),
    ]
    .into_iter()
    .filter(|(coefficient, _)| *coefficient != 0)
    .map(|(coefficient, radicand)| RadicalTerm {
        coefficient: ExactRational::new(coefficient, denominator),
        radicand,
    })
    .collect();
    ExactExpression { terms }
}

fn polynomial(a: i64, b: i64, c: i64) -> String {
    let mut output = String::new();
    for (coefficient, variable) in [(a, "x^{2}"), (b, "x"), (c, "")] {
        if coefficient == 0 {
            continue;
        }
        if output.is_empty() {
            if coefficient < 0 {
                output.push('-');
            }
        } else {
            output.push_str(if coefficient < 0 { " - " } else { " + " });
        }
        let magnitude = coefficient.unsigned_abs();
        if magnitude != 1 || variable.is_empty() {
            output.push_str(&magnitude.to_string());
            if !variable.is_empty() {
                output.push_str(r" \cdot ");
            }
        }
        output.push_str(variable);
    }
    output
}

fn factor(root: i64) -> String {
    match root.cmp(&0) {
        std::cmp::Ordering::Equal => "(x)".into(),
        std::cmp::Ordering::Less => format!("(x + {})", root.unsigned_abs()),
        std::cmp::Ordering::Greater => format!("(x - {root})"),
    }
}
