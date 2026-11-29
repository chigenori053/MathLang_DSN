use crate::*;
use mathlang_mirp::knowledge::{KnowledgeSpace, KnowledgeUnit};
use mathlang_mirp::{
    algebra::{scientific::uses_scientific, AlgebraAnswer},
    calculation::{CalculationAnswer, CalculationRequest},
};
use mathlang_verification::{
    counterexample, dsn,
    evidence::{ModelRegistry, VerificationEvidence},
    fixtures, ir, lean,
    proof::*,
};
use std::{collections::BTreeMap, process::Command as Process};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    obligation: ProofObligation,
    recipe: lean::Recipe,
    refutation: bool,
}
fn request(p: &Path) -> Result<Request> {
    let v: Value = read(p)?;
    if v.get("obligation").is_some() {
        decode(v)
    } else {
        Ok(Request {
            obligation: decode(v)?,
            recipe: lean::Recipe::Auto,
            refutation: false,
        })
    }
}
fn dsn_request(p: &Path) -> Result<Request> {
    let bytes = fs::read(p).map_err(|e| Error::new(8, e))?;
    let source = std::str::from_utf8(&bytes).map_err(|e| Error::new(2, e))?;
    if source.trim_start().starts_with(r"\int")
        && mathlang_mirp::algebra::CalculusInput::parse(source)
            .is_ok_and(|input| input.is_antiderivative())
    {
        if source.len() > 8192 {
            return Err(Error::new(6, "DSN proposition exceeds 8192 bytes"));
        }
        let mut computed = json!({"result": {}});
        run_algebra(source, false, true, &mut computed)?;
        return decode(computed["result"]["proof_request"].take());
    }
    Ok(Request {
        obligation: formula_input::obligation(source)?,
        recipe: lean::Recipe::Auto,
        refutation: false,
    })
}
fn knowledge_units(p: &Path) -> Result<Vec<KnowledgeUnit>> {
    let v: Value = read(p)?;
    if v.is_array() {
        decode(v)
    } else {
        Ok(vec![decode(v)?])
    }
}
/// The bundled legacy catalogue unless an explicit catalogue is supplied. An explicit catalogue
/// replaces the legacy one; use a cumulative pack (e.g. `all_with_legacy.json`) to keep both.
fn knowledge_space(p: Option<&Path>) -> Result<(KnowledgeSpace, Value)> {
    let Some(p) = p else {
        return Ok((KnowledgeSpace::legacy(), json!("bundled:legacy")));
    };
    let mut space = KnowledgeSpace::empty();
    space
        .register_batch(knowledge_units(p)?)
        .map_err(|x| Error::new(3, x))?;
    Ok((space, json!(p)))
}
fn knowledge_summary(space: &KnowledgeSpace, source: Value) -> Value {
    let formal = space
        .units()
        .filter(|u| dsn::knowledge_retrieval_key(u).is_some())
        .count();
    let mut formats = BTreeMap::<String, usize>::new();
    for u in space.units() {
        let format = if dsn::knowledge_retrieval_key(u).is_some() {
            "MathIR".to_string()
        } else {
            serde_json::from_str::<Value>(&u.conclusion)
                .ok()
                .and_then(|v| v["format"].as_str().map(String::from))
                .unwrap_or_else(|| "DESCRIPTIVE_TEXT".into())
        };
        *formats.entry(format).or_default() += 1;
    }
    json!({"source":source,"units":space.len(),"formal_ir_conclusions":formal,"conclusion_formats":formats,"note":"Only MathIR conclusions are matched against proof goals; Lean statement records and descriptive text are not retrieval keys.","revision":mathlang_verification::hash(&space.units().map(|u|(u.knowledge_id.clone(),u.occurrence_id())).collect::<Vec<_>>())})
}
fn validate(o: &ProofObligation) -> Result<()> {
    o.validate().map_err(|e| Error::new(3, e))
}
fn model(p: &Path) -> Result<MathematicalModel> {
    let m: MathematicalModel = read(p)?;
    ModelRegistry::default()
        .register(m.clone())
        .map_err(|e| Error::new(3, e))?;
    Ok(m)
}
fn normalized_model(m: &MathematicalModel) -> Result<Value> {
    // Normalize only typed expression slots with the existing IR function.
    fn expr(e: &mut ir::MathExpr) -> Result<()> {
        *e = serde_json::from_str(&ir::normalized(e).map_err(|e| Error::new(3, e))?)
            .map_err(|e| Error::new(9, e))?;
        Ok(())
    }
    fn assumptions(a: &mut [Assumption]) -> Result<()> {
        for a in a {
            expr(&mut a.proposition)?;
        }
        Ok(())
    }
    let mut m = m.clone();
    for e in m.definitions.values_mut().chain(m.invariants.iter_mut()) {
        expr(e)?;
    }
    assumptions(&mut m.assumptions)?;
    for o in &mut m.proof_obligations {
        expr(&mut o.goal)?;
        for a in &mut o.context.assumptions {
            expr(a)?;
        }
        assumptions(&mut o.assumptions)?;
    }
    Ok(json!(m))
}
fn set_model(e: &mut Value, m: &MathematicalModel) {
    e["model_id"] = json!(m.model_id);
    e["model_revision"] = json!(m.revision);
}
fn set_obligation(e: &mut Value, o: &ProofObligation) {
    e["model_id"] = json!(o.model_id);
    e["model_revision"] = json!(o.model_revision);
}
fn resource_error(message: String) -> Error {
    let code = if message.contains("budget") {
        6
    } else if message.contains("unsupported") || message.contains("requires Bool") {
        4
    } else {
        3
    };
    Error::new(code, message)
}

fn run_matrix_ir(source: &str, e: &mut Value) -> Result<()> {
    if source.len() > 8192 {
        return Err(Error::new(6, "DSN expression exceeds 8192 bytes"));
    }
    let expression = if source.contains('=') {
        formula_input::obligation(source)?.goal
    } else {
        crate::matrix_input::term(source)?
    };
    let ty = ir::Context::default()
        .infer(&expression)
        .map_err(|e| Error::new(3, e))?;
    e["result"] = json!({
        "math_ir": {"expression": &expression, "type": ty},
        "verification": {"status": "SYMBOLIC"},
        "dsn_notation": formula_display::render(&expression)
    });
    Ok(())
}

