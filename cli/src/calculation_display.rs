use crate::notation;
use mathlang_mirp::{
    calculation::{CalculationAnswer as Answer, Rational},
    exact::{ExactExpression, ExactRational, RadicalTerm},
    geometry::QuadraticSurd,
    physics::{PhysicsOutcome, ScalarQuantity, VectorQuantity},
    quantum::{ComplexMatrix, ExactComplex, PureState, QuantumOutcome, QuantumState},
};

pub(crate) fn render(answer: &Answer) -> String {
    match answer {
        Answer::ExactExpression { expression } => notation::render(expression),
        Answer::ExactComparison { comparison } => notation::render_comparison(comparison),
        Answer::Radical {
            coefficient,
            radicand,
        } => notation::render(&ExactExpression {
            terms: vec![RadicalTerm {
                coefficient: ExactRational::new(*coefficient, 1),
                radicand: *radicand,
            }],
        }),
        Answer::Summary {
            count,
            mean,
            median,
            lower_quartile,
            upper_quartile,
            range,
        } => format!(
            r"n = {count},\quad \bar{{x}} = {},\quad Q_1 = {},\quad Q_2 = {},\quad Q_3 = {},\quad R = {range}",
            small(mean),
            small(lower_quartile),
            small(median),
            small(upper_quartile)
        ),
        Answer::Variance {
            count,
            mean,
            population_variance,
            sample_variance,
        } => format!(
            r"n = {count},\quad \bar{{x}} = {},\quad \sigma^2 = {},\quad s^2 = {}",
            small(mean),
            small(population_variance),
            sample_variance
                .as_ref()
                .map(small)
                .unwrap_or_else(undefined)
        ),
        Answer::Covariance {
            count,
            mean_x,
            mean_y,
            population_covariance,
            sample_covariance,
        } => format!(
            r"n = {count},\quad \bar{{x}} = {},\quad \bar{{y}} = {},\quad \operatorname{{Cov}}(X,Y) = {},\quad s_{{xy}} = {}",
            rational(mean_x),
            rational(mean_y),
            rational(population_covariance),
            sample_covariance
                .as_ref()
                .map(rational)
                .unwrap_or_else(undefined)
        ),
        Answer::Weights {
            total_weight,
            probabilities,
        } => format!(
            r"\sum_i w_i = {},\quad (p_i) = {}",
            rational(total_weight),
            tuple(probabilities.iter().map(rational))
        ),
        Answer::Expectation {
            value,
            probabilities,
            ..
        } => format!(
            r"\mathbb{{E}}[X] = {},\quad (p_i) = {}",
            rational(value),
            tuple(probabilities.iter().map(rational))
        ),
        Answer::PlaneDistance {
            squared_distance,
            distance,
            ..
        } => format!(
            r"d^{{2}} = {},\quad d = {}",
            rational(squared_distance),
            surd(distance)
        ),
        Answer::PlaneDotProduct { value } => format!(r"u \cdot v = {}", rational(value)),
        Answer::PlaneOrthogonality {
            dot_product,
            orthogonal,
            angle_defined,
            ..
        } => {
            let relation = if *orthogonal {
                r"u \perp v"
            } else {
                r"u \not\perp v"
            };
            let status = if *angle_defined {
                relation
            } else {
                r"\text{角は未定義}"
            };
            format!(r"u \cdot v = {},\quad {status}", rational(dot_product))
        }
        Answer::TriangleArea {
            area,
            signed_double_area,
            ..
        } => format!(
            r"A = {},\quad 2A_{{\mathrm{{signed}}}} = {}",
            rational(area),
            rational(signed_double_area)
        ),
        Answer::GeometryIntersections { intersection } if intersection.infinite => {
            r"\text{交点は無限個}".into()
        }
        Answer::GeometryIntersections { intersection } if intersection.points.is_empty() => {
            r"\varnothing".into()
        }
        Answer::GeometryIntersections { intersection } => set(intersection
            .points
            .iter()
            .map(|p| tuple(p.coordinates.iter().map(surd)))),
        Answer::Physics { result } => physics(&result.outcome),
        Answer::Quantum { result } => quantum(&result.outcome),
    }
}

fn undefined() -> String {
    r"\text{未定義}".into()
}

fn small(value: &Rational) -> String {
    rational(&ExactRational::new(value.numerator, value.denominator))
}

pub(crate) fn rational(value: &ExactRational) -> String {
    let n = &value.numerator;
    let d = &value.denominator;
    if d == "1" {
        n.clone()
    } else if let Some(magnitude) = n.strip_prefix('-') {
        format!(r"-\frac{{{magnitude}}}{{{d}}}")
    } else {
        format!(r"\frac{{{n}}}{{{d}}}")
    }
}

fn sum(base: String, tail: String) -> String {
    if base == "0" {
        tail
    } else if tail == "0" {
        base
    } else if let Some(magnitude) = tail.strip_prefix('-') {
        format!("{base} - {magnitude}")
    } else {
        format!("{base} + {tail}")
    }
}

fn product(coefficient: String, factor: String) -> String {
    match coefficient.as_str() {
        "0" => "0".into(),
        "1" => factor,
        "-1" => format!("-{factor}"),
        _ => format!(r"{coefficient} \cdot {factor}"),
    }
}

fn surd(value: &QuadraticSurd) -> String {
    let (base, coefficient, radicand) = (
        rational(&value.rational),
        rational(&value.coefficient),
        rational(&value.radicand),
    );
    let radical = if radicand == "0" {
        "0".into()
    } else if radicand == "1" {
        coefficient
    } else {
        product(coefficient, format!(r"\sqrt{{{radicand}}}"))
    };
    sum(base, radical)
}

