use crate::{Error, Result};
use mathlang_mirp::{
    algebra::{
        scientific::{Derivative, Expr, Integral, Number, Scientific},
        AlgebraAnswer, SystemStatus,
    },
    exact::ExactRational,
    native::{MathLangResult, QuadraticRoot, ReasoningStatus},
};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct Graph {
    title: &'static str,
    axes: [String; 2],
    series: Vec<Series>,
    points: Vec<Point>,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<Interval>,
}

#[derive(Serialize)]
struct Interval {
    coordinates: [f64; 2],
    labels: [String; 2],
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Series {
    Polynomial {
        label: String,
        coefficients: Vec<f64>,
    },
    Line {
        label: String,
        coefficients: [i64; 3],
    },
    Scientific {
        label: String,
        expression: Expr,
        #[serde(skip_serializing_if = "Option::is_none")]
        domain: Option<Expr>,
    },
}

#[derive(Serialize)]
struct Point {
    kind: &'static str,
    coordinates: [f64; 2],
    exact: [String; 2],
}

pub fn render(result: &Value) -> Result<String> {
    render_graph(&data(result)?, false)
}

pub(crate) fn preview(result: &Value) -> Result<(String, Vec<String>)> {
    let graph = data(result)?;
    let labels = graph
        .series
        .iter()
        .map(|series| match series {
            Series::Polynomial { label, .. }
            | Series::Line { label, .. }
            | Series::Scientific { label, .. } => label.clone(),
        })
        .collect();
    Ok((render_graph(&graph, true)?, labels))
}

fn data(result: &Value) -> Result<Graph> {
    let graph = if result.get("answer").is_some() {
        if result["verification"]["status"] != "VERIFIED"
            && result["answer"]["kind"] != "SCIENTIFIC"
            && !(matches!(
                result["answer"]["kind"].as_str(),
                Some("SCIENTIFIC_DERIVATIVE" | "SCIENTIFIC_INTEGRAL")
            ) && result["verification"]["status"] == "EXACT")
        {
            return Err(Error::new(4, "graph requires a verified algebra result"));
        }
        let answer = serde_json::from_value(result["answer"].clone()).map_err(invalid_data)?;
        algebra(answer, &result["trace"])?
    } else {
        let result = serde_json::from_value(result["result"].clone()).map_err(invalid_data)?;
        quadratic(result)?
    };
    Ok(graph)
}

fn render_graph(graph: &Graph, embedded: bool) -> Result<String> {
    let data = serde_json::to_string(graph)
        .map_err(invalid_data)?
        .replace('<', r"\u003c");
    Ok(include_str!("graph_export.html")
        .replace("{{layout}}", if embedded { "embedded" } else { "" })
        .replace("{{script}}", include_str!("graph_export.js"))
        .replace("{{data}}", &data))
}

fn invalid_data(e: impl ToString) -> Error {
    Error::new(9, e)
}

fn approximate(r: &ExactRational) -> Result<f64> {
    let n: f64 = r.numerator.parse().map_err(invalid_data)?;
    let d: f64 = r.denominator.parse().map_err(invalid_data)?;
    let value = n / d;
    if d <= 0.0 || !value.is_finite() {
        return Err(invalid_data("invalid rational graph coordinate"));
    }
    Ok(value)
}

fn exact(r: &ExactRational) -> String {
    if r.denominator == "1" {
        r.numerator.clone()
    } else {
        format!("{}/{}", r.numerator, r.denominator)
    }
}

fn rational_point(kind: &'static str, x: &ExactRational, y: &ExactRational) -> Result<Point> {
    Ok(Point {
        kind,
        coordinates: [approximate(x)?, approximate(y)?],
        exact: [exact(x), exact(y)],
    })
}

fn curve(
    variable: String,
    name: &str,
    label: String,
    coefficients: Vec<f64>,
    points: Vec<Point>,
) -> Graph {
    let status = if points.is_empty() {
        "検算済みの係数を使って描画"
    } else {
        "検算済みの関数値を点で表示"
    };
    Graph {
        title: "関数のグラフ",
        axes: [variable, name.into()],
        series: vec![Series::Polynomial {
            label,
            coefficients,
        }],
        points,
        status,
        interval: None,
    }
}

// Coefficients and exact point labels remain separate from the floating-point drawing.
fn polynomial_label(
    variable: &str,
    coefficients: impl DoubleEndedIterator<Item = String> + ExactSizeIterator,
) -> String {
    let mut result = String::new();
    for (power, coefficient) in coefficients.enumerate().rev() {
        if coefficient == "0" || coefficient == "-0" {
            continue;
        }
        append_term(
            &mut result,
            &coefficient,
            match power {
                0 => String::new(),
                1 => variable.into(),
                _ => format!("{variable}^{power}"),
            },
        );
    }
    if result.is_empty() {
        "0".into()
    } else {
        result
    }
}

fn append_term(result: &mut String, coefficient: &str, variable: String) {
    if coefficient == "0" {
        return;
    }
    let (negative, magnitude) = coefficient
        .strip_prefix('-')
        .map_or((false, coefficient), |text| (true, text));
    if result.is_empty() {
        if negative {
            result.push('−');
        }
    } else {
        result.push_str(if negative { " − " } else { " + " });
    }
    if magnitude != "1" || variable.is_empty() {
        result.push_str(magnitude);
        if !variable.is_empty() {
            result.push('·');
        }
    }
    result.push_str(&variable);
}

fn exact_curve(
    variable: String,
    name: &str,
    coefficients: &[ExactRational; 6],
    points: Vec<Point>,
) -> Result<Graph> {
    let numbers = coefficients
        .iter()
        .map(approximate)
        .collect::<Result<Vec<_>>>()?;
    let label = format!(
        "{name}({variable}) = {}",
        polynomial_label(&variable, coefficients.iter().map(exact))
    );
    Ok(curve(variable, name, label, numbers, points))
}

fn algebra(answer: AlgebraAnswer, trace: &Value) -> Result<Graph> {
    match answer {
        AlgebraAnswer::Scientific { result } => scientific(result),
        AlgebraAnswer::ScientificDerivative { result } => Ok(derivative(*result)),
        AlgebraAnswer::ScientificIntegral { result } => Ok(integral(*result)),
        AlgebraAnswer::Polynomial {
            variable,
            coefficients,
        } => exact_curve(
            variable.unwrap_or_else(|| "x".into()),
            "f",
            &coefficients,
            vec![],
        ),
        AlgebraAnswer::Function {
            name,
            variable,
            coefficients,
        } => exact_curve(variable, &name, &coefficients, vec![]),
        AlgebraAnswer::FunctionValue {
            name,
            argument,
            value,
        } => {
            let polynomial = &trace["polynomial"];
            let raw: [i64; 6] =
                serde_json::from_value(polynomial["coefficients"].clone()).map_err(invalid_data)?;
            let denominator = polynomial["denominator"]
                .as_i64()
                .filter(|d| *d > 0)
                .ok_or_else(|| invalid_data("missing function denominator"))?;
            let variable = trace["variable"]
                .as_str()
                .ok_or_else(|| invalid_data("missing function variable"))?;
            let coefficients = raw.map(|n| {
                if n % denominator == 0 {
                    ExactRational::new(n / denominator, 1)
                } else {
                    // Trace coefficients use a shared denominator.
                    ExactRational::new(n, denominator)
                }
            });
            exact_curve(
                variable.into(),
                &name,
                &coefficients,
                vec![rational_point("関数値", &argument, &value)?],
            )
        }
        AlgebraAnswer::LinearSystem {
            variables,
            status,
            values,
        } => {
            let coefficients: [[i64; 3]; 2] =
                serde_json::from_value(trace["coefficients"].clone()).map_err(invalid_data)?;
            let series = coefficients
                .into_iter()
                .map(|[a, b, c]| {
                    let mut left = String::new();
                    append_term(&mut left, &a.to_string(), variables[0].clone());
                    append_term(&mut left, &b.to_string(), variables[1].clone());
                    if left.is_empty() {
                        left.push('0');
                    }
                    Series::Line {
                        label: format!("{left} = {c}"),
                        coefficients: [a, b, c],
                    }
                })
                .collect();
            let points = match values {
                Some([x, y]) => vec![rational_point("交点", &x, &y)?],
                None => vec![],
            };
            Ok(Graph {
                title: "連立方程式のグラフ",
                axes: variables,
                series,
                points,
                interval: None,
                status: match status {
                    SystemStatus::Solved => "一意解",
                    SystemStatus::InfiniteSolutions => "無限個の解",
                    SystemStatus::Contradiction => "解なし",
                },
            })
        }
        _ => Err(Error::new(
            4,
            "graph requires a polynomial, function, or system",
        )),
    }
}

fn scientific(result: Scientific) -> Result<Graph> {
    let variable = result
        .variable
        .ok_or_else(|| Error::new(4, "graph requires a variable"))?;
    let name = result.name.unwrap_or_else(|| "f".into());
    let mut points = Vec::new();
    if let (Some(x), Some(y)) = (result.argument, result.value) {
        points.push(Point {
            kind: "関数値",
            coordinates: [x.approximate, y.approximate],
            exact: [scientific_label(&x), scientific_label(&y)],
        });
    }
    let label = format!(
        "{name}({variable}) = {}",
        crate::notation::scientific_expr(&result.expression, false)
    );
    Ok(Graph {
        title: "関数のグラフ",
        axes: [variable, name],
        series: vec![Series::Scientific {
            label,
            expression: result.expression,
            domain: None,
        }],
        status: if points.is_empty() {
            "関数を描画"
        } else {
            "関数値を点で表示"
        },
        points,
        interval: None,
    })
}

fn derivative(result: Derivative) -> Graph {
    let label = |name, expression| {
        format!(
            "{name}({}) = {}",
            result.variable,
            crate::notation::scientific_expr(expression, false)
        )
    };
    let original = label("f", &result.original);
    let derivative = label("f'", &result.derivative);
    Graph {
        title: "元の関数と導関数のグラフ",
        axes: [result.variable, "y".into()],
        series: vec![
            Series::Scientific {
                label: original,
                expression: result.original.clone(),
                domain: None,
            },
            Series::Scientific {
                label: derivative,
                expression: result.derivative,
                domain: Some(result.original),
            },
        ],
        points: vec![],
        status: "実線は元の関数、破線は導関数",
        interval: None,
    }
}

fn integral(result: Integral) -> Graph {
    let label = format!(
        "f({}) = {}",
        result.variable,
        crate::notation::scientific_expr(&result.integrand, false)
    );
    let interval = result.definite.map(|definite| Interval {
        coordinates: definite.coordinates,
        labels: definite
            .bounds
            .each_ref()
            .map(|bound| crate::notation::scientific_expr(bound, false)),
    });
    Graph {
        title: "被積分関数のグラフ",
        axes: [result.variable, "y".into()],
        series: vec![Series::Scientific {
            label,
            expression: result.integrand,
            domain: None,
        }],
        points: vec![],
        status: if interval.is_some() {
            "着色部分は定積分の範囲"
        } else {
            "被積分関数を描画"
        },
        interval,
    }
}

fn scientific_label(number: &Number) -> String {
    let Some(expression) = &number.exact else {
        if let Some(constant) = &number.constant {
            return crate::notation::named_constant(constant, false);
        }
        return format!("≈ {}", number.approximate);
    };
    let mut label = String::new();
    for term in &expression.terms {
        let factor = if term.radicand == 1 {
            String::new()
        } else {
            format!("√{}", term.radicand)
        };
        append_term(&mut label, &exact(&term.coefficient), factor);
    }
    if label.is_empty() {
        "0".into()
    } else {
        label
    }
}

fn quadratic(result: MathLangResult) -> Result<Graph> {
    let recognition = result
        .trace
        .iter()
        .find(|step| step.ru_ref == "QuadraticEquationRecognitionRU")
        .ok_or_else(|| invalid_data("missing quadratic equation trace"))?;
    let coefficients: [i64; 3] =
        serde_json::from_value(recognition.ruo["output"]["coefficients"].clone())
            .map_err(invalid_data)?;
    let mut points = Vec::new();
    if let Some(roots) = result.exact_answer {
        points.extend(roots.iter().map(root_point));
    } else if let Some(roots) = result.answer {
        points.extend(roots.into_iter().map(|x| Point {
            kind: "実数解",
            coordinates: [x as f64, 0.0],
            exact: [x.to_string(), "0".into()],
        }));
    }
    let status = match result.status {
        ReasoningStatus::Complete if points.is_empty() => "実数解なし",
        ReasoningStatus::Complete => "検算済みの実数解",
        ReasoningStatus::Partial => "一部の実数解を確認",
        _ => "実数解の判定は未確定",
    };
    let label = format!(
        "y = {}",
        polynomial_label("x", coefficients.into_iter().map(|v| v.to_string()))
    );
    let mut graph = curve(
        "x".into(),
        "y",
        label,
        coefficients.into_iter().map(|v| v as f64).collect(),
        points,
    );
    graph.title = "二次方程式のグラフ";
    graph.status = status;
    Ok(graph)
}

fn root_point(root: &QuadraticRoot) -> Point {
    let mut label = String::new();
    append_term(&mut label, &root.numerator.to_string(), String::new());
    append_term(
        &mut label,
        &root.radical_coefficient.to_string(),
        format!("√{}", root.radicand),
    );
    if label.is_empty() {
        label.push('0');
    }
    if root.denominator != 1 {
        label = format!("({label})/{}", root.denominator);
    }
    let x = (root.numerator as f64
        + root.radical_coefficient as f64 * (root.radicand as f64).sqrt())
        / root.denominator as f64;
    Point {
        kind: "実数解",
        coordinates: [x, 0.0],
        exact: [label, "0".into()],
    }
}