fn density_trace_request(e: &mut Value) -> Result<()> {
    use mathlang_mirp::quantum::{QuantumOutcome, QuantumState};
    let answer: CalculationAnswer =
        serde_json::from_value(e["result"]["answer"].clone()).map_err(|e| Error::new(9, e))?;
    let entries = match answer {
        CalculationAnswer::Quantum { result } => match result.outcome {
            QuantumOutcome::DensityMatrix { state, .. }
            | QuantumOutcome::Mix { state, .. }
            | QuantumOutcome::Unitary {
                state: QuantumState::Mixed(state),
                ..
            } => Some(state.entries),
            _ => None,
        },
        _ => None,
    }
    .ok_or_else(|| Error::new(4, "--emit-ir for JSON requires a calculated density matrix"))?;
    // Lean derives the trace from these entries. The calculation's reported trace is not a premise.
    let goal = ir::MathExpr::eq(
        ir::MathExpr::Trace(Box::new(ir::MathExpr::Constant(
            ir::Constant::MatrixLiteral(entries),
        ))),
        ir::MathExpr::Constant(ir::Constant::One(ir::MathType::Complex)),
    );
    let obligation = formula_input::from_goal(goal);
    validate(&obligation)?;
    e["result"]["math_ir"] =
        json!({"expression": &obligation.goal, "type": ir::MathType::Proposition});
    e["result"]["proof_request"] = json!(Request {
        obligation,
        recipe: lean::Recipe::Auto,
        refutation: false,
    });
    Ok(())
}

fn run_algebra(source: &str, math_output: bool, emit_ir: bool, e: &mut Value) -> Result<()> {
    if emit_ir && crate::matrix_input::uses_matrix_notation(source, &BTreeMap::new()) {
        return run_matrix_ir(source, e);
    }
    let mut child = Process::new(std::env::current_exe().map_err(|e| Error::new(5, e))?);
    child.arg("__algebra-worker");
    let output = crate::process::capture_with_input(
        &mut child,
        std::time::Duration::from_secs(300),
        Some(source.as_bytes().to_vec()),
    )?;
    e["result"] = serde_json::from_slice(&output.stdout).map_err(|e| Error::new(5, e))?;
    if !output.status.success() {
        return Err(Error::new(
            output.status.code().unwrap_or(5),
            &e["result"]["diagnostic"],
        ));
    }
    let answer =
        serde_json::from_value(e["result"]["answer"].clone()).map_err(|e| Error::new(9, e))?;
    if let AlgebraAnswer::Scientific { result } = &answer {
        if let Some(equal) = result.claim.as_ref().and_then(|claim| claim.equal) {
            e["result"]["relation_holds"] = json!(equal);
        }
        if emit_ir {
            if result.name.is_some() {
                return Err(Error::new(
                    4,
                    "--emit-ir supports scientific expressions and equalities",
                ));
            }
            let expression = ir::from_scientific(&result.expression);
            let expression = match &result.claim {
                Some(claim) => ir::MathExpr::eq(expression, ir::from_scientific(&claim.right)),
                None => expression,
            };
            let mut context = ir::Context::default();
            if let Some(variable) = &result.variable {
                context
                    .variables
                    .insert(variable.clone(), ir::MathType::Real);
            }
            let ty = context.infer(&expression).map_err(|e| Error::new(3, e))?;
            e["result"]["math_ir"] = json!({"expression": expression, "type": ty});
            if !context.variables.is_empty() {
                e["result"]["math_ir"]["context"] = json!(context);
            }
        }
    } else if e["result"]["trace"]["operation"] == "SUM" {
        if let Some(holds) = e["result"]["trace"]["relation_holds"].as_bool() {
            e["result"]["relation_holds"] = json!(holds);
        }
        if emit_ir {
            let expression = formula_input::finite_sum(source, &BTreeMap::new())?;
            let ty = ir::Context::default()
                .infer(&expression)
                .map_err(|e| Error::new(3, e))?;
            e["result"]["math_ir"] = json!({"expression": expression, "type": ty});
        }
    } else if matches!(
        e["result"]["trace"]["operation"].as_str(),
        Some("DIFFERENTIATE" | "DEFINITE_INTEGRAL")
    ) {
        if let Some(holds) = e["result"]["trace"]["relation_holds"].as_bool() {
            e["result"]["relation_holds"] = json!(holds);
        }
        if emit_ir {
            let slope = if e["result"]["trace"]["operation"] == "DIFFERENTIATE" {
                mathlang_mirp::algebra::derivative_value(&answer).map_err(|e| Error::new(4, e))?
            } else {
                None
            };
            let expression = formula_input::calculus(source, slope)?;
            let ty = ir::Context::default()
                .infer(&expression)
                .map_err(|e| Error::new(3, e))?;
            e["result"]["math_ir"] = json!({"expression": expression, "type": ty});
        }
    } else if emit_ir && e["result"]["trace"]["operation"] == "ANTIDERIVATIVE" {
        let obligation = formula_input::antiderivative(source, &answer)?;
        e["result"]["math_ir"] =
            json!({"expression": &obligation.goal, "type": ir::MathType::Proposition});
        e["result"]["proof_request"] = json!(Request {
            obligation,
            recipe: lean::Recipe::Antiderivative,
            refutation: false,
        });
    } else if emit_ir {
        return Err(Error::new(
            4,
            "--emit-ir supports finite sums, first derivatives, integrals and scientific expressions",
        ));
    }
    e["result"]["dsn_notation"] = json!(notation::render_algebra(&answer, math_output));
    Ok(())
}

pub(crate) fn compute_dsn(source: &str, emit_ir: bool, e: &mut Value) -> Result<()> {
    if emit_ir && crate::matrix_input::uses_matrix_notation(source, &BTreeMap::new()) {
        return run_matrix_ir(source, e);
    }
    if [r"\sum", r"\frac{d}", r"\int"]
        .iter()
        .any(|prefix| source.trim_start().starts_with(prefix))
        || uses_scientific(source)
    {
        return run_algebra(source, true, emit_ir, e);
    }
    let parsed = notation::parse_exact(source)?;
    let (request, relation) = parsed.calculation()?;
    let math_ir = if emit_ir {
        let expression = parsed.math_ir();
        let ty = ir::Context::default()
            .infer(&expression)
            .map_err(|e| Error::new(3, e))?;
        Some(json!({"expression": expression, "type": ty}))
    } else {
        None
    };
    run_compute(request, relation, true, e)?;
    if let Some(math_ir) = math_ir {
        e["result"]["math_ir"] = math_ir;
    }
    Ok(())
}

