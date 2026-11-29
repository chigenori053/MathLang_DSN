//! Only a closed proof recipe is emitted. Arbitrary Lean commands are never accepted.
use crate::{ir::*, proof::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};
pub const TRANSLATION_VERSION: &str = "mathir-lean/0.1";
pub const MATHLIB_REVISION: &str = "56a005855ea17e0b0958f73ec801ae140b0a1679";
pub const LEAN_VERSION: &str = "4.35.0";
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRecord {
    pub source_ir_hash: String,
    pub source_model_revision: u64,
    pub translation_version: String,
    pub lean_module_hash: String,
    pub mathlib_revision: String,
    pub assumptions: Vec<Assumption>,
    pub semantic_mapping: BTreeMap<String, String>,
    pub validation_status: String,
    pub expected_statement: String,
    pub refutation: bool,
}
/// A kernel-checked Knowledge theorem used as the whole proof (`exact <constant>`).
/// `pack_manifest_sha256` pins the Knowledge pack; the runner compiles the module and its
/// imports from that pack's sources (each checked against the manifest) inside the sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeProof {
    pub knowledge_id: String,
    pub constant: String,
    pub module: String,
    pub pack_manifest_sha256: String,
}
fn lean_name(s: &str) -> bool {
    !s.is_empty()
        && s.split('.').all(|part| {
            let mut c = part.chars();
            c.next()
                .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
                && c.all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '\'')
        })
}
impl KnowledgeProof {
    pub fn validate(&self) -> Result<(), String> {
        if !lean_name(&self.constant)
            || !lean_name(&self.module)
            || self.module.starts_with("Mathlib")
            || ["Foundation", "Independent", "Generated"].contains(&self.module.as_str())
            || self.pack_manifest_sha256.len() != 64
            || !self
                .pack_manifest_sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit())
            || self.knowledge_id.is_empty()
        {
            return Err(format!(
                "invalid Knowledge proof reference: {}",
                self.knowledge_id
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recipe {
    Auto,
    Antiderivative,
    Reflexivity,
    UnitaryNorm,
    ArbitraryNormCounterexample,
    Collision,
    PhaseObservation,
    PhaseCollision,
    Incomplete,
    Knowledge(KnowledgeProof),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Translation {
    pub source: String,
    pub record: TranslationRecord,
    pub recipe: Recipe,
}
fn dim(d: &Dimension) -> String {
    match d {
        Dimension::Fixed(n) => n.to_string(),
        Dimension::Symbol(s) => format!("v_{s}"),
    }
}
pub fn translate_type(t: &MathType) -> Result<String, String> {
    use MathType::*;
    Ok(match t {
        Bool => "Bool".into(),
        Nat => "ℕ".into(),
        Int => "ℤ".into(),
        Rational => "ℚ".into(),
        Real => "ℝ".into(),
        Complex => "ℂ".into(),
        Proposition => "Prop".into(),
        Universe => "Type".into(),
        Abstract(s) if identifier(s) => format!("v_{s}"),
        Finite(n) => format!("Fin {n}"),
        Vector(t, n) => format!("(Fin {} → {})", dim(n), translate_type(t)?),
        Matrix(t, n, m) => format!(
            "Matrix (Fin {}) (Fin {}) {}",
            dim(n),
            dim(m),
            translate_type(t)?
        ),
        Tensor(t, ds) => {
            let mut s = translate_type(t)?;
            for d in ds.iter().rev() {
                s = format!("(Fin {} → {s})", dim(d));
            }
            s
        }
        HilbertSpace(n) => format!("EuclideanSpace ℂ (Fin {})", dim(n)),
        LinearOperator(a, b) => format!("({} →L[ℂ] {})", translate_type(a)?, translate_type(b)?),
        Function(a, b) => format!("({} → {})", translate_type(a)?, translate_type(b)?),
        DensityOperator(n) => format!(
            "{{ m : Matrix (Fin {0}) (Fin {0}) ℂ // m.PosSemidef ∧ m.trace = 1 }}",
            dim(n)
        ),
        _ => return Err("unsupported type/undefined predicate signature".into()),
    })
}
fn complex_literal(value: &mathlang_mirp::quantum::ExactComplex) -> String {
    let rational = |value: &mathlang_mirp::exact::ExactRational| {
        let n = format!("({} : ℝ)", value.numerator);
        if value.denominator == "1" {
            n
        } else {
            format!("({n} / ({} : ℝ))", value.denominator)
        }
    };
    format!(
        "(Complex.mk {} {})",
        rational(&value.real),
        rational(&value.imaginary)
    )
}

fn emit(e: &MathExpr, c: &Context) -> Result<String, String> {
    use MathExpr::*;
    let bin = |a: &MathExpr, op: &str, b: &MathExpr| {
        Ok::<_, String>(format!("({} {op} {})", emit(a, c)?, emit(b, c)?))
    };
    Ok(match e {
        Variable(n) if identifier(n) => format!("v_{n}"),
        Constant(k) => {
            use crate::ir::Constant as C;
            match k {
                C::Bool(b) => b.to_string(),
                C::Pi => "Real.pi".into(),
                C::Euler => "(Real.exp (1 : ℝ))".into(),
                C::ComplexLiteral(value) => complex_literal(value),
                C::VectorLiteral(values) => {
                    format!(
                        "![{}]",
                        values
                            .iter()
                            .map(complex_literal)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
                C::MatrixLiteral(rows) => {
                    let rows = rows
                        .iter()
                        .map(|row| {
                            row.iter()
                                .map(complex_literal)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .collect::<Vec<_>>();
                    format!("!![{}]", rows.join("; "))
                }
                C::RealInteger(n) => format!("({n} : ℝ)"),
                C::Natural(n) => format!("({n} : ℕ)"),
                C::Integer(n) => format!("({n} : ℤ)"),
                C::Rational(n, d) => format!("(({n} : ℚ) / ({d} : ℚ))"),
                C::Zero(t) => format!("(0 : {})", translate_type(t)?),
                C::One(t) | C::Identity(t) => format!("(1 : {})", translate_type(t)?),
                C::IdentityFunction(t) => {
                    format!("(id : {} → {})", translate_type(t)?, translate_type(t)?)
                }
            }
        }
        Add(a, b) => bin(a, "+", b)?,
        Subtract(a, b) => bin(a, "-", b)?,
        Multiply(a, b) => match (c.infer(a)?, c.infer(b)?) {
            (MathType::Complex, MathType::HilbertSpace(_)) => bin(a, "•", b)?,
            _ => bin(a, "*", b)?,
        },
        Divide(a, b) => bin(a, "/", b)?,
        Power(a, b) => bin(a, "^", b)?,
        IntToRational(a) => format!("(↑{} : ℚ)", emit(a, c)?),
        FiniteSum(index, lower, upper, body) => {
            let mut inner = c.clone();
            inner.variables.insert(index.clone(), MathType::Int);
            format!(
                "(Finset.sum (Finset.Icc {} {}) (fun (v_{index} : ℤ) => {}))",
                emit(lower, c)?,
                emit(upper, c)?,
                emit(body, &inner)?
            )
        }
        DerivativeClaim(variable, function, derivative) => {
            let mut inner = c.clone();
            inner.variables.insert(variable.clone(), MathType::Real);
            format!(
                "(∀ (v_{variable} : ℝ), HasDerivAt (fun (v_{variable} : ℝ) => {}) {} v_{variable})",
                emit(function, &inner)?,
                emit(derivative, &inner)?
            )
        }
        IntervalIntegral(variable, lower, upper, body) => {
            let mut inner = c.clone();
            inner.variables.insert(variable.clone(), MathType::Real);
            format!(
                "(intervalIntegral (fun (v_{variable} : ℝ) => {}) {} {} MeasureTheory.volume)",
                emit(body, &inner)?,
                emit(lower, c)?,
                emit(upper, c)?
            )
        }
        RealPower(a, b) => format!("(Real.rpow {} {})", emit(a, c)?, emit(b, c)?),
        Sin(a) | Cos(a) | Tan(a) | Exp(a) | Ln(a) | Log10(a) => {
            let name = match e {
                Sin(_) => "Real.sin",
                Cos(_) => "Real.cos",
                Tan(_) => "Real.tan",
                Exp(_) => "Real.exp",
                Ln(_) => "Real.log",
                Log10(_) => "Real.logb (10 : ℝ)",
                _ => unreachable!(),
            };
            format!("({name} {})", emit(a, c)?)
        }
        Sqrt(a) => format!("(Real.sqrt {})", emit(a, c)?),
        Conjugate(a) => format!("(star {})", emit(a, c)?),
        Norm(a) => format!("‖{}‖", emit(a, c)?),
        InnerProduct(a, b) => format!("(inner ℂ {} {})", emit(a, c)?, emit(b, c)?),
        Adjoint(a) => match c.infer(a)? {
            MathType::Matrix(_, _, _) => format!("({}).conjTranspose", emit(a, c)?),
            _ => format!("({}).adjoint", emit(a, c)?),
        },
        MatrixMultiply(a, b) => match c.infer(a)? {
            MathType::LinearOperator(_, _) => format!("(({}).comp {})", emit(a, c)?, emit(b, c)?),
            _ => bin(a, "*", b)?,
        },
        Trace(a) => {
            if matches!(c.infer(a)?, MathType::DensityOperator(_)) {
                format!("({}).val.trace", emit(a, c)?)
            } else {
                format!("({}).trace", emit(a, c)?)
            }
        }
        Equality(a, b) => bin(a, "=", b)?,
        Inequality(a, b) => bin(a, "≤", b)?,
        LogicalAnd(a, b) => bin(a, "∧", b)?,
        LogicalOr(a, b) => bin(a, "∨", b)?,
        LogicalNot(a) => format!("(¬ {})", emit(a, c)?),
        Implies(a, b) => {
            let mut inner = c.clone();
            inner.assumptions.push(*a.clone());
            format!("({} → {})", emit(a, c)?, emit(b, &inner)?)
        }
        ForAll(n, t, b) | Exists(n, t, b) => {
            let mut ctx = c.clone();
            ctx.variables.insert(n.clone(), t.clone());
            format!(
                "({} (v_{} : {}), {})",
                if matches!(e, ForAll(_, _, _)) {
                    "∀"
                } else {
                    "∃"
                },
                n,
                translate_type(t)?,
                emit(b, &ctx)?
            )
        }
        PositiveSemidefinite(a) => format!("({}).PosSemidef", emit(a, c)?),
        Hermitian(a) => format!("({}).IsHermitian", emit(a, c)?),
        Normalized(a) => format!("(‖{}‖ = 1)", emit(a, c)?),
        Unitary(a) => {
            let x = emit(a, c)?;
            if matches!(c.infer(a)?, MathType::LinearOperator(_, _)) {
                format!("(({x}).adjoint.comp {x} = 1)")
            } else {
                format!("(({x}).conjTranspose * {x} = 1)")
            }
        }
        LinearMap(a) => {
            let x = emit(a, c)?;
            format!("(IsLinearMap ℂ {x})")
        }
        Update(state, key, value) => format!(
            "(Function.update {} {} {})",
            emit(state, c)?,
            emit(key, c)?,
            emit(value, c)?
        ),
        StateTransition(f, x) | Apply(f, x) => format!("({} {})", emit(f, c)?, emit(x, c)?),
        TensorProduct(a, b) => {
            let dims = |t: MathType| match t {
                MathType::Vector(_, n) => vec![n],
                MathType::Tensor(_, ds) => ds,
                _ => unreachable!("type checked tensor"),
            };
            let left = dims(c.infer(a)?);
            let right = dims(c.infer(b)?);
            let binders = left
                .iter()
                .chain(right.iter())
                .enumerate()
                .map(|(i, d)| format!("(tensor_i_{i} : Fin {})", dim(d)))
                .collect::<Vec<_>>()
                .join(" ");
            let apply = |value: String, start: usize, len: usize| {
                format!(
                    "({value} {})",
                    (start..start + len)
                        .map(|i| format!("tensor_i_{i}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            };
            format!(
                "(fun {binders} => {} * {})",
                apply(emit(a, c)?, 0, left.len()),
                apply(emit(b, c)?, left.len(), right.len())
            )
        }
        TensorIndex(a, indices) => format!(
            "({} {})",
            emit(a, c)?,
            indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ),

        _ => return Err("invalid expression identifier".into()),
    })
}
pub fn statement(o: &ProofObligation, refutation: bool) -> Result<String, String> {
    o.validate()?;
    let mut goal = emit(&o.goal, &o.context)?;
    for a in o.context.assumptions.iter().rev() {
        goal = format!("({} → {goal})", emit(a, &o.context)?);
    }
    // Context variables are sorted topologically: abstract types and dimensions precede values.
    let mut vars: Vec<_> = o.context.variables.iter().collect();
    vars.sort_by_key(|(_, t)| {
        if matches!(t, MathType::Universe) {
            0
        } else if matches!(t, MathType::Nat) {
            1
        } else {
            2
        }
    });
    for (n, t) in vars.into_iter().rev() {
        goal = format!("(∀ (v_{n} : {}), {goal})", translate_type(t)?);
    }
    if refutation {
        goal = format!("(¬ {goal})");
    }
    Ok(goal)
}
fn contains_ir_node(
    value: &serde_json::Value,
    matches: &impl Fn(&str, &serde_json::Value) -> bool,
) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| matches(key, value) || contains_ir_node(value, matches)),
        serde_json::Value::Array(items) => items.iter().any(|item| contains_ir_node(item, matches)),
        _ => false,
    }
}

fn radical_radicands(goal: &MathExpr) -> Result<Option<BTreeSet<u32>>, String> {
    fn collect(v: &serde_json::Value, radicands: &mut Option<BTreeSet<u32>>) {
        match v {
            serde_json::Value::Object(fields) => {
                if let Some(arg) = fields.get("Sqrt") {
                    let radicands = radicands.get_or_insert_with(BTreeSet::new);
                    if let Some(n) = arg["Constant"]["RealInteger"]
                        .as_str()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| (2..=200_000_000).contains(n))
                    {
                        radicands.insert(n);
                    }
                }
                for value in fields.values() {
                    collect(value, radicands);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    collect(item, radicands);
                }
            }
            _ => {}
        }
    }
    let mut radicands = None;
    collect(
        &serde_json::to_value(goal).map_err(|e| e.to_string())?,
        &mut radicands,
    );
    Ok(radicands)
}

fn radical_rewrites(radicands: BTreeSet<u32>) -> String {
    let rewrites = radicands
        .into_iter()
        .filter_map(|n| {
            let (factor, remainder) = mathlang_mirp::exact::radical_factors(i64::from(n));
            (factor > 1).then(|| {
                format!(
            "show Real.sqrt ({n} : ℝ) = ({factor} : ℝ) * Real.sqrt {remainder} from by\n    \
             rw [show ({n} : ℝ) = ({factor} : ℝ)^2 * {remainder} by norm_num, \
             Real.sqrt_mul (by norm_num), Real.sqrt_sq (by norm_num)]"
        )
            })
        })
        .collect::<Vec<_>>();
    if rewrites.is_empty() {
        String::new()
    } else {
        format!("simp only [{}] <;> ", rewrites.join(",\n    "))
    }
}

// Build a kernel-checked derivative of the calculated function independently of its proposed slope.
fn antiderivative_proof(o: &ProofObligation, syntax: &serde_json::Value) -> Result<String, String> {
    use MathExpr::*;
    let DerivativeClaim(variable, function, _) = &o.goal else {
        return Err("antiderivative proof requires a derivative claim".into());
    };
    if !o.context.variables.is_empty() || !o.context.assumptions.is_empty() {
        return Err("antiderivative proof requires a closed derivative claim".into());
    }
    fn derive(expr: &MathExpr, variable: &str, context: &Context) -> Result<String, String> {
        let recurse = |child| derive(child, variable, context);
        let binary =
            |a, b, rule| Ok::<_, String>(format!("({}.{} {})", recurse(a)?, rule, recurse(b)?));
        if Context::default().infer(expr) == Ok(MathType::Real) {
            return Ok(format!(
                "(hasDerivAt_const v_{variable} {})",
                emit(expr, context)?
            ));
        }
        match expr {
            Variable(name) if name == variable => Ok(format!("(hasDerivAt_id' v_{variable})")),
            Add(a, b) => binary(a, b, "fun_add"),
            Subtract(a, b) => binary(a, b, "fun_sub"),
            Multiply(a, b) => binary(a, b, "fun_mul"),
            Divide(a, b) if Context::default().infer(b) == Ok(MathType::Real) => {
                Ok(format!("({}.div_const {})", recurse(a)?, emit(b, context)?))
            }
            Power(a, b) if Context::default().infer(b) == Ok(MathType::Nat) => {
                Ok(format!("({}.fun_pow {})", recurse(a)?, emit(b, context)?))
            }
            Exp(a) => Ok(format!("({}.exp)", recurse(a)?)),
            Sin(a) => Ok(format!("({}.sin)", recurse(a)?)),
            Cos(a) => Ok(format!("({}.cos)", recurse(a)?)),
            RealPower(a, b) if matches!(&**a, Constant(crate::ir::Constant::Euler)) => {
                Ok(format!("({}.exp)", recurse(b)?))
            }
            _ => Err("unsupported antiderivative proof rule".into()),
        }
    }
    let mut context = Context::default();
    context.variables.insert(variable.clone(), MathType::Real);
    let proof = derive(function, variable, &context)?;
    let rewrite_e = if contains_ir_node(syntax, &|key, args| {
        key == "RealPower" && args[0]["Constant"].as_str() == Some("Euler")
    }) {
        "  simp only [show ∀ t : ℝ, Real.rpow (Real.exp 1) t = Real.exp t from Real.exp_one_rpow]\n"
    } else {
        ""
    };
    Ok(format!(
        "by\n  intro v_{variable}\n{rewrite_e}  refine HasDerivAt.congr_deriv {proof} ?_\n  ring"
    ))
}

pub fn translate(
    o: &ProofObligation,
    recipe: Recipe,
    refutation: bool,
) -> Result<Translation, String> {
    let goal = statement(o, refutation)?;
    let mut extra_import = String::new();
    let ir = serde_json::to_value((&o.goal, &o.context.assumptions)).map_err(|e| e.to_string())?;
    let scientific = contains_ir_node(&ir, &|key, value| {
        matches!(
            key,
            "Sin" | "Cos" | "Tan" | "Exp" | "Ln" | "Log10" | "RealPower"
        ) || (key == "Constant" && matches!(value.as_str(), Some("Pi" | "Euler")))
    });
    let matrix_literals = contains_ir_node(&ir, &|key, _| {
        matches!(key, "MatrixLiteral" | "VectorLiteral")
    });
    if matrix_literals {
        extra_import.push_str("public import Mathlib.LinearAlgebra.Matrix.Notation\n");
    }
    let finite_sum = contains_ir_node(&ir, &|key, _| key == "FiniteSum");
    let has_derivative = contains_ir_node(&ir, &|key, _| key == "DerivativeClaim");
    let has_integral = contains_ir_node(&ir, &|key, _| key == "IntervalIntegral");
    if has_integral {
        extra_import.push_str("public import Mathlib.Analysis.SpecialFunctions.Integrals.Basic\n");
    } else if has_derivative {
        extra_import
            .push_str("public import Mathlib.Analysis.SpecialFunctions.Trigonometric.Deriv\n");
    }
    if finite_sum {
        extra_import.push_str("public import Mathlib.Data.Int.Interval\npublic import Mathlib.Tactic.NormNum.BigOperators\n");
    }
    if scientific {
        extra_import.push_str("public import Mathlib.Analysis.SpecialFunctions.Trigonometric.Basic\npublic import Mathlib.Analysis.SpecialFunctions.Log.Base\n");
    }

    let radicands = if recipe == Recipe::Auto {
        radical_radicands(&o.goal)?
    } else {
        None
    };
    let has_radicals = radicands.is_some();
    let knowledge_proof;
    let radical_proof;
    let antiderivative;
    let proof=match &recipe {
        Recipe::Antiderivative => {
            if refutation {
                return Err("antiderivative recipe proves the stated equality".into());
            }
            extra_import.push_str("public import Mathlib.Analysis.Calculus.Deriv.Pow\npublic import Mathlib.Tactic.Ring\n");
            antiderivative = antiderivative_proof(o, &ir)?;
            &antiderivative
        },
        Recipe::Reflexivity=>"by\n  intros\n  rfl",
        Recipe::Auto => {
            if matrix_literals {
                "by\n  norm_num [Complex.ext_iff, Matrix.trace, Matrix.diag_apply, Fin.sum_univ_succ]"
            } else if has_integral {
                "by\n  norm_num [integral_sin, integral_cos]"
            } else if has_derivative {
                "by\n  first\n  | exact Real.hasDerivAt_sin\n  | exact Real.hasDerivAt_cos\n  | simp_all"
            } else if finite_sum {
                "by\n  norm_num [Int.Icc_eq_finset_map, Finset.sum_map, Function.Embedding.trans_apply, addLeftEmbedding]"
            } else if scientific {
                "by\n  first\n  | exact Real.log_exp _\n  | exact Real.log_exp\n  | exact Real.sin_sq_add_cos_sq _\n  | exact Real.sin_sq_add_cos_sq\n  | simp_all"
            } else if let Some(radicands) = radicands {
                extra_import.push_str("public import Mathlib.Tactic.NormNum.RealSqrt\npublic import Mathlib.Tactic.Ring\n");
                radical_proof = format!("by\n  intros\n  {}norm_num <;> ring", radical_rewrites(radicands));
                &radical_proof
            } else {
                "by\n  simp_all"
            }
        },
        Recipe::UnitaryNorm=>"by\n  exact Foundation.unitary_norm",
        Recipe::ArbitraryNormCounterexample=>"by\n  exact Foundation.arbitrary_norm_false",
        Recipe::Collision=>"by\n  intro v_A v_B v_E v_D v_x v_y hne hc\n  exact Foundation.collision v_E v_D v_x v_y hne hc",
        Recipe::PhaseCollision=>"by\n  exact Foundation.phase_collision",
        Recipe::PhaseObservation=>"by\n  exact Foundation.phase_observation",
        Recipe::Incomplete=>"by\n  skip",
        Recipe::Knowledge(k)=>{
            k.validate()?;
            if refutation {
                return Err("a Knowledge proof establishes the stated goal; refutation is unsupported".into());
            }
            extra_import.push_str(&format!("public import {}\n", k.module));
            knowledge_proof = format!("by\n  exact {}", k.constant);
            knowledge_proof.as_str()
        }
    };
    let contract = match o.id.as_str() {
        "MV-01" => Some("mv01"),
        "MV-02" if refutation => Some("mv02"),
        "MV-03" => Some("mv03"),
        "MV-04" => Some("mv04"),
        "MV-05" => Some("mv05"),
        "MV-06" => Some("mv06"),
        _ => None,
    };
    let independent = contract.map_or(String::new(), |name| {
        format!("example : Independent.{name} := Generated.target\n")
    });
    // Closed automation can stop at the first successful tactic or proof alternative.
    let tactic_options = if (matrix_literals || has_integral || finite_sum)
        && recipe == Recipe::Auto
    {
        "set_option linter.unusedSimpArgs false in\n"
    } else if has_radicals || ((scientific || has_derivative) && recipe == Recipe::Auto) {
        "set_option linter.unusedTactic false in\nset_option linter.unreachableTactic false in\n"
    } else {
        ""
    };
    let source=format!("module\npublic import Foundation\npublic import Independent\n{extra_import}set_option autoImplicit false\nset_option warningAsError true\nset_option maxRecDepth 1024\nset_option maxHeartbeats 2000000\nnoncomputable section\nopen scoped ComplexOrder\nnamespace Generated\n{tactic_options}public theorem target : {goal} := {proof}\nset_option pp.proofs true in\n#print Generated.target\n#print axioms Generated.target\n{independent}end Generated\n");
    let record = TranslationRecord {
        source_ir_hash: o.source_hash(),
        source_model_revision: o.model_revision,
        translation_version: if matrix_literals {
            "mathir-lean/0.7-matrix-literals".into()
        } else if recipe == Recipe::Antiderivative {
            "mathir-lean/0.6-antiderivative".into()
        } else if has_integral || has_derivative {
            "mathir-lean/0.5-calculus".into()
        } else if finite_sum {
            "mathir-lean/0.4-finite-sum".into()
        } else if scientific {
            "mathir-lean/0.3-scientific".into()
        } else if has_radicals {
            "mathir-lean/0.2-radical".into()
        } else {
            TRANSLATION_VERSION.into()
        },
        lean_module_hash: crate::hash_bytes(source.as_bytes()),
        mathlib_revision: MATHLIB_REVISION.into(),
        assumptions: o.assumptions.clone(),
        semantic_mapping: BTreeMap::from([
            (
                "HilbertSpace".into(),
                "EuclideanSpace ℂ (Fin n), Euclidean norm".into(),
            ),
            (
                "LinearOperator".into(),
                "ContinuousLinearMap ℂ; finite dimensional".into(),
            ),
            (
                "Unitary".into(),
                "adjoint.comp self = 1 (isometry condition)".into(),
            ),
            (
                "Inequality".into(),
                "LE.le, ordered scalar types only".into(),
            ),
            (
                "assumptions/quantifiers".into(),
                "preserved structurally, explicit binders".into(),
            ),
        ]),
        validation_status: if contract.is_some() {
            "STRUCTURAL_AND_INDEPENDENT_KERNEL_CONTRACT".into()
        } else {
            "STRUCTURAL_CHECKED; INDEPENDENT_CASE_AUDIT_REQUIRED".into()
        },
        expected_statement: goal,
        refutation,
    };
    Ok(Translation {
        source,
        record,
        recipe,
    })
}
/// Rebuild from typed input; caller-supplied hashes, statements and revision flags are not trusted.
pub fn audit_translation(o: &ProofObligation, t: &Translation) -> Result<(), String> {
    let expected = translate(o, t.recipe.clone(), t.record.refutation)?;
    if expected.source != t.source || expected.record != t.record {
        return Err("translation/revision/assumption mismatch".into());
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KernelRun {
    pub status: FormalStatus,
    pub diagnostics: Vec<String>,
    pub exit_code: Option<i32>,
    pub commands: Vec<Vec<String>>,
    pub checked_modules: Vec<String>,
    pub elapsed_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub peak_rss_bytes: u64,
    pub sandboxed: bool,
    pub toolchain_verified: bool,
    pub axioms: Vec<String>,
    pub lean_version: String,
    pub mathlib_revision: String,
    pub source_hash: String,
    pub foundation_hash: String,
    pub independent_hash: String,
}
impl KernelRun {
    pub fn infrastructure_error(message: &str) -> Self {
        Self {
            status: FormalStatus::Error,
            diagnostics: vec![message.into()],
            exit_code: None,
            commands: vec![],
            checked_modules: vec![],
            elapsed_ms: 0,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
            peak_rss_bytes: 0,
            sandboxed: false,
            toolchain_verified: false,
            axioms: vec![],
            lean_version: String::new(),
            mathlib_revision: String::new(),
            source_hash: String::new(),
            foundation_hash: String::new(),
            independent_hash: String::new(),
        }
    }
}
/// Runner arguments for a Knowledge recipe; empty for closed recipes.
fn knowledge_args(t: &Translation, knowledge_root: Option<&Path>) -> Result<Vec<String>, String> {
    let Recipe::Knowledge(k) = &t.recipe else {
        return Ok(vec![]);
    };
    k.validate()?;
    let root = knowledge_root.ok_or("Knowledge recipe requires the Knowledge pack directory")?;
    Ok(vec![
        "--knowledge-root".into(),
        root.to_string_lossy().into_owned(),
        "--knowledge-module".into(),
        k.module.clone(),
        "--knowledge-manifest-sha256".into(),
        k.pack_manifest_sha256.clone(),
    ])
}
pub fn run(
    o: &ProofObligation,
    t: &Translation,
    project: &Path,
    out: &Path,
) -> Result<KernelRun, String> {
    run_with_knowledge(o, t, project, out, None)
}
/// Same as `run`; `knowledge_root` is the Knowledge pack directory (holding
/// `package_manifest.json` and `formal/`) required by a Knowledge recipe.
pub fn run_with_knowledge(
    o: &ProofObligation,
    t: &Translation,
    project: &Path,
    out: &Path,
    knowledge_root: Option<&Path>,
) -> Result<KernelRun, String> {
    audit_translation(o, t)?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let source = out.join("Generated.lean");
    std::fs::write(&source, &t.source).map_err(|e| e.to_string())?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lean_runner.py");
    let output = Command::new("python3")
        .arg(script)
        .arg("--project")
        .arg(project)
        .arg("--source")
        .arg(&source)
        .args(knowledge_args(t, knowledge_root)?)
        .output();
    let mut r = match output {
        Err(e) => KernelRun::infrastructure_error(&format!("runner launch: {e}")),
        Ok(output) => match serde_json::from_slice::<KernelRun>(&output.stdout) {
            Ok(r) if output.status.success() => r,
            parsed => {
                let mut r = KernelRun::infrastructure_error(&format!(
                    "runner exit/protocol failure: {:?}",
                    parsed.err()
                ));
                r.stdout = String::from_utf8_lossy(&output.stdout).into();
                r.stderr = String::from_utf8_lossy(&output.stderr).into();
                r
            }
        },
    };
    r.status = assess_kernel(t, &r);
    std::fs::write(
        out.join("kernel.json"),
        serde_json::to_vec_pretty(&r).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(r)
}

/// Parse the target-specific audit independently of the runner's parsed axiom list.
pub fn assess_kernel(t: &Translation, r: &KernelRun) -> FormalStatus {
    if !r.sandboxed
        || !r.toolchain_verified
        || r.source_hash != t.record.lean_module_hash
        || r.mathlib_revision != MATHLIB_REVISION
        || !r.lean_version.contains("version 4.35.0,")
    {
        return FormalStatus::Error;
    }
    if r.timed_out {
        return FormalStatus::Unknown;
    }
    if r.exit_code != Some(0) {
        if !r.checked_modules.iter().any(|s| s == "Foundation")
            || !r.checked_modules.iter().any(|s| s == "Independent")
        {
            return FormalStatus::Error;
        }
        return if r.stdout.contains("lean.unknownIdentifier")
            || r.stdout.contains("unexpected token")
        {
            FormalStatus::Error
        } else {
            FormalStatus::Unknown
        };
    }
    let Some(start) = r.stdout.find("'Generated.target' ") else {
        return FormalStatus::Error;
    };
    let text = &r.stdout[start + "'Generated.target' ".len()..];
    let axioms = if let Some(text) = text.strip_prefix("depends on axioms: [") {
        let Some((list, _)) = text.split_once(']') else {
            return FormalStatus::Error;
        };
        list.split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    } else if text.starts_with("does not depend on any axioms") {
        vec![]
    } else {
        return FormalStatus::Error;
    };
    if axioms != r.axioms
        || axioms
            .iter()
            .any(|a| !["propext", "Classical.choice", "Quot.sound"].contains(&a.as_str()))
    {
        return FormalStatus::Error;
    }
    if t.record.refutation {
        FormalStatus::Refuted
    } else {
        FormalStatus::Proved
    }
}

/// Result of a Lean build check without the sealed sandbox. Never Evidence: no evidence_id,
/// no registry entry, and `formal_status` of the obligation stays UNKNOWN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildCheck {
    /// Kernel outcome under the same judgement as the sealed path (`assess_kernel`), with the
    /// isolation requirement lifted: PROVED/REFUTED mean "the kernel accepted the generated
    /// module with only standard axioms", not sealed formal truth.
    pub kernel_outcome: FormalStatus,
    pub isolation: String,
    pub isolation_diagnostics: Vec<String>,
    pub sealed: bool,
    pub run: KernelRun,
}

/// Run the Lean kernel on a translated module with the explicit Linux unsealed isolation mode.
pub fn build_check(
    t: &Translation,
    project: &Path,
    out: &Path,
    knowledge_root: Option<&Path>,
) -> Result<BuildCheck, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let source = out.join("Generated.lean");
    std::fs::write(&source, &t.source).map_err(|e| e.to_string())?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lean_runner.py");
    let output = Command::new("python3")
        .arg(script)
        .arg("--project")
        .arg(project)
        .arg("--source")
        .arg(&source)
        .arg("--isolation")
        .arg("linux-unsealed")
        .args(knowledge_args(t, knowledge_root)?)
        .output()
        .map_err(|e| format!("runner launch: {e}"))?;
    let raw: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("runner protocol failure: {e}"))?;
    let run: KernelRun = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    let isolation = raw["isolation"].as_str().unwrap_or_default().to_string();
    let isolation_diagnostics: Vec<String> =
        serde_json::from_value(raw["isolation_diagnostics"].clone()).unwrap_or_default();
    let kernel_outcome = if run.status == FormalStatus::Error {
        // The runner itself failed closed (isolation, pins, or a Knowledge module that did
        // not compile): infrastructure error, never a verdict about the generated proof.
        FormalStatus::Error
    } else if run.sandboxed || isolation != "linux-unsealed" {
        // A sealed-mode result must go through VerificationEvidence, never through here.
        FormalStatus::Error
    } else if !isolation_diagnostics.is_empty() {
        // Something outside staging stayed writable: do not report a kernel outcome.
        FormalStatus::Error
    } else {
        let mut probe = run.clone();
        probe.sandboxed = true;
        assess_kernel(t, &probe)
    };
    let check = BuildCheck {
        kernel_outcome,
        isolation,
        isolation_diagnostics,
        sealed: false,
        run,
    };
    std::fs::write(
        out.join("build_check.json"),
        serde_json::to_vec_pretty(&check).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(check)
}