fn joined(values: impl IntoIterator<Item = String>) -> String {
    values.into_iter().collect::<Vec<_>>().join(", ")
}

fn tuple(values: impl IntoIterator<Item = String>) -> String {
    format!("({})", joined(values))
}

fn set(values: impl IntoIterator<Item = String>) -> String {
    format!(r"\{{{}\}}", joined(values))
}

fn scalar(q: &ScalarQuantity) -> String {
    format!(r"{}\,\mathrm{{{}}}", rational(&q.value), q.unit)
}

fn vector(q: &VectorQuantity) -> String {
    format!(
        r"{}\,\mathrm{{{}}}",
        tuple(q.values.iter().map(rational)),
        q.unit
    )
}

fn physics(outcome: &PhysicsOutcome) -> String {
    match outcome {
        PhysicsOutcome::ConstantAcceleration(m) => format!(
            r"x = {},\quad v = {},\quad \Delta x = {},\quad t = {}",
            vector(&m.position),
            vector(&m.velocity),
            vector(&m.displacement),
            scalar(&m.elapsed)
        ),
        PhysicsOutcome::NewtonForce { net_force } => format!("F = {}", vector(net_force)),
        PhysicsOutcome::NewtonAcceleration { acceleration } => {
            format!("a = {}", vector(acceleration))
        }
        PhysicsOutcome::ConstantForceWork { work } => format!("W = {}", scalar(work)),
        PhysicsOutcome::KineticEnergy { kinetic_energy } => {
            format!("K = {}", scalar(kinetic_energy))
        }
        PhysicsOutcome::WorkEnergy(e) => format!(
            r"K_i = {},\quad K_f = {},\quad \Delta K = {},\quad W = {},\quad W-\Delta K = {}",
            scalar(&e.initial_kinetic_energy),
            scalar(&e.final_kinetic_energy),
            scalar(&e.kinetic_energy_change),
            scalar(&e.net_work),
            scalar(&e.residual)
        ),
    }
}

pub(crate) fn complex(value: &ExactComplex) -> String {
    sum(
        rational(&value.real),
        product(rational(&value.imaginary), "i".into()),
    )
}

fn matrix_rows(rows: impl IntoIterator<Item = String>) -> String {
    format!(
        r"\begin{{bmatrix}}{}\end{{bmatrix}}",
        rows.into_iter().collect::<Vec<_>>().join(r" \\ ")
    )
}

pub(crate) fn matrix(value: &ComplexMatrix) -> String {
    matrix_rows(
        value
            .iter()
            .map(|row| row.iter().map(complex).collect::<Vec<_>>().join(" & ")),
    )
}

fn ket(state: &PureState) -> String {
    let vector = matrix_rows(state.amplitudes.iter().map(complex));
    let scale = rational(&state.squared_scale);
    let value = if scale == "1" {
        vector
    } else {
        format!(r"\sqrt{{{scale}}} \cdot {vector}")
    };
    format!(r"|\psi\rangle = {value}")
}

fn quantum(outcome: &QuantumOutcome) -> String {
    match outcome {
        QuantumOutcome::NormalizedState {
            state,
            norm_squared,
            ..
        } => format!(
            r"{},\quad \|\psi\|^{{2}} = {}",
            ket(state),
            rational(norm_squared)
        ),
        QuantumOutcome::InnerProduct {
            value,
            overlap_probability,
        } => {
            let coefficient = complex(&value.coefficient);
            let radicand = rational(&value.radicand);
            let inner = if radicand == "1" || coefficient == "0" {
                coefficient
            } else {
                format!(r"({coefficient}) \cdot \sqrt{{{radicand}}}")
            };
            format!(
                r"\langle\psi|\phi\rangle = {inner},\quad p = {}",
                rational(overlap_probability)
            )
        }
        QuantumOutcome::Born {
            probabilities,
            total_probability,
            ..
        } => format!(
            r"(p_i) = {},\quad \sum_i p_i = {}",
            tuple(probabilities.iter().map(rational)),
            rational(total_probability)
        ),
        QuantumOutcome::Expectation { value } => format!(r"\langle A\rangle = {}", rational(value)),
        QuantumOutcome::DensityMatrix {
            state,
            trace,
            purity,
            ..
        }
        | QuantumOutcome::Mix {
            state,
            trace,
            purity,
            ..
        } => format!(
            r"\rho = {},\quad \operatorname{{Tr}}(\rho) = {},\quad \operatorname{{Tr}}(\rho^{{2}}) = {}",
            matrix(&state.entries),
            rational(trace),
            rational(purity)
        ),
        QuantumOutcome::Unitary { state, .. } => match state {
            QuantumState::Pure(state) => ket(state),
            QuantumState::Mixed(operator) => format!(r"\rho = {}", matrix(&operator.entries)),
        },
        QuantumOutcome::EffectScore { value, .. } => {
            format!(r"\operatorname{{Tr}}(E\rho) = {}", rational(value))
        }
        QuantumOutcome::Charpoly {
            coefficients,
            trace,
            determinant,
        } => format!(
            r"(c_i) = {},\quad \operatorname{{Tr}}(\rho) = {},\quad \det(\rho) = {}",
            tuple(coefficients.iter().map(rational)),
            rational(trace),
            rational(determinant)
        ),
    }
}