fn run_compute(
    request: CalculationRequest,
    relation: Option<notation::Comparison>,
    render_math: bool,
    e: &mut Value,
) -> Result<()> {
    request.validate().map_err(|e| Error::new(4, e))?;
    let mut child = Process::new(std::env::current_exe().map_err(|e| Error::new(5, e))?);
    // The request travels over stdin: large matrices exceed the per-argument argv limit.
    child.args(["__compute-worker", "-"]);
    let body = serde_json::to_vec(&request).map_err(|e| Error::new(9, e))?;
    let output = crate::process::capture_with_input(
        &mut child,
        std::time::Duration::from_secs(300),
        Some(body),
    )?;
    e["result"] = serde_json::from_slice(&output.stdout).map_err(|e| Error::new(5, e))?;
    if !output.status.success() {
        return Err(Error::new(
            output
                .status
                .code()
                .filter(|c| (2..=9).contains(c))
                .unwrap_or(5),
            format!("calculation failed: {}", e["result"]["diagnostic"]),
        ));
    }
    if render_math {
        let answer =
            serde_json::from_value(e["result"]["answer"].clone()).map_err(|e| Error::new(9, e))?;
        if let (Some(relation), CalculationAnswer::ExactComparison { comparison }) =
            (relation, &answer)
        {
            e["result"]["relation_holds"] = json!(relation.holds(comparison.ordering.clone()));
        }
        e["result"]["dsn_notation"] = json!(calculation_display::render(&answer));
    }
    Ok(())
}

pub fn execute(cli: &Cli, config: &Config, format: Format, e: &mut Value) -> Result<()> {
    if matches!(format, Format::Graph)
        && !matches!(
            cli.command,
            Command::Algebra { .. }
                | Command::Solve {
                    input_notation: SolveNotation::Dsn,
                    ..
                }
        )
    {
        return Err(Error::new(4, "graph export requires algebra or DSN solve"));
    }
    if format.math()
        && !matches!(
            cli.command,
            Command::Algebra { .. }
                | Command::Compute { .. }
                | Command::Solve {
                    input_notation: SolveNotation::Dsn,
                    ..
                }
                | Command::Proof {
                    action: ProofAction::Plan { .. }
                }
                | Command::Verify { .. }
        )
    {
        return Err(Error::new(
            4,
            "math export requires compute, algebra, DSN solve, proof plan, or verify",
        ));
    }
    match &cli.command {
        Command::Serve { .. } => {
            return Err(Error::new(9, "serve runs outside the command envelope"))
        }
        Command::Model { action } => {
            let (input, op) = match action {
                ModelAction::Check { input } => (input, "check"),
                ModelAction::Inspect { input } => (input, "inspect"),
                ModelAction::Normalize { input } => (input, "normalize"),
            };
            let m = model(input)?;
            set_model(e, &m);
            e["result"] = match op {
                "check" => {
                    json!({"valid":true,"content_hash":m.content_hash(),"obligations":m.proof_obligations.iter().map(|o|o.context.check(&o.goal)).collect::<Vec<_>>()})
                }
                "normalize" => normalized_model(&m)?,
                _ => json!({"model":m,"content_hash":m.content_hash()}),
            };
        }
        Command::Verify {
            input,
            knowledge,
            input_notation,
        } => verify(
            cli,
            config,
            e,
            input,
            knowledge.as_deref(),
            *input_notation == InputNotation::Dsn,
            format.math(),
        )?,
        Command::Proof { action } => {
            let (input, plan, knowledge, dsn_output, dsn_input) = match action {
                ProofAction::Plan {
                    input,
                    knowledge,
                    dsn_output,
                    input_notation,
                } => (
                    input,
                    true,
                    knowledge.as_deref(),
                    *dsn_output,
                    *input_notation == InputNotation::Dsn,
                ),
                ProofAction::Counterexample { input } => (input, false, None, false, false),
            };
            let r = if dsn_input {
                dsn_request(input)?
            } else {
                request(input)?
            };
            validate(&r.obligation)?;
            set_obligation(e, &r.obligation);
            e["formal_status"] = json!(FormalStatus::Unknown);
            e["result"] = if plan {
                let (space, _) = knowledge_space(knowledge)?;
                json!(dsn::plan(&r.obligation, &space, 1000).map_err(resource_error)?)
            } else {
                json!({"obligation":r.obligation,"candidates":counterexample::search_finite(&r.obligation,1000).map_err(resource_error)?,"note":"Candidates only; REFUTED requires verify with a checked whole-statement negation."})
            };
            if dsn_input {
                e["result"]["obligation"] = json!(r.obligation);
                e["result"]["lean_statement"] =
                    json!(lean::statement(&r.obligation, false).map_err(resource_error)?);
            }
            if dsn_output || format.math() {
                e["result"]["dsn_notation"] = json!(render_obligations([&r.obligation]));
            }
        }
        Command::Solve {
            problem,
            input_notation,
            check_solutions,
            within,
        } => {
            let dsn = *input_notation == SolveNotation::Dsn;
            if dsn && problem.trim_start().starts_with(r"\begin{cases}") {
                if check_solutions.is_some() || within.is_some() {
                    return Err(Error::new(
                        4,
                        "solution-set and interval flags require a quadratic equation",
                    ));
                }
                return run_algebra(problem, format.math(), false, e);
            }
            if !dsn && (check_solutions.is_some() || within.is_some()) {
                return Err(Error::new(
                    2,
                    "--check-solutions and --within require --input-notation dsn",
                ));
            }
            let submitted = check_solutions
                .as_deref()
                .map(notation::parse_solution_set)
                .transpose()?;
            let interval = within
                .as_deref()
                .map(notation::parse_interval)
                .transpose()?;
            let worker = if dsn {
                "__solve-dsn-worker"
            } else {
                "__solve-worker"
            };
            let binary = std::env::current_exe().map_err(|x| Error::new(5, x))?;
            let mut child = Process::new(binary);
            child.args([worker, problem]);
            let output = crate::process::capture(&mut child, std::time::Duration::from_secs(300))?;
            e["result"] = serde_json::from_slice(&output.stdout).map_err(|x| {
                Error::new(
                    5,
                    format!(
                        "solver protocol failure: {x}; {}",
                        String::from_utf8_lossy(&output.stderr)
                    ),
                )
            })?;
            if !output.status.success() {
                return Err(Error::new(
                    output
                        .status
                        .code()
                        .filter(|c| (2..=9).contains(c))
                        .unwrap_or(5),
                    "existing MIRP solver did not complete; inspect result diagnostics",
                ));
            }
            if dsn {
                let result = serde_json::from_value(e["result"]["result"].clone())
                    .map_err(|e| Error::new(9, e))?;
                let mut text = notation::render_solution(&result)?;
                if submitted.is_some() || interval.is_some() {
                    let roots = notation::solution_expressions(&result)?;
                    if let Some(submitted) = submitted {
                        let matches =
                            mathlang_mirp::exact::equal_expression_sets(&roots, &submitted)
                                .map_err(|e| Error::new(4, e))?;
                        e["result"]["solution_check"] = json!({"matches":matches});
                        text.push_str(if matches {
                            "\n\\text{提出した解集合は一致}"
                        } else {
                            "\n\\text{提出した解集合は不一致}"
                        });
                    }
                    if let Some(interval) = interval {
                        let mut values = Vec::new();
                        for root in roots {
                            if interval.contains(&root)? {
                                values.push(notation::render(&root));
                            }
                        }
                        let restricted = notation::solution_set(values);
                        e["result"]["interval_solutions"] = json!(restricted);
                        text.push_str(&format!("\n\\text{{指定区間内の解}}\\quad {restricted}"));
                    }
                }
                e["result"]["dsn_notation"] = json!(text);
            }
        }
        Command::Algebra {
            expression,
            emit_ir,
        } => run_algebra(expression, format.math(), *emit_ir, e)?,
        Command::Numerical { input } => {
            let request: mathlang_verification::numerical::Request = read(input)?;
            request.validate().map_err(|e| Error::new(4, e))?;
            let mut child = Process::new(std::env::current_exe().map_err(|e| Error::new(5, e))?);
            child.args([
                "__numerical-worker",
                &serde_json::to_string(&request).map_err(|e| Error::new(9, e))?,
            ]);
            let output = crate::process::capture(&mut child, std::time::Duration::from_secs(300))?;
            e["result"] = serde_json::from_slice(&output.stdout).map_err(|e| Error::new(5, e))?;
            if !output.status.success() {
                return Err(Error::new(
                    9,
                    "independent floating-point calculation check failed",
                ));
            }
        }
        Command::Compute {
            input,
            input_notation,
            dsn_output,
            emit_ir,
        } => {
            let (request, relation): (CalculationRequest, _) = match input_notation {
                InputNotation::Json => (read(input)?, None),
                InputNotation::Dsn => {
                    let bytes = fs::read(input).map_err(|e| Error::new(8, e))?;
                    let source = std::str::from_utf8(&bytes).map_err(|e| Error::new(2, e))?;
                    return compute_dsn(source, *emit_ir, e);
                }
            };
            run_compute(
                request,
                relation,
                *dsn_output || *input_notation == InputNotation::Dsn || format.math(),
                e,
            )?;
            if *emit_ir {
                density_trace_request(e)?;
            }
        }
        Command::Knowledge { action } => match action {
            KnowledgeAction::Update { .. } => {
                return Err(Error::new(4, "Knowledge update is OUT_OF_SCOPE in v0.1"))
            }
            KnowledgeAction::Inspect { input } => {
                let (space, source) = knowledge_space(Some(input))?;
                e["result"] = json!({"knowledge":space.units().map(|u|json!({"unit":u,"occurrence_id":u.occurrence_id(),"formal_retrieval":dsn::knowledge_retrieval_key(u).is_some(),"revision":1,"revision_scope":"initial import; historical revision requires ModelRegistry"})).collect::<Vec<_>>(),"summary":knowledge_summary(&space,source)});
            }
            KnowledgeAction::Impact { input, revision } => {
                if *revision == 0 {
                    return Err(Error::new(2, "revision must be positive"));
                }
                let registry = registry(input)?;
                let mut models = vec![];
                for (id, revisions) in registry.models() {
                    let Some(old) = revisions.get(revision) else {
                        continue;
                    };
                    let latest = registry.snapshot(id);
                    let mut affected = vec![];
                    // Core is_current includes transitive model and Knowledge dependency invalidation.
                    for (other, rs) in registry.models() {
                        let m = rs
                            .values()
                            .last()
                            .ok_or_else(|| Error::new(7, "empty revision history"))?;
                        let mut stale = vec![];
                        for o in &m.proof_obligations {
                            let candidate = VerificationEvidence::unresolved(
                                o,
                                FormalStatus::Unknown,
                                "dependency inspection",
                            )
                            .map_err(|x| Error::new(7, x))?;
                            if !registry.is_current(&candidate) {
                                stale.push(o.id.clone());
                            }
                        }
                        if !stale.is_empty() {
                            affected.push(json!({"model_id":other,"stale_obligations":stale}));
                        }
                    }
                    models.push(json!({"model_id":id,"selected_revision":old.revision,"latest":latest,"dependencies":old.dependencies,"obligations":old.proof_obligations,"stale_targets":affected}));
                }
                if models.is_empty() {
                    return Err(Error::new(7, "revision not found in registry"));
                }
                e["result"] = json!({"models":models,"note":"Read-only dependency inspection; no revision updates or Evidence writes."});
            }
        },
        Command::Compare { left, right } => {
            let a = model(left)?;
            let b = model(right)?;
            let av = json!(a);
            let bv = json!(b);
            let fields = [
                "model_id",
                "revision",
                "definitions",
                "assumptions",
                "operations",
                "invariants",
                "proof_obligations",
                "dependencies",
            ];
            let differences: Vec<_> = fields
                .into_iter()
                .filter(|k| av[*k] != bv[*k])
                .map(|k| json!({"field":k,"left":av[k],"right":bv[k]}))
                .collect();
            let conditions = a.assumptions == b.assumptions
                && a.dependencies == b.dependencies
                && a.proof_obligations
                    .iter()
                    .map(|o| (&o.goal, &o.context, &o.assumptions, &o.dependencies))
                    .eq(b
                        .proof_obligations
                        .iter()
                        .map(|o| (&o.goal, &o.context, &o.assumptions, &o.dependencies)));
            e["result"] = json!({"comparability":if conditions {"CONDITIONALLY_COMPARABLE"}else{"NOT_COMPARABLE"},"comparison_scope":"IR structure and declared conditions; execution environments unavailable","differences":differences,"formal_evidence":compare_evidence(&a,left,&b,right)?,"environment_comparability":"UNKNOWN: no execution environment supplied","mathematical_equivalence":"UNKNOWN","ranking":null,"note":"Structural comparison only; equality of hashes or IR does not prove mathematical equivalence."});
        }
        Command::Evidence { action } => {
            let (input, obligation, reg) = match action {
                EvidenceAction::Show {
                    input,
                    obligation,
                    registry,
                }
                | EvidenceAction::Validate {
                    input,
                    obligation,
                    registry,
                } => (input, obligation, registry),
            };
            let (proof, o) = load_evidence(input, obligation.as_deref())?;
            let current = reg
                .as_ref()
                .map(|p| registry(p).map(|r| r.is_current(&proof)))
                .transpose()?;
            set_obligation(e, &o);
            e["formal_status"] = json!(proof.result());
            e["evidence"]["reference"] = json!(input);
            e["result"] = json!({"evidence":proof,"integrity":"VALID","revision_current":current,"authenticity":"NOT_ESTABLISHED_BY_HASH"});
            if current == Some(false) {
                return Err(Error::new(
                    7,
                    "Evidence is stale against supplied ModelRegistry",
                ));
            }
        }
        Command::Doctor => e["result"] = doctor(config),
        Command::Pipeline {
            input,
            knowledge,
            lean_isolation,
        } => pipeline(cli, config, e, input, knowledge.as_deref(), *lean_isolation)?,
    }
    Ok(())
}
fn registry(p: &Path) -> Result<ModelRegistry> {
    let r: ModelRegistry = read(p)?;
    let mut rebuilt = ModelRegistry::default();
    // Revalidate deserialized histories with the existing register contract.
    for revisions in r.models().values() {
        for m in revisions.values() {
            rebuilt.register(m.clone()).map_err(|x| Error::new(7, x))?;
        }
    }
    Ok(r)
}
fn load_evidence(
    p: &Path,
    explicit: Option<&Path>,
) -> Result<(VerificationEvidence, ProofObligation)> {
    safe_path(p)?;
    let raw: Value = read::<VerificationEvidence>(&p.join("evidence.json"))
        .map(|v| json!(v))
        .map_err(|x| Error::new(7, x.message))?;
    let id = raw["obligation_id"]
        .as_str()
        .ok_or_else(|| Error::new(7, "missing obligation ID"))?;
    let mut o = None;
    let paths: Vec<_> = if let Some(p) = explicit {
        vec![p.to_path_buf()]
    } else {
        p.ancestors()
            .take(4)
            .map(|p| p.join("proof_obligations.json"))
            .filter(|p| p.exists())
            .collect()
    };
    for path in paths {
        let v: Value = read(&path).map_err(|x| Error::new(7, x.message))?;
        let values = if let Some(a) = v.as_array() {
            a.clone()
        } else if v.get("obligation").is_some() {
            vec![v["obligation"].clone()]
        } else {
            vec![v]
        };
        for v in values {
            if v["id"] == id && v["model_revision"] == raw["model_revision"] {
                o = Some(decode::<ProofObligation>(v).map_err(|x| Error::new(7, x.message))?);
            }
        }
    }
    let o =
        o.ok_or_else(|| Error::new(7, "target obligation unavailable; supply --obligation PATH"))?;
    validate(&o).map_err(|x| Error::new(7, x.message))?;
    let artifacts = raw["artifact_hashes"]
        .as_object()
        .ok_or_else(|| Error::new(7, "missing artifact hashes"))?;
    for name in artifacts.keys() {
        safe_path(&p.join(name)).map_err(|x| Error::new(7, x.message))?;
    }
    let proof = VerificationEvidence::load(p, &o).map_err(|x| Error::new(7, x))?;
    Ok((proof, o))
}
fn compare_evidence(
    a: &MathematicalModel,
    ap: &Path,
    b: &MathematicalModel,
    bp: &Path,
) -> Result<Value> {
    fn refs(m: &MathematicalModel, input: &Path) -> Vec<Value> {
        m.proof_obligations.iter().flat_map(|o|o.evidence_refs.iter().map(move |reference| {
            let p=input.parent().unwrap_or(Path::new(".")).join(reference);
            match load_evidence(&p,None) {
                Ok((e,target)) if target.id==o.id && e.matches(o).is_ok()=>json!({"reference":reference,"integrity":"VALID","status":e.result(),"revision_currency":"UNKNOWN_WITHOUT_REGISTRY"}),
                _=>json!({"reference":reference,"integrity":"INVALID_OR_UNAVAILABLE"})
            }
        })).collect()
    }
    Ok(json!({"left":refs(a,ap),"right":refs(b,bp)}))
}
fn render_obligations<'a>(obligations: impl IntoIterator<Item = &'a ProofObligation>) -> String {
    obligations
        .into_iter()
        .flat_map(|o| {
            o.assumptions
                .iter()
                .map(|a| &a.proposition)
                .chain([&o.goal])
        })
        .map(formula_display::render)
        .collect::<Vec<_>>()
        .join("\n")
}

fn verify(
    cli: &Cli,
    config: &Config,
    e: &mut Value,
    input: &str,
    knowledge: Option<&Path>,
    dsn_input: bool,
    math_output: bool,
) -> Result<()> {
    let (space, knowledge_source) = knowledge_space(knowledge)?;
    let fixture_set = !dsn_input && input == "usm";
    let cases = if dsn_input {
        vec![dsn_request(Path::new(input))?]
    } else if fixture_set {
        let mut c = fixtures::usm();
        c.extend(fixtures::auxiliary());
        c.into_iter()
            .map(|(obligation, recipe, refutation)| Request {
                obligation,
                recipe,
                refutation,
            })
            .collect::<Vec<_>>()
    } else {
        vec![request(Path::new(input))?]
    };
    for r in &cases {
        validate(&r.obligation)?;
    }
    let out = cli.output.clone().unwrap_or_else(|| {
        config
            .evidence
            .directory
            .join(e["run_id"].as_str().unwrap_or("run"))
    });
    new_directory(&out)?;
    e["evidence"]["reference"] = json!(out);
    let obligations: Vec<_> = cases.iter().map(|r| r.obligation.clone()).collect();
    save(&out.join("proof_obligations.json"), &obligations)?;
    save(&out.join("configuration.json"), config)?;
    let binary = std::env::current_exe().map_err(|x| Error::new(5, x))?;
    save(
        &out.join("environment.json"),
        &json!({"cli_version":env!("CARGO_PKG_VERSION"),"binary_sha256":hash_bytes(&fs::read(binary).map_err(|x|Error::new(8,x))?),"rust":probe("rustc",&["--version"],Path::new(ROOT)),"reason":probe("reason",&["--version"],Path::new(ROOT)),"lean":lean::LEAN_VERSION,"mathlib_revision":lean::MATHLIB_REVISION,"configuration":config,"knowledge":knowledge_summary(&space,knowledge_source)}),
    )?;
    let sources = source_manifest()?;
    save(&out.join("source_manifest.json"), &sources)?;

    save(
        &out.join("commands.json"),
        &std::env::args().collect::<Vec<_>>(),
    )?;
    let outcome = (|| {
        let mut results = vec![];
        let mut failure_code = None;
        let repeats = if fixture_set { 3 } else { 1 };
        for repeat in 0..repeats {
            for (i, r) in cases.iter().enumerate() {
                let t = lean::translate(&r.obligation, r.recipe.clone(), r.refutation)
                    .map_err(resource_error)?;
                let proof = VerificationEvidence::verify(
                    &r.obligation,
                    &t,
                    &Path::new(ROOT).join("verification/lean"),
                    &out.join(format!("lean_logs/{repeat}-{i}")),
                )
                .map_err(|x| Error::new(5, x))?;
                let path = proof
                    .persist(
                        &out.join("registry"),
                        &r.obligation,
                        Some(&t.source),
                        Some(include_bytes!("../../verification/lean/Foundation.lean")),
                    )
                    .map_err(|x| Error::new(8, x))?;
                VerificationEvidence::load(&path, &r.obligation).map_err(|x| Error::new(7, x))?;
                let v = json!(proof);
                if v["toolchain"]["timed_out"] == true {
                    failure_code = Some(6);
                } else if proof.result() == FormalStatus::Error && failure_code != Some(6) {
                    failure_code = Some(5);
                }
                results.push(proof);
            }
        }
        save(&out.join("proof_results.json"), &results)?;
        // Retrieval plans are recorded beside the kernel results. The Lean source still comes from
        // the closed recipe; a Knowledge candidate never changes a formal status by itself.
        let mut plans = vec![];
        for (r, proof) in cases.iter().zip(results.iter()) {
            let mut plan = dsn::plan(&r.obligation, &space, 1000).map_err(resource_error)?;
            plan.apply_evidence(&r.obligation, proof)
                .map_err(|x| Error::new(7, x))?;
            plans.push(plan);
        }
        save(&out.join("knowledge_plans.json"), &plans)?;
        e["result"] = json!({"proof_results":results,"repetitions":repeats});
        if math_output {
            e["result"]["dsn_notation"] = json!(render_obligations(&obligations));
        }
        // A set retains individual statuses; never invent a model-wide formal verdict.
        if cases.len() == 1 {
            set_obligation(e, &cases[0].obligation);
            e["formal_status"] = json!(results[0].result());
        }
        if let Some(code) = failure_code {
            return Err(Error::new(code,"verification interrupted or environment failed; inspect persisted kernel diagnostics"));
        }
        Ok(())
    })();
    if let Err(ref error) = outcome {
        save(&out.join("failure.json"), error)?;
    }
    let manifest =
        mathlang_verification::evidence::artifact_manifest(&out).map_err(|x| Error::new(8, x))?;
    save(&out.join("artifact_manifest.json"), &manifest)?;
    outcome
}

fn probe(program: &str, args: &[&str], cwd: &Path) -> Value {
    // Diagnostics use fixed executables and offline arguments only.
    match crate::process::capture(
        Process::new(program).args(args).current_dir(cwd),
        std::time::Duration::from_secs(30),
    ) {
        Ok(o) => {
            json!({"available":o.status.success(),"exit_code":o.status.code(),"stdout":String::from_utf8_lossy(&o.stdout).trim(),"stderr":String::from_utf8_lossy(&o.stderr).trim()})
        }
        Err(x) => json!({"available":false,"error":x.message}),
    }
}
fn doctor(config: &Config) -> Value {
    let root = Path::new(ROOT);
    let mut checks = BTreeMap::new();
    checks.insert("rust", probe("rustc", &["--version"], root));
    checks.insert("reason", probe("reason", &["--version"], root));
    let lean = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".elan/toolchains/leanprover--lean4---v4.35.0/bin/lean");
    checks.insert(
        "lean",
        probe(
            lean.to_str().unwrap_or("/unavailable/lean"),
            &["--version"],
            root,
        ),
    );
    checks.insert(
        "cargo",
        probe(
            "cargo",
            &[
                "metadata",
                "--locked",
                "--offline",
                "--format-version",
                "1",
                "--manifest-path",
                "cli/Cargo.toml",
            ],
            root,
        ),
    );
    // Do not retain the large dependency metadata in the response.
    if checks["cargo"]["available"] == true {
        checks.get_mut("cargo").unwrap()["stdout"] =
            json!("locked offline dependency resolution succeeded");
    }
    let sandbox = probe(
        "/usr/bin/sandbox-exec",
        &[
            "-p",
            "(version 1) (allow default) (deny network*)",
            "/usr/bin/true",
        ],
        root,
    );
    checks.insert("sandbox", sandbox);
    checks.insert("python", probe("python3", &["--version"], root));
    let manifest: Value = fs::read(root.join("verification/lean/lake-manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let mut packages = vec![];
    for p in manifest["packages"].as_array().into_iter().flatten() {
        if let Some(name) = p["name"].as_str() {
            let path = root.join("verification/lean/.lake/packages").join(name);
            let rev = probe("git", &["rev-parse", "HEAD"], &path);
            let clean = probe("git", &["diff", "--quiet", "HEAD", "--"], &path);
            packages.push(json!({"package":name,"expected":p["rev"],"actual":rev["stdout"],"available":rev["available"]==true&&rev["stdout"]==p["rev"]&&clean["available"]==true,"cache_present":path.join(".lake/build/lib/lean").is_dir()}));
        }
    }
    let packages_ok = !packages.is_empty()
        && packages
            .iter()
            .all(|p| p["available"] == true && p["cache_present"] == true);
    let files = [
        "verification/scripts/lean_runner.py",
        "verification/lean/Foundation.lean",
        "verification/lean/Independent.lean",
        "verification/lean/lean-toolchain",
        "mathlang_dsn/reason.toml",
    ];
    let resources: Vec<_> = files
        .iter()
        .map(|name| json!({"path":name,"available":fs::File::open(root.join(name)).is_ok()}))
        .collect();
    let tools_ok = checks.values().all(|v| v["available"] == true);
    let pins_ok = checks["rust"]["stdout"]
        .as_str()
        .is_some_and(|s| s.starts_with("rustc 1.93.1 "))
        && checks["reason"]["stdout"]
            .as_str()
            .is_some_and(|s| s.contains("0.5.6.5"))
        && checks["lean"]["stdout"]
            .as_str()
            .is_some_and(|s| s.contains("version 4.35.0,"));
    let ready =
        tools_ok && pins_ok && packages_ok && resources.iter().all(|v| v["available"] == true);
    json!({"readiness":if ready {"READY"}else if checks["rust"]["available"]==true {"PARTIAL"}else{"NOT_READY"},"cli_version":env!("CARGO_PKG_VERSION"),"checks":checks,"packages":packages,"resources":resources,"configuration":config,"required_reason":"0.5.6.5","mathlib_revision":lean::MATHLIB_REVISION,"source_root":root,"note":"Read-only offline checks; runtime compatibility and formal verification require acceptance tests."})
}

fn source_manifest() -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, p: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        if p.is_dir() {
            for e in fs::read_dir(p).map_err(|x| Error::new(8, x))? {
                walk(root, &e.map_err(|x| Error::new(8, x))?.path(), out)?;
            }
        } else {
            out.insert(
                p.strip_prefix(root)
                    .map_err(|x| Error::new(9, x))?
                    .to_string_lossy()
                    .into_owned(),
                hash_bytes(&fs::read(p).map_err(|x| Error::new(8, x))?),
            );
        }
        Ok(())
    }
    let root = Path::new(ROOT);
    let mut out = BTreeMap::new();
    for name in [
        "cli/src",
        "cli/Cargo.toml",
        "cli/Cargo.lock",
        "mirp/src",
        "mirp/Cargo.toml",
        "mirp/Cargo.lock",
        "verification/src",
        "verification/Cargo.toml",
        "verification/Cargo.lock",
        "verification/scripts",
        "verification/lean/Foundation.lean",
        "verification/lean/Independent.lean",
        "verification/lean/lean-toolchain",
        "verification/lean/lake-manifest.json",
    ] {
        walk(root, &root.join(name), &mut out)?;
    }
    Ok(out)
}

fn pipeline_inputs(input: &str) -> Result<Vec<(String, Value)>> {
    if input == "usm" {
        let mut c = fixtures::usm();
        c.extend(fixtures::auxiliary());
        return Ok(c
            .into_iter()
            .map(|(o, recipe, refutation)| {
                (
                    o.id.clone(),
                    json!({"obligation":o,"recipe":recipe,"refutation":refutation}),
                )
            })
            .collect());
    }
    let p = Path::new(input);
    let files: Vec<PathBuf> = if p.is_dir() {
        let mut fs: Vec<_> = fs::read_dir(p)
            .map_err(|x| Error::new(8, x))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|f| f.extension().is_some_and(|x| x == "json"))
            .collect();
        fs.sort();
        fs
    } else {
        vec![p.to_path_buf()]
    };
    if files.is_empty() {
        return Err(Error::new(
            2,
            "pipeline input directory has no .json requests",
        ));
    }
    let mut out = vec![];
    for f in files {
        let v: Value = read(&f)?;
        let id = v
            .get("obligation")
            .unwrap_or(&v)
            .get("id")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| f.file_stem().unwrap_or_default().to_string_lossy().into());
        out.push((id, v));
    }
    Ok(out)
}
fn pipeline(
    cli: &Cli,
    config: &Config,
    e: &mut Value,
    input: &str,
    knowledge: Option<&Path>,
    isolation: LeanIsolation,
) -> Result<()> {
    use mathlang_verification::pipeline::{self, Attempt, Isolation, Stage2};
    let (space, knowledge_source) = knowledge_space(knowledge)?;
    let cases = pipeline_inputs(input)?;
    let mode = match isolation {
        LeanIsolation::Skip => None,
        LeanIsolation::Sealed => Some(Isolation::Sealed),
        LeanIsolation::LinuxUnsealed => Some(Isolation::LinuxUnsealed),
        LeanIsolation::Auto => Some(Isolation::detect().ok_or_else(|| {
            Error::new(5, "no supported Lean isolation (sandbox-exec or Linux unshare); use --lean-isolation skip")
        })?),
    };
    let out = cli.output.clone().unwrap_or_else(|| {
        config
            .evidence
            .directory
            .join(e["run_id"].as_str().unwrap_or("run"))
    });
    new_directory(&out)?;
    e["evidence"]["reference"] = json!(out);
    save(&out.join("configuration.json"), config)?;
    save(
        &out.join("commands.json"),
        &std::env::args().collect::<Vec<_>>(),
    )?;
    let binary = std::env::current_exe().map_err(|x| Error::new(5, x))?;
    save(
        &out.join("environment.json"),
        &json!({"cli_version":env!("CARGO_PKG_VERSION"),"binary_sha256":hash_bytes(&fs::read(binary).map_err(|x|Error::new(8,x))?),"lean":lean::LEAN_VERSION,"mathlib_revision":lean::MATHLIB_REVISION,"knowledge":knowledge_summary(&space,knowledge_source),"lean_isolation":mode}),
    )?;
    save(&out.join("source_manifest.json"), &source_manifest()?)?;
    // Stage 1: DSN path. Knowledge proof references resolve against the catalogue's pack.
    let pack = knowledge.and_then(pipeline::KnowledgePack::locate);
    let stage1: Vec<_> = cases
        .iter()
        .map(|(id, raw)| pipeline::stage1_with_pack(id, raw, &space, pack.as_ref(), 1000))
        .collect();
    save(&out.join("stage1_results.json"), &stage1)?;
    let outcome = (|| {
        // Stage 2: Lean only for DSN-computable cases.
        let mut stage2 = vec![];
        let project = Path::new(ROOT).join("verification/lean");
        let root = pack.as_ref().map(|p| p.root.as_path());
        for (i, s) in stage1.iter().enumerate() {
            let skipped = |note: &str| Stage2 {
                id: s.id.clone(),
                lean_checked: false,
                isolation: None,
                formal_status: FormalStatus::Unknown,
                build_check: None,
                evidence_id: None,
                note: note.into(),
                attempts: vec![],
                proved_by_knowledge: None,
            };
            let (Some(t), Some(o)) = (&s.translation, &s.obligation) else {
                stage2.push(skipped("not DSN-computable; Lean not run"));
                continue;
            };
            let Some(mode) = mode else {
                stage2.push(skipped("Lean stage skipped by --lean-isolation skip"));
                continue;
            };
            let base = format!(
                "lean/{i}-{}",
                s.id.replace(
                    |c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_',
                    "_"
                )
            );
            // One Lean run; returns (outcome, evidence_id).
            let attempt = |t: &lean::Translation,
                           work: &Path|
             -> Result<(FormalStatus, Option<String>)> {
                match mode {
                    Isolation::Sealed => {
                        let proof =
                            VerificationEvidence::verify_with_knowledge(o, t, &project, work, root)
                                .map_err(|x| Error::new(5, x))?;
                        proof
                            .persist(
                                &out.join("registry"),
                                o,
                                Some(&t.source),
                                Some(include_bytes!("../../verification/lean/Foundation.lean")),
                            )
                            .map_err(|x| Error::new(8, x))?;
                        Ok((proof.result(), Some(proof.evidence_id().into())))
                    }
                    Isolation::LinuxUnsealed => {
                        let check = lean::build_check(t, &project, work, root)
                            .map_err(|x| Error::new(5, x))?;
                        Ok((check.kernel_outcome, None))
                    }
                }
            };
            let mut attempts = vec![];
            let work = out.join(&base);
            let (first, first_id) = attempt(t, &work)?;
            attempts.push(Attempt {
                recipe: t.recipe.clone(),
                lean_module_hash: t.record.lean_module_hash.clone(),
                outcome: first,
                evidence_id: first_id.clone(),
                work: base.clone(),
            });
            let (mut best, mut best_id, mut proved_by) = (first, first_id, None);
            // Knowledge proofs are tried only when the requested recipe did not settle the goal.
            if !matches!(first, FormalStatus::Proved | FormalStatus::Refuted) && !s.refutation {
                for (k, kp) in s.knowledge_proofs.iter().enumerate() {
                    let kt = lean::translate(o, lean::Recipe::Knowledge(kp.clone()), false)
                        .map_err(resource_error)?;
                    let kbase = format!("{base}-knowledge-{k}");
                    let (status, id) = attempt(&kt, &out.join(&kbase))?;
                    attempts.push(Attempt {
                        recipe: kt.recipe.clone(),
                        lean_module_hash: kt.record.lean_module_hash.clone(),
                        outcome: status,
                        evidence_id: id.clone(),
                        work: kbase,
                    });
                    if status == FormalStatus::Proved {
                        (best, best_id, proved_by) = (status, id, Some(kp.knowledge_id.clone()));
                        break;
                    }
                }
            }
            stage2.push(match mode {
                Isolation::Sealed => Stage2 {
                    id: s.id.clone(),
                    lean_checked: true,
                    isolation: Some(mode),
                    formal_status: best,
                    build_check: None,
                    evidence_id: best_id,
                    note: "sealed VerificationEvidence".into(),
                    attempts,
                    proved_by_knowledge: proved_by,
                },
                Isolation::LinuxUnsealed => Stage2 {
                    id: s.id.clone(),
                    lean_checked: true,
                    isolation: Some(mode),
                    formal_status: FormalStatus::Unknown,
                    build_check: Some(best),
                    evidence_id: None,
                    note: "unsealed Linux build check; not Evidence, formal_status stays UNKNOWN"
                        .into(),
                    attempts,
                    proved_by_knowledge: proved_by,
                },
            });
        }
        save(&out.join("stage2_results.json"), &stage2)?;
        let count = |f: &dyn Fn(&Stage2) -> bool| stage2.iter().filter(|s| f(s)).count();
        let mut outcomes = BTreeMap::<String, usize>::new();
        for s in &stage2 {
            if let Some(b) = s.build_check.or(s.lean_checked.then_some(s.formal_status)) {
                *outcomes
                    .entry(json!(b).as_str().unwrap_or_default().to_string())
                    .or_default() += 1;
            }
        }
        let summary = json!({"cases":stage1.len(),"dsn_computable":stage1.iter().filter(|s|s.dsn_computable).count(),
            "blocked":stage1.iter().filter_map(|s|s.blocked_at.map(|b|json!({"id":s.id,"blocked_at":b,"error":s.steps.last().and_then(|x|x.error.clone())}))).collect::<Vec<_>>(),
            "lean_checked":count(&|s|s.lean_checked),"lean_isolation":mode,"sealed":mode==Some(Isolation::Sealed),
            "lean_outcomes":outcomes,"proved_by_knowledge":stage2.iter().filter(|s|s.proved_by_knowledge.is_some()).count(),"knowledge_pack":pack,
            "note":"Stage 2 runs only for DSN-computable cases. Unsealed build checks never set formal_status; only sealed Evidence does."});
        save(&out.join("summary.json"), &summary)?;
        e["result"] = json!({"summary":summary,"stage1":stage1,"stage2":stage2});
        if stage1.len() == 1 && mode == Some(Isolation::Sealed) {
            if let Some(o) = &stage1[0].obligation {
                set_obligation(e, o);
            }
            e["formal_status"] = json!(stage2[0].formal_status);
        }
        Ok(())
    })();
    if let Err(ref error) = outcome {
        save(&out.join("failure.json"), error)?;
    }
    let manifest =
        mathlang_verification::evidence::artifact_manifest(&out).map_err(|x| Error::new(8, x))?;
    save(&out.join("artifact_manifest.json"), &manifest)?;
    outcome
}
