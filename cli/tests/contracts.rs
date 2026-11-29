use mathlang_verification::{evidence::*, fixtures, ir::*, proof::*};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Command};
fn temp() -> PathBuf {
    let p = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(mathlang_cli::run_id());
    fs::create_dir(&p).unwrap();
    p
}
fn run(args: &[&str], code: i32) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mathlang"))
        .args(["--format", "json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        r.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&r.stdout)
    );
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["schema_version"], "mathlang.cli/0.1");
    v
}
fn write(p: &std::path::Path, v: &impl serde::Serialize) {
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
#[test]
fn exact_calculations_use_knowledge_and_preserve_error_contracts() {
    let directory = temp();
    let input = directory.join("request.json");
    for (request, expected) in [
        (
            json!({"operation":"SIMPLIFY_SQRT","radicand":72}),
            json!({"kind":"RADICAL","coefficient":6,"radicand":2}),
        ),
        (
            json!({"operation":"DESCRIBE_DATA","values":[3,1,2]}),
            json!({"kind":"SUMMARY","count":3,"mean":{"numerator":2,"denominator":1},"median":{"numerator":2,"denominator":1},"lower_quartile":{"numerator":1,"denominator":1},"upper_quartile":{"numerator":3,"denominator":1},"range":2}),
        ),
        (
            json!({"operation":"DATA_VARIANCE","values":[1,2,3]}),
            json!({"kind":"VARIANCE","count":3,"mean":{"numerator":2,"denominator":1},"population_variance":{"numerator":2,"denominator":3},"sample_variance":{"numerator":1,"denominator":1}}),
        ),
    ] {
        write(&input, &request);
        let response = run(&["compute", input.to_str().unwrap()], 0);
        assert_eq!(response["result"]["answer"], expected);
        assert_eq!(response["result"]["verification"]["status"], "VERIFIED");
        assert_eq!(
            response["result"]["verification"]["formal_status"],
            "NOT_CHECKED"
        );
        assert!(response["result"]["explanation"].as_array().unwrap().len() >= 3);
        assert!(response["formal_status"].is_null());
    }
    for request in [
        json!({"operation":"SIMPLIFY_SQRT","radicand":-1}),
        json!({"operation":"DESCRIBE_DATA","values":[]}),
    ] {
        write(&input, &request);
        let response = run(&["compute", input.to_str().unwrap()], 4);
        assert!(response["result"].get("answer").is_none());
    }
    write(
        &input,
        &json!({"operation":"SIMPLIFY_SQRT","radicand":72,"source":"injected"}),
    );
    run(&["compute", input.to_str().unwrap()], 2);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dsn_notation_normalizes_and_round_trips_through_compute() {
    let directory = temp();
    let input = directory.join("expression.dsn");
    let args = [
        "compute",
        input.to_str().unwrap(),
        "--input-notation",
        "dsn",
    ];
    for (source, expected) in [
        (r"\sqrt{72}", r"6 \cdot \sqrt{2}"),
        (
            "\\frac{1}{2}\n - \\frac{1}{2} \\cdot \\sqrt{8}",
            r"\frac{1}{2} - \sqrt{2}",
        ),
        (r"\sqrt{8} - 2 \cdot \sqrt{2}", "0"),
        (r"+\sqrt{2} - 2 \cdot \sqrt{2}", r"-\sqrt{2}"),
        (
            r"-\frac{1}{3} \cdot \sqrt{5} + \sqrt{7}",
            r"-\frac{1}{3} \cdot \sqrt{5} + \sqrt{7}",
        ),
    ] {
        fs::write(&input, source).unwrap();
        let response = run(&args, 0);
        let result = &response["result"];
        assert_eq!(result["verification"]["status"], "VERIFIED");
        assert_eq!(result["dsn_notation"], expected);

        let text = Command::new(env!("CARGO_BIN_EXE_mathlang"))
            .args(args)
            .args(["--format", "text"])
            .output()
            .unwrap();
        assert!(text.status.success(), "{text:?}");
        assert_eq!(
            std::str::from_utf8(&text.stdout).unwrap(),
            format!("{expected}\n")
        );
        fs::write(&input, text.stdout).unwrap();
        assert_eq!(run(&args, 0)["result"]["answer"], result["answer"]);
    }
    fs::remove_dir_all(directory).unwrap();
}

const RADICAL_GOAL: &str = r"\sqrt{8}=2\sqrt{2}";

#[test]
fn dsn_radical_calculation_and_proof_share_the_same_math_ir() {
    let directory = temp();
    let input = directory.join("goal.dsn");
    let input = input.to_str().unwrap();
    let compute = ["compute", input, "--input-notation", "dsn", "--emit-ir"];
    let plan = ["proof", "plan", input, "--input-notation", "dsn"];
    fs::write(input, RADICAL_GOAL).unwrap();
    let calculated = run(&compute, 0);
    let planned = run(&plan, 0);
    assert_eq!(calculated["result"]["relation_holds"], true);
    assert_eq!(calculated["result"]["verification"]["status"], "VERIFIED");
    assert_eq!(calculated["result"]["math_ir"]["type"], "Proposition");
    assert_eq!(
        calculated["result"]["math_ir"]["expression"],
        planned["result"]["obligation"]["goal"]
    );
    assert_eq!(
        planned["result"]["lean_statement"],
        "((Real.sqrt (8 : ℝ)) = ((2 : ℝ) * (Real.sqrt (2 : ℝ))))"
    );
    assert_eq!(planned["formal_status"], "UNKNOWN");

    fs::write(input, r"\frac{\sqrt{9}^{2}}{3}").unwrap();
    let standalone = run(&compute, 0);
    assert_eq!(standalone["result"]["dsn_notation"], "3");
    assert_eq!(standalone["result"]["math_ir"]["type"], "Real");

    for (source, diagnostic) in [
        (r"\sqrt{-1}=0", "radicand"),
        (r"\frac{\sqrt{8}}{2-2}=0", "nonzero"),
    ] {
        fs::write(input, source).unwrap();
        assert!(run(&compute, 4)["error"]["message"]
            .as_str()
            .unwrap()
            .contains(diagnostic));
        let output = directory.join("invalid-evidence");
        let verified = run(
            &[
                "verify",
                input,
                "--input-notation",
                "dsn",
                "--output",
                output.to_str().unwrap(),
            ],
            3,
        );
        assert_ne!(verified["formal_status"], "PROVED");
        assert!(!output.exists());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn dsn_radical_equality_is_proved_and_evidence_can_be_reloaded() {
    let directory = temp();
    let input = directory.join("goal.dsn");
    let output = directory.join("evidence");
    fs::write(&input, RADICAL_GOAL).unwrap();
    let verified = run(
        &[
            "verify",
            input.to_str().unwrap(),
            "--input-notation",
            "dsn",
            "--output",
            output.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(verified["formal_status"], "PROVED", "{verified:#}");
    let registry = output.join("registry");
    let evidence = fs::read_dir(registry)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let reloaded = run(&["evidence", "validate", evidence.to_str().unwrap()], 0);
    assert_eq!(reloaded["formal_status"], "PROVED");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dsn_notation_reports_syntax_and_existing_calculation_limits() {
    let directory = temp();
    let input = directory.join("expression.dsn");
    let args = [
        "compute",
        input.to_str().unwrap(),
        "--input-notation",
        "dsn",
    ];
    for source in [
        r"\frac{1}{2",
        r"\sqrt{\sqrt{2}}",
        r"6\sqrt{2}7",
        r"\sqrt{2} +",
        r"\input{file}",
    ] {
        fs::write(&input, source).unwrap();
        let response = run(&args, 2);
        assert!(response["error"]["message"]
            .as_str()
            .unwrap()
            .contains("at byte"));
        assert!(response["result"].get("dsn_notation").is_none());
    }
    for source in [
        r"\frac{1}{0}".to_owned(),
        r"\sqrt{200000001}".to_owned(),
        r"\sqrt{9223372036854775808}".to_owned(),
        vec!["1"; 33].join(" + "),
    ] {
        fs::write(&input, source).unwrap();
        assert!(run(&args, 4)["result"].get("dsn_notation").is_none());
    }
    let input_max = "9".repeat(80);
    let output = format!("1{}", "0".repeat(80));
    fs::write(&input, format!("{input_max} + 1")).unwrap();
    assert_eq!(run(&args, 0)["result"]["dsn_notation"], output);
    fs::write(&input, output).unwrap();
    run(&args, 4);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dsn_solve_displays_verified_steps_and_distinguishes_unary_minus_from_a_squared_base() {
    for (equation, roots, steps) in [
        (
            "x^{2} - 5x + 6 = 0",
            json!([2, 3]),
            r"x^{2} - 5 \cdot x + 6 = 0
(x - 2) \cdot (x - 3) = 0
x \in \{2, 3\}",
        ),
        (
            "-x^{2} + 4 = 0",
            json!([-2, 2]),
            r"-x^{2} + 4 = 0
-(x + 2) \cdot (x - 2) = 0
x \in \{-2, 2\}",
        ),
        (
            "(-x)^{2} + 4 = 0",
            json!([]),
            r"x^{2} + 4 = 0
D = (0)^{2} - 4 \cdot (1) \cdot (4) = -16
x \in \varnothing",
        ),
        (
            r"2 \cdot (x - 3)^{2} + 7 = 7",
            json!([3]),
            r"2 \cdot x^{2} - 12 \cdot x + 18 = 0
2 \cdot (x - 3)^{2} = 0
x \in \{3\}",
        ),
    ] {
        let args = ["solve", "--input-notation", "dsn", "--", equation];
        let response = run(&args, 0);
        assert_eq!(response["result"]["result"]["status"], "COMPLETE");
        assert_eq!(response["result"]["result"]["answer"], roots);
        assert_eq!(response["result"]["dsn_notation"], steps);
        let text = Command::new(env!("CARGO_BIN_EXE_mathlang"))
            .args(["--format", "text"])
            .args(args)
            .output()
            .unwrap();
        assert!(text.status.success(), "{text:?}");
        assert_eq!(
            String::from_utf8(text.stdout).unwrap(),
            format!("{steps}\n")
        );
    }
    let legacy = run(&["solve", "Solve -x^2 + 4 = 0."], 0);
    assert_eq!(legacy["result"]["result"]["answer"], json!([]));
    assert!(legacy["result"].get("dsn_notation").is_none());
    run(&["solve", "--unknown-flag"], 2);
    for equation in ["x^{3} = 0", "x^{2} + 1", "x^{2} = x^{2} + 1"] {
        let invalid = run(&["solve", "--input-notation", "dsn", equation], 4);
        assert!(invalid["result"].get("dsn_notation").is_none());
    }
}

#[test]
fn dsn_solve_verifies_and_displays_exact_formula_roots() {
    for (equation, substitution, solution, roots) in [
        (
            "x^{2} - 2 = 0",
            r"\frac{0 \pm \sqrt{8}}{2}",
            r"x \in \{-\sqrt{2}, \sqrt{2}\}",
            [(0, -1, 2, 1), (0, 1, 2, 1)].as_slice(),
        ),
        (
            "2x^{2} + 2x - 1 = 0",
            r"\frac{-2 \pm \sqrt{12}}{4}",
            r"x \in \{\frac{-1 - \sqrt{3}}{2}, \frac{-1 + \sqrt{3}}{2}\}",
            &[(-1, -1, 3, 2), (-1, 1, 3, 2)],
        ),
        (
            "-2x^{2} + 2x + 1 = 0",
            r"\frac{-2 \pm \sqrt{12}}{-4}",
            r"x \in \{\frac{1 - \sqrt{3}}{2}, \frac{1 + \sqrt{3}}{2}\}",
            &[(1, -1, 3, 2), (1, 1, 3, 2)],
        ),
        (
            "4x^{2} - 4x + 1 = 0",
            r"\frac{4 \pm \sqrt{0}}{8}",
            r"x \in \{\frac{1}{2}\}",
            &[(1, 0, 1, 2)],
        ),
        (
            "2x^{2} + x - 1 = 0",
            r"\frac{-1 \pm \sqrt{9}}{4}",
            r"x \in \{-1, \frac{1}{2}\}",
            &[(-1, 0, 1, 1), (1, 0, 1, 2)],
        ),
    ] {
        let args = ["solve", "--input-notation", "dsn", "--", equation];
        let response = run(&args, 0);
        let result = &response["result"]["result"];
        let exact = json!(roots
            .iter()
            .map(|&(n, k, r, d)| json!({
                "numerator": n, "radical_coefficient": k, "radicand": r, "denominator": d,
            }))
            .collect::<Vec<_>>());
        assert_eq!(result["status"], "COMPLETE");
        assert_eq!(result["problem_evaluation"]["mathematical_status"], "VALID");
        assert_eq!(result["exact_answer"], exact);
        let validation = result["trace"].as_array().unwrap().last().unwrap();
        assert_eq!(validation["ru_ref"], "ExactRootValidationRU");
        assert_eq!(validation["ruo"]["output"]["roots"], exact);
        assert_eq!(validation["ruo"]["output"]["verified"], true);

        let displayed = response["result"]["dsn_notation"].as_str().unwrap();
        let lines: Vec<_> = displayed.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[1].starts_with("D = "));
        assert_eq!(
            lines[2],
            format!(r"x = \frac{{-b \pm \sqrt{{D}}}}{{2 \cdot a}} = {substitution}")
        );
        assert_eq!(lines[3], solution);
        let text = Command::new(env!("CARGO_BIN_EXE_mathlang"))
            .args(["--format", "text"])
            .args(args)
            .output()
            .unwrap();
        assert!(text.status.success(), "{text:?}");
        assert_eq!(
            String::from_utf8(text.stdout).unwrap(),
            format!("{displayed}\n")
        );
    }
    let legacy = run(&["solve", "Solve x^2 - 2 = 0."], 0);
    assert_eq!(legacy["result"]["result"]["status"], "UNKNOWN");
    assert!(legacy["result"]["result"].get("exact_answer").is_none());
}

#[test]
fn dsn_compound_expressions_reuse_exact_comparison_and_normalization() {
    let directory = temp();
    let input = directory.join("expression.dsn");
    let args = [
        "compute",
        input.to_str().unwrap(),
        "--input-notation",
        "dsn",
    ];
    fs::write(&input, r"\frac{1+\sqrt{5}}{2}").unwrap();
    let normalized = run(&args, 0);
    assert_eq!(
        normalized["result"]["dsn_notation"],
        r"\frac{1}{2} + \frac{1}{2} \cdot \sqrt{5}"
    );
    fs::write(
        &input,
        normalized["result"]["dsn_notation"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(
        run(&args, 0)["result"]["answer"],
        normalized["result"]["answer"]
    );
    fs::write(&input, r"(1+\sqrt{2}) \cdot (1-\sqrt{2})").unwrap();
    assert_eq!(run(&args, 0)["result"]["dsn_notation"], "-1");
    fs::write(&input, r"\frac{1+\sqrt{5}}{\sqrt{4}}").unwrap();
    assert_eq!(
        run(&args, 0)["result"]["answer"],
        normalized["result"]["answer"]
    );
    for (source, displayed, holds) in [
        (r"\sqrt{8} > \sqrt{7}", r"2 \cdot \sqrt{2} > \sqrt{7}", true),
        (
            r"\sqrt{8} \le \sqrt{7}",
            r"2 \cdot \sqrt{2} > \sqrt{7}",
            false,
        ),
        (
            r"\sqrt{8} = 2 \cdot \sqrt{2}",
            r"2 \cdot \sqrt{2} = 2 \cdot \sqrt{2}",
            true,
        ),
        (
            r"\sqrt{7} \neq \sqrt{8}",
            r"\sqrt{7} < 2 \cdot \sqrt{2}",
            true,
        ),
    ] {
        fs::write(&input, source).unwrap();
        let result = &run(&args, 0)["result"];
        assert_eq!(result["dsn_notation"], displayed);
        assert_eq!(result["relation_holds"], holds);
        assert_eq!(result["verification"]["status"], "VERIFIED");
    }
    for source in [
        r"\frac{1}{1-1}",
        r"\frac{1}{\sqrt{2}}",
        r"\sqrt{200000001}\cdot\sqrt{0}",
    ] {
        fs::write(&input, source).unwrap();
        run(&args, 4);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dsn_rational_equations_round_trip_solution_sets_and_filter_intervals() {
    let equation = r"\frac{x^{2}}{2}-1=0";
    let response = run(&["solve", "--input-notation", "dsn", equation], 0);
    let text = response["result"]["dsn_notation"].as_str().unwrap();
    assert_eq!(text.lines().next(), Some(equation));
    assert!(text.contains(r"\text{移項して両辺を } 2 \text{ 倍}"));
    assert!(text.contains("x^{2} - 2 = 0"));
    let submitted = text.lines().last().unwrap();
    let result = run(
        &[
            "solve",
            "--input-notation",
            "dsn",
            "--check-solutions",
            submitted,
            "--within",
            r"x \in [\sqrt{2}, 2)",
            equation,
        ],
        0,
    );
    assert_eq!(result["result"]["solution_check"]["matches"], true);
    assert_eq!(
        result["result"]["interval_solutions"],
        r"x \in \{\sqrt{2}\}"
    );
    let result = run(
        &[
            "solve",
            "--input-notation",
            "dsn",
            "--check-solutions",
            r"x \in \{\sqrt{2}\}",
            "--within",
            r"x \in (0, \sqrt{2})",
            equation,
        ],
        0,
    );
    assert_eq!(result["result"]["solution_check"]["matches"], false);
    assert_eq!(result["result"]["interval_solutions"], r"x \in \varnothing");
    let compound = r"\frac{x^{2}+x}{1+\frac{1}{2}}=\frac{1}{3}";
    let result = run(&["solve", "--input-notation", "dsn", compound], 0);
    let solution = result["result"]["dsn_notation"]
        .as_str()
        .unwrap()
        .lines()
        .last()
        .unwrap();
    assert_eq!(
        solution,
        r"x \in \{\frac{-1 - \sqrt{3}}{2}, \frac{-1 + \sqrt{3}}{2}\}"
    );
    assert_eq!(
        run(
            &[
                "solve",
                "--input-notation",
                "dsn",
                "--check-solutions",
                solution,
                compound
            ],
            0
        )["result"]["solution_check"]["matches"],
        true
    );
    for invalid in [r"\frac{x^{2}}{x}=0", r"\frac{x^{2}}{1-1}=0"] {
        run(&["solve", "--input-notation", "dsn", invalid], 4);
    }
    run(
        &[
            "solve",
            "--input-notation",
            "dsn",
            "--within",
            r"x \in [2, 1]",
            equation,
        ],
        4,
    );
}

#[test]
fn dsn_output_formats_typed_calculation_results_and_proof_goals() {
    let fixture = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for (file, expected) in [
        ("plane_distance.json", r"d = 2 \cdot \sqrt{2}"),
        ("line_circle.json", r"\{"),
        ("physics_newton_force.json", r"F = (3)\,\mathrm{N}"),
        ("quantum_density_matrix.json", r"\rho = \begin{bmatrix}"),
        ("expectation.json", r"\mathbb{E}[X]"),
    ] {
        let path = fixture.join(file);
        let result = run(&["compute", path.to_str().unwrap(), "--dsn-output"], 0);
        assert_eq!(result["result"]["verification"]["status"], "VERIFIED");
        let text = result["result"]["dsn_notation"].as_str().unwrap();
        assert!(text.contains(expected), "{file}: {text}");
    }
    let obligation =
        std::path::Path::new(mathlang_cli::ROOT).join("verification/fixtures/MV-01.json");
    let response = run(
        &[
            "proof",
            "plan",
            obligation.to_str().unwrap(),
            "--dsn-output",
        ],
        0,
    );
    assert_eq!(response["formal_status"], "UNKNOWN");
    assert!(response["result"]["dsn_notation"]
        .as_str()
        .unwrap()
        .contains(r"\forall"));
}

#[test]
fn dsn_algebra_normalizes_powers_and_substitutes_multiple_named_variables() {
    for (input, expected, variable) in [
        (
            "(t-1)^{5}",
            r"t^{5} - 5 \cdot t^{4} + 10 \cdot t^{3} - 10 \cdot t^{2} + 5 \cdot t - 1",
            Some("t"),
        ),
        (
            r"t^{3}+a_{1} \mid a_1=\frac{3}{2}",
            r"t^{3} + \frac{3}{2}",
            Some("t"),
        ),
        (r"x^{3}\cdot y+z \mid z=1, x=2, y=3", "25", None),
        ("-t^{4}+(-t)^{4}", "0", Some("t")),
    ] {
        let result = run(&["algebra", "--", input], 0);
        let value = &result["result"];
        assert_eq!(value["dsn_notation"], expected);
        assert_eq!(value["answer"]["variable"], json!(variable));
        assert_eq!(value["verification"]["status"], "VERIFIED");
        assert_eq!(value["trace"]["valid"], true);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_mathlang"))
        .args(["algebra", "t^{3}+1", "--format", "text"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "t^{3} + 1\n");

    for (input, exit) in [
        ("x^{6}", 2),
        ("(x^{3})^{2}", 4),
        ("x+y", 4),
        (r"x \mid y=2", 4),
        (r"x \mid x=1, x=2", 4),
        (r"x \mid x=y", 4),
        (r"\frac{1}{x}", 4),
        (r"\frac{1}{x-1} \mid x=1", 4),
    ] {
        let result = run(&["algebra", "--", input], exit);
        assert!(result["result"].get("answer").is_none());
    }
}

#[test]
fn dsn_algebra_evaluates_a_declared_function_with_exact_rationals() {
    for (input, expected, num, den) in [
        (
            r"f(t)=\frac{t^{5}+1}{2}; f(2)",
            r"f(2) = \frac{33}{2}",
            "33",
            "2",
        ),
        (
            r"p(s)=s^{3}-s; p(\frac{1}{2})",
            r"p(\frac{1}{2}) = -\frac{3}{8}",
            "-3",
            "8",
        ),
    ] {
        let result = run(&["algebra", input], 0);
        let value = &result["result"];
        assert_eq!(value["dsn_notation"], expected);
        assert_eq!(
            value["answer"]["value"],
            json!({"numerator": num, "denominator": den})
        );
        assert_eq!(value["trace"]["evaluation"]["status"], "CALCULATED");
        assert_eq!(value["verification"]["status"], "VERIFIED");
    }
    for (input, exit) in [
        ("f(t)=t^{3}; g(2)", 4),
        ("f(t)=x+t; f(2)", 4),
        ("f(t^{1})=t; f(2)", 2),
        (r"f(t)=t; f(\frac{1}{21})", 4),
    ] {
        run(&["algebra", input], exit);
    }
}

#[test]
fn dsn_solve_verifies_linear_system_roots_and_classifies_degenerate_cases() {
    let cases = [
        (
            r"\begin{cases} \frac{v}{2}+u=2 \\ u-v=0 \end{cases}",
            "SOLVED",
            r"u = \frac{4}{3},\quad v = \frac{4}{3}",
            Some(["u", "v"]),
        ),
        (
            r"\begin{cases} 0=0 \\ u=-2 \end{cases}\mid v,u",
            "INFINITE_SOLUTIONS",
            r"\text{解は無限個}",
            Some(["v", "u"]),
        ),
        (
            r"\begin{cases} x+y=1 \\ 2x+2y=3 \end{cases}",
            "CONTRADICTION",
            r"\varnothing",
            Some(["x", "y"]),
        ),
        (
            r"\begin{cases} 0=1 \\ 0=0 \end{cases}",
            "CONTRADICTION",
            r"\varnothing",
            Some(["x", "y"]),
        ),
    ];
    for (input, status, expected, names) in cases {
        let result = run(&["solve", "--input-notation", "dsn", input], 0);
        let value = &result["result"];
        assert_eq!(value["answer"]["status"], status);
        assert_eq!(value["answer"]["variables"], json!(names));
        assert_eq!(value["trace"]["evaluation"]["status"], status);
        assert_eq!(value["dsn_notation"], expected);
        assert_eq!(value["verification"]["status"], "VERIFIED");
    }
    let algebra = run(&["algebra", cases[0].0], 0);
    assert_eq!(algebra["result"]["answer"]["status"], "SOLVED");
    for (input, exit) in [
        (r"\begin{cases} x^{2}+y=1 \\ x-y=1 \end{cases}", 4),
        (r"\begin{cases} x+y=1 \\ x-y=1 \end{cases}\mid x,x", 4),
        (r"\begin{cases} x+y=1 \\ x-y=1 \\ x=1 \end{cases}", 2),
    ] {
        run(&["solve", "--input-notation", "dsn", input], exit);
    }
}

const FINITE_SUM_GOALS: [(&str, &str); 3] = [
    (r"\sum_{i=1}^{4}{i^{2}}=30", "30"),
    (r"\sum_{i=3}^{2}{i}=0", "0"),
    (r"\sum_{i=-2}^{1}{i^{2}}=6", "6"),
];

#[test]
fn finite_sum_calculation_and_proof_share_integer_scope() {
    let dir = temp();
    let input = dir.join("sum.dsn");
    let file = input.to_str().unwrap();
    let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
    let plan = ["proof", "plan", file, "--input-notation", "dsn"];
    for (source, value) in FINITE_SUM_GOALS.into_iter().chain([
        (r"\sum\_{k=1}^{4}{k^{2}}=30", "30"),
        (r"\sum_{i=a}^{b}{\frac{i}{1+1}+c}=9\mid a=1,b=3,c=2", "9"),
    ]) {
        fs::write(&input, source).unwrap();
        let calculated = run(&compute, 0);
        let result = &calculated["result"];
        assert_eq!(result["answer"]["value"]["numerator"], value);
        assert_eq!(result["answer"]["value"]["denominator"], "1");
        assert_eq!(result["verification"]["status"], "VERIFIED");
        assert_eq!(result["relation_holds"], true);
        assert_eq!(result["math_ir"]["type"], "Proposition");
        let planned = run(&plan, 0);
        assert_eq!(
            result["math_ir"]["expression"],
            planned["result"]["obligation"]["goal"]
        );
        assert!(planned["result"]["lean_statement"]
            .as_str()
            .unwrap()
            .contains("Finset.Icc"));
    }
    let standalone = run(&["algebra", r"\sum_{i=-2}^{1}{i^{2}}", "--emit-ir"], 0);
    assert_eq!(standalone["result"]["math_ir"]["type"], "Rational");
    assert_eq!(standalone["result"]["dsn_notation"], "6");
    fs::write(&input, r"\sum_{i=1}^{4}{i^{2}}=29").unwrap();
    assert_eq!(run(&compute, 0)["result"]["relation_holds"], false);

    fs::write(&input, r"\forall n : \mathbb{Z}, {\sum_{i=n}^{n}{i}=n}").unwrap();
    let symbolic = run(&plan, 0);
    let lean = symbolic["result"]["lean_statement"].as_str().unwrap();
    assert!(lean.contains("Finset.Icc v_n v_n"));
    assert!(lean.contains("fun (v_i : ℤ)"));

    let out = dir.join("invalid-evidence");
    let verify = [
        "verify",
        file,
        "--input-notation",
        "dsn",
        "--output",
        out.to_str().unwrap(),
    ];
    for source in [
        r"\sum_{i=i}^{3}{i}=0",
        r"\sum_{i=1}^{3}{i}=i",
        r"\sum_{i=1}^{3}{i}=6\mid i=2",
        r"\sum_{i=\frac{1}{2}}^{3}{i}=6",
    ] {
        fs::write(&input, source).unwrap();
        run(&compute, 4);
        run(&verify, 3);
        assert!(!out.exists());
    }
    assert_eq!(
        run(&["algebra", r"\sum_{i=-2048}^{2047}{1}"], 0)["result"]["dsn_notation"],
        "4096"
    );
    run(&["algebra", r"\sum_{i=-2048}^{2048}{1}"], 6);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn finite_sum_index_names_share_a_knowledge_retrieval_key() {
    use mathlang_verification::dsn::retrieval_key;
    let dir = temp();
    let input = dir.join("sum.dsn");
    let file = input.to_str().unwrap();
    let plan = ["proof", "plan", file, "--input-notation", "dsn"];
    let mut goals = Vec::new();
    for source in [
        r"\forall n : \mathbb{Z}, {\sum_{i=n}^{n}{i}=n}",
        r"\forall n : \mathbb{Z}, {\sum_{j=n}^{n}{j}=n}",
        r"\forall n : \mathbb{Z}, {\sum_{j=n}^{n+1}{j}=n}",
    ] {
        fs::write(&input, source).unwrap();
        let goal: MathExpr =
            serde_json::from_value(run(&plan, 0)["result"]["obligation"]["goal"].clone()).unwrap();
        goals.push(goal);
    }
    assert_ne!(goals[0], goals[1]);
    assert_eq!(
        retrieval_key(&goals[0]).unwrap(),
        retrieval_key(&goals[1]).unwrap()
    );
    assert_ne!(
        retrieval_key(&goals[0]).unwrap(),
        retrieval_key(&goals[2]).unwrap()
    );

    let source = std::path::Path::new(mathlang_cli::ROOT)
        .join("mirp/knowledge/usm_math_v0_1_1/catalogue/scientific_ir_views.json");
    let mut view = serde_json::from_slice::<Value>(&fs::read(source).unwrap()).unwrap()[0].clone();
    view["knowledge_id"] = json!("TEST_SUM_VIEW");
    view["conclusion"] = json!(serde_json::to_string(&goals[0]).unwrap());
    view["activation_metadata"] = json!({});
    view["provenance"]["source_type"] = json!("test");
    view["provenance"]["source_id"] = json!("finite-sum-alpha-equivalence");
    let catalogue = dir.join("knowledge.json");
    write(&catalogue, &view);
    fs::write(&input, r"\forall n : \mathbb{Z}, {\sum_{j=n}^{n}{j}=n}").unwrap();
    let planned = run(
        &[
            "proof",
            "plan",
            file,
            "--input-notation",
            "dsn",
            "--knowledge",
            catalogue.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(
        planned["result"]["nodes"][0]["source_knowledge"][0]["id"],
        "TEST_SUM_VIEW"
    );
    assert_eq!(planned["formal_status"], "UNKNOWN");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn finite_sums_are_proved_and_replayed_with_sealed_evidence() {
    let dir = temp();
    let input = dir.join("sum.dsn");
    let file = input.to_str().unwrap();
    for (index, (source, _)) in FINITE_SUM_GOALS.into_iter().enumerate() {
        fs::write(&input, source).unwrap();
        let out = dir.join(index.to_string());
        let result = run(
            &[
                "verify",
                file,
                "--input-notation",
                "dsn",
                "--output",
                out.to_str().unwrap(),
            ],
            0,
        );
        assert_eq!(result["formal_status"], "PROVED", "{result:#}");
        let evidence = fs::read_dir(out.join("registry"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            run(&["evidence", "validate", evidence.to_str().unwrap()], 0)["formal_status"],
            "PROVED"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dsn_calculus_reuses_verified_polynomials_for_sums_derivatives_and_integrals() {
    for (input, output, operation) in [
        (r"\sum_{i=1}^{4}{i^{2}}", "30", "SUM"),
        (r"\sum_{i=-2}^{2}{i^{4}+i^{3}}", "34", "SUM"),
        (r"\sum_{i=3}^{2}{i}", "0", "SUM"),
        (r"\sum_{i=a}^{b}{\frac{i}{2}+c}\mid a=1,b=3,c=2", "9", "SUM"),
        (
            r"\frac{d}{dt}{\frac{t^{5}}{2}-3t^{2}+a}\mid a=2",
            r"\frac{5}{2} \cdot t^{4} - 6 \cdot t",
            "DIFFERENTIATE",
        ),
        (r"\int_0^1 x^{2}\,dx", r"\frac{1}{3}", "DEFINITE_INTEGRAL"),
        (
            r"\int_{\frac{1}{2}}^{-1}{t^{2}}\,dt",
            r"-\frac{3}{8}",
            "DEFINITE_INTEGRAL",
        ),
        (
            r"\int{4t^{3}+\frac{1}{2}}\,dt",
            r"t^{4} + \frac{1}{2} \cdot t + C",
            "ANTIDERIVATIVE",
        ),
        (r"\int{0}\,dC", "C_0", "ANTIDERIVATIVE"),
    ] {
        let response = run(&["algebra", input], 0);
        let result = &response["result"];
        assert_eq!(result["verification"]["status"], "VERIFIED");
        assert_eq!(result["trace"]["operation"], operation);
        assert_eq!(result["trace"]["polynomial"]["valid"], true);
        assert_eq!(result["dsn_notation"], output);
        if operation == "DIFFERENTIATE"
            || operation.ends_with("INTEGRAL")
            || operation == "ANTIDERIVATIVE"
        {
            let rule = if operation == "DIFFERENTIATE" { 17 } else { 18 };
            assert_eq!(
                result["trace"]["polynomial"]["ruos"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap()["source_ru"],
                rule
            );
        }
    }
    for (input, exit) in [
        (r"\sum_{i=i}^{3}{i}", 4),
        (r"\sum_{i=1}^{3}{i+b}", 4),
        (r"\sum_{i=1}^{3}{i}\mid i=2", 4),
        (r"\sum_{i=\frac{1}{2}}^{3}{i}", 4),
        (r"\sum_{i=0}^{4096}{i}", 6),
        (r"\int_{0}^{x}{x}\,dx", 4),
        (r"\int{x^{5}}\,dx", 4),
        (r"\int_{0}^{1}{x}", 2),
        (r"\frac{d}{dt}{x^{2}}", 4),
    ] {
        run(&["algebra", input], exit);
    }
}

const CALCULUS_GOALS: [&str; 3] = [
    r"\frac{d}{dx}{sin(x)}=cos(x)",
    r"\int_{0}^{\pi}{sin(x)}\,dx=2",
    r"\int_{\pi}^{0}{sin(x)}\,dx=-2",
];

#[test]
fn calculus_calculation_and_proof_share_scoped_ir() {
    let dir = temp();
    let input = dir.join("calculus.dsn");
    let file = input.to_str().unwrap();
    let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
    let plan = ["proof", "plan", file, "--input-notation", "dsn"];
    for (goal, lean_fragment) in CALCULUS_GOALS
        .into_iter()
        .zip(["HasDerivAt", "intervalIntegral", "intervalIntegral"])
        .chain([
            (r"\frac{d}{dx}{x^2}=2x", "HasDerivAt"),
            (r"\int_0^1{x^2}\,dx=\frac{1}{3}", "intervalIntegral"),
        ])
    {
        fs::write(&input, goal).unwrap();
        let calculation = run(&compute, 0);
        let planned = run(&plan, 0);
        assert_eq!(calculation["result"]["relation_holds"], true, "{goal}");
        assert_eq!(calculation["result"]["math_ir"]["type"], "Proposition");
        assert_eq!(
            calculation["result"]["math_ir"]["expression"],
            planned["result"]["obligation"]["goal"]
        );
        assert!(planned["result"]["lean_statement"]
            .as_str()
            .unwrap()
            .contains(lean_fragment));
    }
    let slope = run(&["algebra", r"\frac{d}{dx}{sin(x)}", "--emit-ir"], 0);
    assert!(slope["result"]["math_ir"]["expression"]["DerivativeClaim"].is_array());
    let integral = run(&["algebra", r"\int_{1}^{2}{ln(x)}\,dx", "--emit-ir"], 0);
    assert_eq!(integral["result"]["math_ir"]["type"], "Real");
    assert!(integral["result"]["math_ir"]["expression"]["IntervalIntegral"].is_array());
    let tangent = run(&["algebra", r"\int_{0}^{1}{tan(x)}\,dx", "--emit-ir"], 0);
    assert_eq!(tangent["result"]["math_ir"]["type"], "Real");

    fs::write(&input, r"\int_{\pi}^{0}{sin(x)}\,dx=2").unwrap();
    assert_eq!(run(&compute, 0)["result"]["relation_holds"], false);
    fs::write(&input, r"\frac{d}{dx}{sin(x)}=sin(x)").unwrap();
    let unverified = run(&compute, 0);
    assert_eq!(unverified["result"]["verification"]["status"], "UNKNOWN");
    assert!(unverified["result"].get("relation_holds").is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn calculus_rejects_out_of_domain_intervals_before_evidence() {
    let dir = temp();
    let input = dir.join("invalid.dsn");
    let file = input.to_str().unwrap();
    let out = dir.join("invalid-evidence");
    let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
    let verify = [
        "verify",
        file,
        "--input-notation",
        "dsn",
        "--output",
        out.to_str().unwrap(),
    ];
    for (goal, diagnostic) in [
        (r"\int_{0}^{\pi}{tan(x)}\,dx=0", "tangent pole"),
        (r"\int_{\pi}^{0}{tan(x)}\,dx=0", "tangent pole"),
        (r"\int_{0}^{\pi/2}{tan(x)}\,dx=0", "tangent pole"),
        (r"\int_{-1}^{1}{ln(x)}\,dx=0", "positive argument"),
        (r"\int_{1}^{0}{log(x)}\,dx=0", "positive argument"),
    ] {
        fs::write(&input, goal).unwrap();
        for response in [run(&compute, 4), run(&verify, 3)] {
            assert!(
                response["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(diagnostic),
                "{goal}"
            );
        }
        assert!(!out.exists());
    }
    fs::write(&input, r"\int_{x}^{1}{sin(x)}\,dx=0").unwrap();
    run(&verify, 3);
    assert!(!out.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn calculus_goals_are_proved_and_replayed_with_sealed_evidence() {
    let dir = temp();
    let input = dir.join("calculus.dsn");
    let file = input.to_str().unwrap();
    for (index, goal) in CALCULUS_GOALS.into_iter().enumerate() {
        fs::write(&input, goal).unwrap();
        let out = dir.join(index.to_string());
        let verified = run(
            &[
                "verify",
                file,
                "--input-notation",
                "dsn",
                "--output",
                out.to_str().unwrap(),
            ],
            0,
        );
        assert_eq!(verified["formal_status"], "PROVED", "{verified:#}");
        let evidence = fs::read_dir(out.join("registry"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            run(&["evidence", "validate", evidence.to_str().unwrap()], 0)["formal_status"],
            "PROVED"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dsn_differentiates_scientific_functions_symbolically() {
    for (input, output) in [
        (r"\frac{d}{dx}{sin(x)}", r"f'(x) = \cos(x)"),
        (r"\frac{d}{dx}{cos(x)}", r"f'(x) = -(\sin(x))"),
        (r"\frac{d}{dx}{tan(x)}", r"f'(x) = \frac{1}{(\cos(x))^{2}}"),
        (
            r"\frac{d}{dt}{exp(2t)}",
            r"f'(t) = (\exp((2 \cdot t)) \cdot 2)",
        ),
        (r"\frac{d}{dx}{e^{x}}", r"f'(x) = (\mathrm{e})^{x}"),
        (r"\frac{d}{dx}{2^{x}}", r"f'(x) = ((2)^{x} \cdot \ln(2))"),
        (r"\frac{d}{dx}{ln(x)}", r"f'(x) = \frac{1}{x}"),
        (
            r"\frac{d}{dx}{log(x)}",
            r"f'(x) = \frac{1}{(x \cdot \ln(10))}",
        ),
        (
            r"\frac{d}{dx}{\sqrt{x}}",
            r"f'(x) = \frac{1}{(2 \cdot \sqrt{x})}",
        ),
        (r"\frac{d}{dx}{sin(π/6)}", "f'(x) = 0"),
        (
            r"\frac{d}{dt}{a sin(t)}\mid a=3",
            r"f'(t) = (3 \cdot \cos(t))",
        ),
    ] {
        let response = run(&["algebra", input], 0);
        let result = &response["result"];
        assert_eq!(result["verification"]["status"], "EXACT", "{input}");
        assert_eq!(result["trace"]["operation"], "DIFFERENTIATE");
        assert_eq!(
            result["dsn_notation"].as_str().unwrap().lines().last(),
            Some(output),
            "{input}"
        );
    }
    let response = run(
        &[
            "algebra",
            r"\frac{d}{dx}{\frac{x sin(2x)}{exp(x)}+x^{x}+sin(x)^{2}}",
        ],
        0,
    );
    let steps = response["result"]["answer"]["result"]["steps"]
        .as_array()
        .unwrap();
    for rule in [
        "chain",
        "product",
        "quotient",
        "general_power",
        "power",
        "linear",
    ] {
        assert!(steps.iter().any(|step| step["rule"] == rule), "{rule}");
    }
    let response = run(&["algebra", r"\frac{d}{dx}{sin(2x)+ln(x)}"], 0);
    assert_eq!(
        response["result"]["answer"]["result"]["derivative"],
        json!({
            "op":"add","args":[
                {"op":"mul","args":[{"op":"integer","args":2},{"op":"cos","args":{"op":"mul","args":[{"op":"integer","args":2},{"op":"variable","args":"x"}]}}]},
                {"op":"div","args":[{"op":"integer","args":1},{"op":"variable","args":"x"}]}
            ]
        })
    );
    for input in [
        r"\frac{d}{dx}{sin(y)}",
        r"\frac{d}{dx}{sin(x)}\mid x=2",
        r"\frac{d}{dx}{ln(0)+sin(x)}",
        r"\frac{d}{dx}{(-2)^{x}+sin(x)}",
        r"\frac{d}{dx}{sin(x)/0}",
    ] {
        run(&["algebra", input], 4);
    }
    let polynomial = run(&["algebra", r"\frac{d}{de}{e^{2}}"], 0);
    assert_eq!(polynomial["result"]["verification"]["status"], "VERIFIED");
}

#[test]
fn dsn_integrates_scientific_functions_exactly() {
    for (input, expected) in [
        (r"\int_{0}^{\pi}{\sin(x)}\,dx", "2"),
        (r"\int_{\pi}^{0}{\sin(x)}\,dx", "-2"),
        (r"\int_{0}^{\pi/4}{\cos(2x)}\,dx", r"\frac{1}{2}"),
        (r"\int_{1}^{e}{\ln(x)}\,dx", "1"),
        (r"\int_{0}^{1}{\exp(x)}\,dx", r"(\mathrm{e} - 1)"),
        (r"\int_{0}^{1}{e^{x}}\,dx", r"(\mathrm{e} - 1)"),
        (r"\int_{2}^{2}{\log(x)}\,dx", "0"),
        (r"\int_{0}^{\pi/2}{\sin(a t)+\cos(a t)}\,dt\mid a=2", "1"),
        (r"\int_{0}^{1}{\exp(0x)+x^{2}}\,dx", r"\frac{4}{3}"),
    ] {
        let response = run(&["algebra", input], 0);
        let result = &response["result"];
        assert_eq!(result["verification"]["status"], "EXACT", "{input}");
        assert_eq!(result["trace"]["operation"], "DEFINITE_INTEGRAL");
        let notation = result["dsn_notation"].as_str().unwrap();
        assert!(
            notation
                .lines()
                .last()
                .unwrap()
                .ends_with(&format!(" = {expected}")),
            "{input}: {notation}"
        );
        assert!(notation.contains(r"\right]_"));
    }
    for (input, rule, primitive) in [
        (
            r"\int{\tan(x)}\,dx",
            "trigonometric",
            r"\frac{-(\ln((\cos(x))^{2}))}{2}",
        ),
        (r"\int{\ln(x)}\,dx", "parts", r"((x \cdot \ln(x)) - x)"),
        (r"\int{2^{x}}\,dx", "exponential", r"\frac{(2)^{x}}{\ln(2)}"),
        (
            r"\int{3\cos(2t)+\exp(-t)}\,dt",
            "linear",
            r"((3 \cdot (\frac{1}{2} \cdot \sin((2 \cdot t)))) + -(\exp(-(t))))",
        ),
    ] {
        let response = run(&["algebra", input], 0);
        let result = &response["result"];
        assert_eq!(result["trace"]["operation"], "ANTIDERIVATIVE");
        let answer = &result["answer"]["result"];
        assert!(answer["definite"].is_null());
        assert_eq!(
            answer["steps"].as_array().unwrap().last().unwrap()["rule"],
            rule
        );
        assert!(result["dsn_notation"]
            .as_str()
            .unwrap()
            .ends_with(&format!(" = {primitive} + C")));
    }
    let tangent = run(&["algebra", r"\int_{0}^{\pi/4}{\tan(x)}\,dx"], 0);
    assert_eq!(tangent["result"]["verification"]["status"], "EXACT");
    assert!(tangent["result"]["dsn_notation"]
        .as_str()
        .unwrap()
        .ends_with(r"\frac{-(\ln(\frac{1}{2}))}{2}"));
    for (input, message) in [
        (r"\int_{0}^{\pi}{\tan(x)}\,dx", "tangent pole"),
        (r"\int_{\pi/2}^{\pi}{\tan(x)}\,dx", "tangent pole"),
        (r"\int_{0}^{1}{\ln(x)}\,dx", "positive argument"),
        (r"\int_{1}^{-1}{\log(x)}\,dx", "positive argument"),
        (r"\int{\exp(x^{2})}\,dx", "unsupported exact integral"),
        (r"\int{\sin(y)}\,dx", "unbound variable"),
    ] {
        let response = run(&["algebra", input], 4);
        assert!(
            response["result"]["diagnostic"]
                .as_str()
                .unwrap()
                .contains(message),
            "{response}"
        );
    }
}

#[test]
fn dsn_matches_substitution_and_repeated_integration_by_parts() {
    let substitution = run(&["algebra", r"\int{x exp(x²)}\,dx"], 0);
    let result = &substitution["result"];
    assert_eq!(result["verification"]["status"], "EXACT");
    let step = &result["answer"]["result"]["steps"][0];
    assert_eq!(step["rule"], "substitution");
    assert_eq!(
        step["detail"]["differential"],
        json!({"op":"mul","args":[{"op":"integer","args":2},{"op":"variable","args":"x"}]})
    );
    let rows = result["dsn_notation"].as_str().unwrap();
    assert!(rows.contains(r"\frac{1}{2}\,\int \exp(u)\,du"));
    assert!(rows.ends_with(r"(\frac{1}{2} \cdot \exp((x)^{2})) + C"));

    let parts = run(&["algebra", r"\int{x exp(x)}\,dx"], 0);
    let result = &parts["result"];
    let step = &result["answer"]["result"]["steps"][0];
    assert_eq!(step["rule"], "parts");
    assert_eq!(step["detail"]["du"], json!({"op":"integer","args":1}));
    let rows = result["dsn_notation"].as_str().unwrap();
    assert!(rows.contains(r"\int u\,dv = uv - \int v\,du"));
    assert!(rows.ends_with(r"((x \cdot \exp(x)) - \exp(x)) + C"));

    for (input, expected, rule, count) in [
        (
            r"\int_{0}^{1}{x exp(x²)}\,dx",
            r"((\frac{1}{2} \cdot \mathrm{e}) - \frac{1}{2})",
            "substitution",
            1,
        ),
        (
            r"\int_{0}^{1}{cos(t^2+2t)(2+2t)}\,dt",
            r"\sin(3)",
            "substitution",
            1,
        ),
        (r"\int_{-1}^{1}{x ln(x²+1)}\,dx", "0", "substitution", 1),
        (r"\int_{0}^{1}{x exp(x)}\,dx", "1", "parts", 1),
        (
            r"\int_{0}^{1}{x² exp(x)}\,dx",
            r"(\mathrm{e} - 2)",
            "parts",
            2,
        ),
        (
            r"\int_{0}^{\pi/2}{x cos(x)}\,dx",
            r"((\frac{1}{2} \cdot \pi) - 1)",
            "parts",
            1,
        ),
    ] {
        let response = run(&["algebra", input], 0);
        let result = &response["result"];
        assert_eq!(result["verification"]["status"], "EXACT");
        assert!(
            result["dsn_notation"]
                .as_str()
                .unwrap()
                .ends_with(&format!(" = {expected}")),
            "{input}: {result}"
        );
        let steps = result["answer"]["result"]["steps"].as_array().unwrap();
        assert_eq!(
            steps.iter().filter(|step| step["rule"] == rule).count(),
            count
        );
    }
    for (input, message) in [
        (r"\int{x exp(x^3)}\,dx", "unsupported exact integral"),
        (r"\int_{-1}^{1}{x ln(x²)}\,dx", "positive argument"),
        (r"\int_{0}^{2}{x tan(x²)}\,dx", "tangent pole"),
    ] {
        let result = run(&["algebra", input], 4);
        assert!(result["result"]["diagnostic"]
            .as_str()
            .unwrap()
            .contains(message));
    }
}

const ANTIDERIVATIVE_CASES: [(&str, &str); 2] = [
    (r"\int{x e^{x²}}\,dx", "substitution"),
    (r"\int{x e^x}\,dx", "parts"),
];

#[test]
fn calculated_antiderivative_exports_a_reusable_proof_request() {
    use mathlang_mirp::algebra::scientific::Integral;
    use mathlang_verification::ir::from_scientific;
    let dir = temp();
    let input = dir.join("primitive.dsn");
    let file = input.to_str().unwrap();
    for (source, rule) in ANTIDERIVATIVE_CASES {
        fs::write(&input, source).unwrap();
        let c = run(
            &["compute", file, "--input-notation", "dsn", "--emit-ir"],
            0,
        );
        let result = &c["result"];
        assert_eq!(result["verification"]["status"], "EXACT");
        assert!(c["formal_status"].is_null());
        let calculation: Integral =
            serde_json::from_value(result["answer"]["result"].clone()).unwrap();
        assert!(result["answer"]["result"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["rule"] == rule));
        let expected = MathExpr::DerivativeClaim(
            calculation.variable,
            Box::new(from_scientific(&calculation.primitive)),
            Box::new(from_scientific(&calculation.integrand)),
        );
        let request = &result["proof_request"];
        assert_eq!(request["obligation"]["goal"], json!(expected));
        assert_eq!(
            result["math_ir"]["expression"],
            request["obligation"]["goal"]
        );
        assert_eq!(request["recipe"], "Antiderivative");
        assert_eq!(request["obligation"]["proof_status"], "UNKNOWN");
        let planned = run(&["proof", "plan", file, "--input-notation", "dsn"], 0);
        assert_eq!(planned["result"]["obligation"], request["obligation"]);
        assert!(planned["result"]["lean_statement"]
            .as_str()
            .unwrap()
            .contains("HasDerivAt"));
    }
    let polynomial = run(&["algebra", r"\int{2x}\,dx", "--emit-ir"], 0);
    assert_eq!(polynomial["result"]["answer"]["kind"], "ANTIDERIVATIVE");
    assert_eq!(polynomial["result"]["math_ir"]["type"], "Proposition");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn antiderivative_domain_failures_leave_no_proof_request_or_evidence() {
    let dir = temp();
    let input = dir.join("invalid.dsn");
    let file = input.to_str().unwrap();
    let out = dir.join("invalid-evidence");
    let verify = [
        "verify",
        file,
        "--input-notation",
        "dsn",
        "--output",
        out.to_str().unwrap(),
    ];
    let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
    for (source, exit, diagnostic) in [
        (r"\int{ln(-1)}\,dx", 4, "positive argument"),
        (r"\int{tan(π/2)}\,dx", 4, "tan is undefined"),
        (r"\int{x ln(x²)}\,dx", 3, "positive argument"),
    ] {
        fs::write(&input, source).unwrap();
        for response in [run(&compute, exit), run(&verify, exit)] {
            assert!(
                response["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(diagnostic),
                "{source}"
            );
            assert!(response["result"].get("proof_request").is_none());
        }
        assert!(!out.exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn antiderivative_proofs_check_calculated_functions_and_reject_a_wrong_slope() {
    let dir = temp();
    for (source, rule) in ANTIDERIVATIVE_CASES {
        let candidate = run(&["algebra", source, "--emit-ir"], 0);
        let request = dir.join(format!("{rule}.json"));
        let evidence = dir.join(rule);
        write(&request, &candidate["result"]["proof_request"]);
        let verified = run(
            &[
                "verify",
                request.to_str().unwrap(),
                "--output",
                evidence.to_str().unwrap(),
            ],
            0,
        );
        assert_eq!(verified["formal_status"], "PROVED", "{verified:#}");
        let registry = fs::read_dir(evidence.join("registry"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            run(&["evidence", "validate", registry.to_str().unwrap()], 0)["formal_status"],
            "PROVED"
        );
        if rule == "parts" {
            let mut wrong_slope = candidate["result"]["proof_request"].clone();
            wrong_slope["obligation"]["goal"]["DerivativeClaim"][2] =
                json!({"Constant": {"Zero": "Real"}});
            let request = dir.join("wrong-slope.json");
            write(&request, &wrong_slope);
            let invalid = run(
                &[
                    "verify",
                    request.to_str().unwrap(),
                    "--output",
                    dir.join("wrong-slope").to_str().unwrap(),
                ],
                0,
            );
            assert_eq!(invalid["formal_status"], "UNKNOWN");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

const TRACE_DSN: &str = r"\operatorname{Tr}(\begin{bmatrix}\frac{1}{2} & -\frac{1}{2} \cdot i \\ \frac{1}{2} \cdot i & \frac{1}{2}\end{bmatrix})=1";

#[test]
fn dsn_linear_algebra_uses_typed_shapes_adjoint_and_trace() {
    let vector = run(
        &[
            "algebra",
            r"\begin{pmatrix}1+i \\ -2\end{pmatrix}",
            "--emit-ir",
        ],
        0,
    );
    assert_eq!(
        vector["result"]["math_ir"]["type"],
        json!({"Vector":["Complex",{"Fixed":2}]})
    );
    assert_eq!(
        vector["result"]["math_ir"]["expression"]["Constant"]["VectorLiteral"][0]["imaginary"]
            ["numerator"],
        "1"
    );
    let adjoint = run(
        &[
            "algebra",
            r"\begin{bmatrix}1 & i & 0 \\ 0 & 1 & 2\end{bmatrix}^{\dagger}",
            "--emit-ir",
        ],
        0,
    );
    assert_eq!(
        adjoint["result"]["math_ir"]["type"],
        json!({"Matrix":["Complex",{"Fixed":3},{"Fixed":2}]})
    );
    assert!(
        adjoint["result"]["math_ir"]["expression"]["Adjoint"]["Constant"]["MatrixLiteral"]
            .is_array()
    );
    let rectangular = run(
        &[
            "algebra",
            r"\begin{bmatrix}1 & 2\end{bmatrix} * \begin{bmatrix}3 \\ 4\end{bmatrix}",
            "--emit-ir",
        ],
        0,
    );
    assert_eq!(
        rectangular["result"]["math_ir"]["type"],
        json!({"Matrix":["Complex",{"Fixed":1},{"Fixed":1}]})
    );
    assert!(rectangular["result"]["math_ir"]["expression"]["MatrixMultiply"].is_array());

    let dir = temp();
    let input = dir.join("matrix.dsn");
    let file = input.to_str().unwrap();
    let plan = ["proof", "plan", file, "--input-notation", "dsn"];
    fs::write(&input, r"\forall A : \mathbb{C}^{2\times3}, \forall B : \mathbb{C}^{3×2}, {Tr((A\cdot B)†)=Tr((A\cdot B)†)}").unwrap();
    let accepted = run(&plan, 0);
    let goal = &accepted["result"]["obligation"]["goal"]["ForAll"][2]["ForAll"][2];
    assert!(goal["Equality"][0]["Trace"]["Adjoint"]["MatrixMultiply"].is_array());
    let lean = accepted["result"]["lean_statement"].as_str().unwrap();
    assert!(lean.contains("Matrix (Fin 2) (Fin 3) ℂ") && lean.contains(".conjTranspose).trace"));
    fs::write(
        &input,
        r"\forall n : \mathbb{N}, \forall v : \mathbb{C}^{n}, {v=v}",
    )
    .unwrap();
    assert!(run(&plan, 0)["result"]["lean_statement"]
        .as_str()
        .unwrap()
        .contains("Fin v_n → ℂ"));

    let out = dir.join("invalid-evidence");
    for (source, diagnostic) in [
        (
            r"\forall A : \mathbb{C}^{2\times3}, \forall B : \mathbb{C}^{2\times2}, {A*B=A*B}",
            "matrix product/operator domain mismatch",
        ),
        (
            r"\forall A : \mathbb{C}^{2\times3}, {Tr(A)=1}",
            "trace requires square matrix",
        ),
        (
            r"\begin{bmatrix}1&2\\3\end{bmatrix}=\begin{bmatrix}1&2\\3\end{bmatrix}",
            "rectangular shape",
        ),
    ] {
        fs::write(&input, source).unwrap();
        let rejected = run(
            &[
                "verify",
                file,
                "--input-notation",
                "dsn",
                "--output",
                out.to_str().unwrap(),
            ],
            3,
        );
        assert!(
            rejected["error"]["message"]
                .as_str()
                .unwrap()
                .contains(diagnostic),
            "{source}"
        );
        assert!(!out.exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

fn calculated_density_trace() -> Value {
    let fixture = std::path::Path::new(mathlang_cli::ROOT)
        .join("mirp/fixtures/calculation/quantum_density_matrix.json");
    run(&["compute", fixture.to_str().unwrap(), "--emit-ir"], 0)
}

#[test]
fn quantum_trace_request_embeds_entries_and_matches_the_dsn_goal() {
    let calculated = calculated_density_trace();
    let result = &calculated["result"];
    let outcome = &result["answer"]["result"]["outcome"];
    let request = &result["proof_request"];
    assert!(calculated["formal_status"].is_null());
    assert_eq!(request["obligation"]["proof_status"], "UNKNOWN");
    assert_eq!(request["obligation"]["assumptions"], json!([]));
    let goal = &request["obligation"]["goal"];
    assert_eq!(result["math_ir"]["expression"], *goal);
    assert_eq!(
        goal["Equality"][0]["Trace"]["Constant"]["MatrixLiteral"],
        outcome["state"]["entries"]
    );
    assert_eq!(goal["Equality"][1], json!({"Constant":{"One":"Complex"}}));

    let dir = temp();
    let file = dir.join("trace.dsn");
    fs::write(&file, TRACE_DSN).unwrap();
    let planned = run(
        &[
            "proof",
            "plan",
            file.to_str().unwrap(),
            "--input-notation",
            "dsn",
        ],
        0,
    );
    assert_eq!(planned["result"]["obligation"]["goal"], *goal);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn density_trace_is_proved_from_entries_and_wrong_trace_stays_unknown() {
    let dir = temp();
    let calculated = calculated_density_trace();
    let request = dir.join("trace.json");
    let mut claim = calculated["result"]["proof_request"].clone();
    write(&request, &claim);
    let out = dir.join("evidence");
    let verified = run(
        &[
            "verify",
            request.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(verified["formal_status"], "PROVED", "{verified:#}");
    let registry = fs::read_dir(out.join("registry"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        run(&["evidence", "validate", registry.to_str().unwrap()], 0)["formal_status"],
        "PROVED"
    );

    claim["obligation"]["goal"]["Equality"][0]["Trace"]["Constant"]["MatrixLiteral"][0][0]
        ["real"] = json!({"numerator":"0","denominator":"1"});
    write(&request, &claim);
    let changed = run(
        &[
            "verify",
            request.to_str().unwrap(),
            "--output",
            dir.join("changed-matrix").to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(changed["formal_status"], "UNKNOWN");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dsn_quantifiers_build_closed_typed_mathir_and_respect_scope() {
    let directory = temp();
    let input = directory.join("goal.dsn");
    let file = input.to_str().unwrap();
    let args = [
        "proof",
        "plan",
        file,
        "--input-notation",
        "dsn",
        "--dsn-output",
    ];
    fs::write(
        &input,
        r"\forall x : \mathbb{Z}, \exists y \in \mathbb{Z}, { (x+1)=y }",
    )
    .unwrap();
    let result = run(&args, 0);
    assert_eq!(result["formal_status"], "UNKNOWN");
    let result = &result["result"];
    assert_eq!(result["obligation"]["goal"]["ForAll"][0], "x");
    assert_eq!(result["obligation"]["goal"]["ForAll"][2]["Exists"][0], "y");
    assert!(result["lean_statement"]
        .as_str()
        .unwrap()
        .contains("∃ (v_y : ℤ)"));
    assert!(result["dsn_notation"]
        .as_str()
        .unwrap()
        .contains(r"\exists"));
    fs::write(
        &input,
        r"0=0 \land \forall x : \mathbb{Q}, x\ne 0 \implies \frac{x}{x}=1",
    )
    .unwrap();
    let result = run(&args, 0);
    assert!(
        result["result"]["obligation"]["goal"]["LogicalAnd"][1]["ForAll"][2]
            .get("Implies")
            .is_some()
    );
    fs::write(
        &input,
        r"\forall x : \mathbb{Z}, {x=x} \land \exists x : \mathbb{Z}, {x=1}",
    )
    .unwrap();
    run(&args, 0);
    for source in [
        r"\forall x : \mathbb{Z}, {x=x} \land x=x",
        r"\forall x : \mathbb{Z}, \exists x : \mathbb{Z}, x=x",
        r"\forall x : \mathbb{Z}, \exists y : \mathbb{Q}, x=y",
        r"\forall x : \mathbb{Q}, \frac{x}{x}=1",
        r"\forall x : \mathbb{C}, x<x",
    ] {
        fs::write(&input, source).unwrap();
        run(&args, 3);
    }
    fs::write(&input, r"\forall x : \mathbb{Z}, {x=x").unwrap();
    run(&args, 2);
    let output = directory.join("evidence");
    run(
        &[
            "verify",
            file,
            "--input-notation",
            "dsn",
            "--output",
            output.to_str().unwrap(),
        ],
        2,
    );
    assert!(!output.exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn math_exports_format_computations_steps_and_goals() {
    let bin = env!("CARGO_BIN_EXE_mathlang");
    let render = |args: &[&str]| {
        let output = Command::new(bin).args(args).output().unwrap();
        assert!(output.status.success(), "{:#?}", output);
        String::from_utf8(output.stdout).unwrap()
    };
    let path = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    assert_eq!(
        render(&[
            "compute",
            path.join("sqrt.json").to_str().unwrap(),
            "--format",
            "latex"
        ]),
        "6 \\cdot \\sqrt{2}\n"
    );
    assert_eq!(
        render(&["algebra", "phase_a_b^{2}", "--format", "latex"]),
        "\\mathrm{phase\\_a\\_b}^{2}\n"
    );
    let solve = render(&[
        "solve",
        "--input-notation",
        "dsn",
        "\\frac{x^{2}\n}{2}=1",
        "--format",
        "markdown",
    ]);
    assert!(solve.starts_with("$$\n\\begin{gathered}\n"));
    assert!(solve.contains("\\frac{x^{2} }{2}=1 \\\\\n"));
    assert!(solve.contains("x^{2} - 2 = 0 \\\\\n"));
    assert!(solve.ends_with("x \\in \\{-\\sqrt{2}, \\sqrt{2}\\}\n\\end{gathered}\n$$\n"));

    let directory = temp();
    let goal = directory.join("goal.dsn");
    fs::write(
        &goal,
        r"\forall x : \mathbb{Z}, \exists y : \mathbb{Z}, {x=y}",
    )
    .unwrap();
    let displayed = render(&[
        "proof",
        "plan",
        goal.to_str().unwrap(),
        "--input-notation",
        "dsn",
        "--format",
        "markdown",
    ]);
    assert!(displayed.starts_with("$$\n"));
    assert!(displayed.contains(r"\forall \mathrm{x} : \mathbb{Z}"));
    assert!(displayed.contains(r"\exists"));

    let html = directory.join("matrix.html");
    let matrix = path.join("quantum_density_matrix.json");
    let args = [
        "compute",
        matrix.to_str().unwrap(),
        "--format",
        "html",
        "--output",
        html.to_str().unwrap(),
    ];
    let saved = render(&args);
    assert_eq!(fs::read_to_string(&html).unwrap(), saved);
    assert!(saved.starts_with("<!doctype html>"));
    assert!(saved.contains(r"\begin{bmatrix}"));
    assert!(saved.contains(" &amp; "));
    assert!(saved.contains("target.textContent"));
    assert!(saved.contains("trust: false"));
    let collision = Command::new(bin).args(args).output().unwrap();
    assert_eq!(collision.status.code(), Some(8));
    assert!(collision.stdout.is_empty());
    assert_eq!(fs::read_to_string(&html).unwrap(), saved);
    let unsupported = Command::new(bin)
        .args(["doctor", "--format", "latex"])
        .output()
        .unwrap();
    assert_eq!(unsupported.status.code(), Some(4));
    assert!(unsupported.stdout.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn graph_exports_use_verified_functions_roots_and_system_intersections() {
    let bin = env!("CARGO_BIN_EXE_mathlang");
    let render = |args: &[&str]| {
        let output = Command::new(bin)
            .args(args)
            .args(["--format", "graph"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let html = String::from_utf8(output.stdout).unwrap();
        let data = html
            .split_once(r#"<script id="graph-data" type="application/json">"#)
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        serde_json::from_str::<Value>(data).unwrap()
    };
    let definition = render(&["algebra", r"f(t)=t^{3}-t"]);
    assert_eq!(definition["axes"], json!(["t", "f"]));
    assert_eq!(
        definition["series"][0]["coefficients"],
        json!([0.0, -1.0, 0.0, 1.0, 0.0, 0.0])
    );
    assert_eq!(definition["points"], json!([]));
    let function = render(&["algebra", r"f(t)=\frac{t^{2}}{2}; f(\frac{3}{2})"]);
    assert_eq!(function["points"][0]["coordinates"], json!([1.5, 1.125]));
    assert_eq!(function["points"][0]["exact"], json!(["3/2", "9/8"]));

    let system = render(&[
        "solve",
        "--input-notation",
        "dsn",
        r"\begin{cases} 2u+v=3 \\ u-v=1 \end{cases}",
    ]);
    assert_eq!(system["axes"], json!(["u", "v"]));
    assert_eq!(system["series"][0]["coefficients"], json!([2, 1, 3]));
    assert_eq!(system["series"][1]["coefficients"], json!([1, -1, 1]));
    assert_eq!(system["points"][0]["exact"], json!(["4/3", "1/3"]));

    for (input, status) in [
        (r"\begin{cases} x=1 \\ x=2 \end{cases}", "解なし"),
        (r"\begin{cases} y=1 \\ 2y=2 \end{cases}", "無限個の解"),
        (r"\begin{cases} 0=1 \\ 0=0 \end{cases}", "解なし"),
    ] {
        let graph = render(&["solve", "--input-notation", "dsn", input]);
        assert_eq!(graph["status"], status);
        assert_eq!(graph["points"], json!([]));
    }
    let quadratic = render(&["solve", "--input-notation", "dsn", "x^{2}-2=0"]);
    assert_eq!(quadratic["points"][0]["exact"], json!(["−√2", "0"]));
    assert_eq!(quadratic["points"][1]["exact"], json!(["√2", "0"]));
    assert!(
        (quadratic["points"][1]["coordinates"][0].as_f64().unwrap() - 2.0_f64.sqrt()).abs() < 1e-12
    );
    let none = render(&["solve", "--input-notation", "dsn", "x^{2}+1=0"]);
    assert_eq!(none["status"], "実数解なし");
    assert_eq!(none["points"], json!([]));
}

#[test]
fn graph_export_saves_offline_html_and_reports_unsupported_results() {
    let directory = temp();
    let path = directory.join("graph.html");
    let bin = env!("CARGO_BIN_EXE_mathlang");
    let args = [
        "algebra",
        "t^{3}",
        "--format",
        "graph",
        "--quiet",
        "--output",
        path.to_str().unwrap(),
    ];
    let output = Command::new(bin).args(args).output().unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    let html = fs::read_to_string(&path).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("<canvas") && html.contains("ResizeObserver"));
    assert!(!html.contains("<script src="));
    let duplicate = Command::new(bin).args(args).output().unwrap();
    assert_eq!(duplicate.status.code(), Some(8));
    assert_eq!(fs::read_to_string(&path).unwrap(), html);
    for args in [
        vec!["algebra", r"\sum_{i=1}^{3}{i}"],
        vec!["solve", "Solve x^2=1"],
    ] {
        let unsupported = Command::new(bin)
            .args(args)
            .args(["--format", "graph"])
            .output()
            .unwrap();
        assert_eq!(unsupported.status.code(), Some(4));
        assert!(unsupported.stdout.is_empty());
    }
    fs::remove_dir_all(directory).unwrap();
}

const SCIENTIFIC_GOALS: [&str; 2] = ["ln(e)=1", r"\forall x : \mathbb{R}, {sin²x+cos²x=1}"];

#[test]
fn scientific_computation_and_proof_share_ir_and_preserve_unknown() {
    let dir = temp();
    let input = dir.join("goal.dsn");
    let file = input.to_str().unwrap();
    let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
    let plan = ["proof", "plan", file, "--input-notation", "dsn"];
    for (source, calculation_status, holds) in [
        (SCIENTIFIC_GOALS[0], "VERIFIED", json!(true)),
        ("sin²(0)+cos²(0)=1", "VERIFIED", json!(true)),
        ("sin(1)=0", "UNKNOWN", Value::Null),
    ] {
        fs::write(&input, source).unwrap();
        let computed = run(&compute, 0);
        assert_eq!(
            computed["result"]["verification"]["status"],
            calculation_status
        );
        assert_eq!(computed["result"]["relation_holds"], holds);
        let math_ir = &computed["result"]["math_ir"];
        assert_eq!(math_ir["type"], "Proposition");
        assert_eq!(
            math_ir["expression"],
            run(&plan, 0)["result"]["obligation"]["goal"]
        );
        assert_eq!(
            math_ir,
            &run(&["algebra", source, "--emit-ir"], 0)["result"]["math_ir"]
        );
    }

    for (source, lean) in [
        ("tan(π/7)=0", "(Real.tan (Real.pi / (7 : ℝ)))"),
        ("tan(-π/7)=0", "Real.tan"),
        ("log(10)=1", "Real.logb (10 : ℝ)"),
        ("e^{1/2}=exp(1/2)", "Real.rpow"),
        (
            r"\forall x : \mathbb{R}, {0<x \implies ln(x)=ln(x)}",
            "Real.log v_x",
        ),
        (
            r"\forall x : \mathbb{R}, {cos(x)\ne 0 \implies tan(x)=tan(x)}",
            "Real.tan v_x",
        ),
    ] {
        fs::write(&input, source).unwrap();
        assert!(
            run(&plan, 0)["result"]["lean_statement"]
                .as_str()
                .unwrap()
                .contains(lean),
            "{source}"
        );
    }

    let view = std::path::Path::new(mathlang_cli::ROOT)
        .join("mirp/knowledge/usm_math_v0_1_1/catalogue/scientific_ir_views.json");
    for (goal, id) in [
        (SCIENTIFIC_GOALS[1], "IR_RET_HS_SIN_COS_SQUARE"),
        (
            r"\forall t : \mathbb{R}, {ln(exp(t))=t}",
            "IR_RET_HS_LOG_EXP",
        ),
    ] {
        fs::write(&input, goal).unwrap();
        let mut args = plan.to_vec();
        args.extend(["--knowledge", view.to_str().unwrap()]);
        let planned = run(&args, 0);
        assert_eq!(
            planned["result"]["nodes"][0]["source_knowledge"][0]["id"],
            id
        );
        assert_eq!(planned["formal_status"], "UNKNOWN");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scientific_domain_violations_fail_before_formal_evidence() {
    let dir = temp();
    let input = dir.join("goal.dsn");
    let file = input.to_str().unwrap();
    let out = dir.join("evidence");
    let verify = [
        "verify",
        file,
        "--input-notation",
        "dsn",
        "--output",
        out.to_str().unwrap(),
    ];
    for (goal, diagnostic) in [
        ("ln(0)=0", "positive argument"),
        ("log(-1)=0", "positive argument"),
        ("tan(π/2)=0", "tan"),
        ("tan(-3π/2)=0", "tan"),
        ("tan(-π/2)=0", "tan"),
    ] {
        fs::write(&input, goal).unwrap();
        let compute = ["compute", file, "--input-notation", "dsn", "--emit-ir"];
        for response in [run(&compute, 4), run(&verify, 3)] {
            assert!(
                response["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(diagnostic),
                "{goal}"
            );
        }
        assert!(!out.exists());
    }
    for (goal, diagnostic) in [
        (
            r"\forall x : \mathbb{R}, {ln(x)=ln(x)}",
            "positive-argument premise",
        ),
        (
            r"\forall x : \mathbb{R}, {tan(x)=tan(x)}",
            "nonzero-cosine premise",
        ),
        (
            r"\forall x : \mathbb{R}, {x^{1/2}=exp(x)}",
            "positive-base premise",
        ),
    ] {
        fs::write(&input, goal).unwrap();
        assert!(run(&verify, 3)["error"]["message"]
            .as_str()
            .unwrap()
            .contains(diagnostic));
        assert!(!out.exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires a working sealed Lean toolchain and host RSS monitoring"]
fn scientific_identities_and_unknown_replay_with_sealed_evidence() {
    let dir = temp();
    let input = dir.join("goal.dsn");
    for (index, (goal, status)) in [
        (SCIENTIFIC_GOALS[0], "PROVED"),
        (SCIENTIFIC_GOALS[1], "PROVED"),
        ("sin(1)=0", "UNKNOWN"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&input, goal).unwrap();
        let out = dir.join(index.to_string());
        let verified = run(
            &[
                "verify",
                input.to_str().unwrap(),
                "--input-notation",
                "dsn",
                "--output",
                out.to_str().unwrap(),
            ],
            0,
        );
        assert_eq!(verified["formal_status"], status, "{verified:#}");
        let evidence = fs::read_dir(out.join("registry"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            run(&["evidence", "validate", evidence.to_str().unwrap()], 0)["formal_status"],
            status
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dsn_scientific_exact_values_and_undefined_tangents() {
    for (expression, output) in [
        ("sin(π/6)", r"= \frac{1}{2}"),
        (r"\cos(\frac{\pi}{4})", r"= \frac{1}{2} \cdot \sqrt{2}"),
        (r"\tan(-\frac{\pi}{6})", r"= -\frac{1}{3} \cdot \sqrt{3}"),
        ("sin(13*pi/6)", r"= \frac{1}{2}"),
        ("cos(0)", "= 1"),
        ("e^{0}", "= 1"),
    ] {
        let result = run(&["algebra", "--", expression], 0);
        assert_eq!(
            result["result"]["verification"]["status"], "VERIFIED",
            "{expression}"
        );
        assert!(
            result["result"]["dsn_notation"]
                .as_str()
                .unwrap()
                .ends_with(output),
            "{result}"
        );
    }
    for expression in [
        "tan(π/2)",
        r"\tan(3\pi/2+0)",
        r"f(t)=\tan(t); f(\frac{\pi}{2})",
    ] {
        let result = run(&["algebra", expression], 4);
        assert!(result["result"]["diagnostic"]
            .as_str()
            .unwrap()
            .contains("undefined"));
    }
    for (expression, value) in [
        ("sin(1)", 1.0_f64.sin()),
        ("e", std::f64::consts::E),
        (r"\pi", std::f64::consts::PI),
    ] {
        let result = run(&["algebra", expression], 0);
        let data = &result["result"];
        assert_eq!(data["verification"]["status"], "APPROXIMATE");
        assert!(data["dsn_notation"].as_str().unwrap().contains(r"\approx"));
        assert!(
            (data["answer"]["result"]["value"]["approximate"]
                .as_f64()
                .unwrap()
                - value)
                .abs()
                < 1e-14
        );
    }
    let variable = run(&["algebra", r"e^{2} \mid e=2"], 0);
    assert_eq!(variable["result"]["dsn_notation"], "4");
}

#[test]
fn dsn_exponential_and_logarithmic_values_respect_exactness_and_domains() {
    for (expression, output) in [
        ("ln(e)=1", "= 1"),
        (r"\ln(e^{\frac{3}{2}})", r"= \frac{3}{2}"),
        ("ln(exp(1000))", "= 1000"),
        ("ln(exp(π))", r"= \pi"),
        ("exp(0)", "= 1"),
        ("exp(1)", r"= \mathrm{e}"),
        ("exp(ln(2/3))", r"= \frac{2}{3}"),
        ("ln(1)", "= 0"),
        ("log(1/100)", "= -2"),
        (r"\log(10^{1/2})", r"= \frac{1}{2}"),
    ] {
        let result = run(&["algebra", expression], 0);
        let data = &result["result"];
        assert_eq!(data["verification"]["status"], "VERIFIED", "{expression}");
        assert!(
            data["dsn_notation"].as_str().unwrap().ends_with(output),
            "{result}"
        );
    }
    for (expression, expected) in [("ln(e)=1", true), ("ln(e)=2", false), ("exp(1)=e", true)] {
        let result = run(&["algebra", expression], 0);
        assert_eq!(result["result"]["relation_holds"], expected, "{expression}");
    }
    for (expression, expected) in [
        ("exp(2)", 2.0_f64.exp()),
        ("ln(2)", 2.0_f64.ln()),
        ("log(2)", 2.0_f64.log10()),
    ] {
        let result = run(&["algebra", expression], 0);
        let data = &result["result"];
        assert_eq!(data["verification"]["status"], "APPROXIMATE");
        assert!(data["dsn_notation"].as_str().unwrap().contains(r"\approx"));
        let value = data["answer"]["result"]["value"]["approximate"]
            .as_f64()
            .unwrap();
        assert!((value - expected).abs() < 1e-14);
    }
    let unknown = run(&["algebra", "ln(2)=1/2"], 0);
    assert_eq!(unknown["result"]["verification"]["status"], "UNKNOWN");
    assert!(unknown["result"]["relation_holds"].is_null());
    for expression in [
        "ln(0)",
        "log(-2)",
        "exp(ln(0))",
        "log(-e)",
        "ln(1-\\sqrt{2})",
    ] {
        let result = run(&["algebra", expression], 4);
        assert!(
            result["result"]["diagnostic"]
                .as_str()
                .unwrap()
                .contains("positive argument"),
            "{result}"
        );
    }
}

#[test]
fn dsn_scientific_comparisons_and_graphs_use_exact_markers() {
    let folder = temp();
    let input = folder.join("input.dsn");
    for (expression, expected) in [
        ("sin(π/6)=1/2", Some(true)),
        ("sin(π/6)=1/3", Some(false)),
        ("sin(1)=1/2", None),
    ] {
        fs::write(&input, expression).unwrap();
        let result = run(
            &[
                "compute",
                input.to_str().unwrap(),
                "--input-notation",
                "dsn",
            ],
            0,
        );
        assert_eq!(result["result"]["relation_holds"].as_bool(), expected);
        if expected.is_none() {
            assert_eq!(result["result"]["verification"]["status"], "UNKNOWN");
        }
    }
    let output = Command::new(env!("CARGO_BIN_EXE_mathlang"))
        .args(["algebra", "f(x)=sin(x); f(π/6)", "--format", "graph"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let html = String::from_utf8(output.stdout).unwrap();
    let data = html
        .split_once(r#"<script id="graph-data" type="application/json">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let data: Value = serde_json::from_str(data).unwrap();
    assert_eq!(data["series"][0]["expression"]["op"], "sin");
    assert_eq!(data["points"][0]["exact"], json!(["π/6", "1/2"]));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn rational_statistics_and_radical_operations_have_cli_evidence() {
    let fixtures = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for (file, id, kind) in [
        ("covariance.json", "EXACT_DATA_COVARIANCE", "COVARIANCE"),
        ("weights.json", "EXACT_WEIGHT_NORMALIZATION", "WEIGHTS"),
        (
            "expectation.json",
            "EXACT_DISCRETE_EXPECTATION",
            "EXPECTATION",
        ),
        (
            "exact_expression.json",
            "EXACT_RADICAL_NORMAL_FORM",
            "EXACT_EXPRESSION",
        ),
        (
            "exact_equal.json",
            "EXACT_RADICAL_EQUALITY",
            "EXACT_COMPARISON",
        ),
        (
            "exact_compare.json",
            "EXACT_RADICAL_COMPARISON",
            "EXACT_COMPARISON",
        ),
    ] {
        let path = fixtures.join(file);
        let response = run(&["compute", path.to_str().unwrap()], 0);
        let result = &response["result"];
        assert_eq!(result["trace"]["knowledge_id"], id);
        assert_eq!(
            result["knowledge_decision"]["activation"]["knowledge_id"],
            id
        );
        assert_eq!(result["answer"]["kind"], kind);
        assert_eq!(result["verification"]["status"], "VERIFIED");
        assert!(result.get("dsn_notation").is_none());
        assert_eq!(result["verification"]["formal_status"], "NOT_CHECKED");
        assert!(result["explanation"][0].as_str().unwrap().contains(id));
        assert!(response["formal_status"].is_null());
    }
    let path = fixtures.join("comparison_limit.json");
    let limited = run(&["compute", path.to_str().unwrap()], 6);
    assert!(limited["result"].get("answer").is_none());
    assert!(limited["result"]["diagnostic"]
        .as_str()
        .unwrap()
        .starts_with("RESOURCE_LIMIT"));
    let directory = temp();
    let path = directory.join("invalid.json");
    for request in [
        json!({"operation":"DATA_COVARIANCE","x":[],"y":[]}),
        json!({"operation":"NORMALIZE_WEIGHTS","weights":[{"numerator":-1,"denominator":1}]}),
        json!({"operation":"DISCRETE_EXPECTATION","values":[{"numerator":1,"denominator":1}],"weights":[{"numerator":2,"denominator":1}]}),
        json!({"operation":"NORMALIZE_EXACT","expression":{"terms":[{"coefficient":{"numerator":1,"denominator":1},"radicand":-1}]}}),
    ] {
        write(&path, &request);
        run(&["compute", path.to_str().unwrap()], 4);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn exact_plane_geometry_has_cli_results_degeneracy_and_evidence() {
    let fixtures = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for (file, id, kind) in [
        (
            "plane_distance.json",
            "GEOMETRY_PLANE_DISTANCE",
            "PLANE_DISTANCE",
        ),
        (
            "plane_dot.json",
            "GEOMETRY_PLANE_DOT_PRODUCT",
            "PLANE_DOT_PRODUCT",
        ),
        (
            "plane_orthogonal.json",
            "GEOMETRY_PLANE_ORTHOGONAL",
            "PLANE_ORTHOGONALITY",
        ),
        (
            "triangle_area.json",
            "GEOMETRY_TRIANGLE_AREA",
            "TRIANGLE_AREA",
        ),
        (
            "line_line.json",
            "GEOMETRY_LINE_LINE_INTERSECTIONS",
            "GEOMETRY_INTERSECTIONS",
        ),
        (
            "line_circle.json",
            "GEOMETRY_LINE_CIRCLE_INTERSECTIONS",
            "GEOMETRY_INTERSECTIONS",
        ),
        (
            "circle_circle.json",
            "GEOMETRY_CIRCLE_CIRCLE_INTERSECTIONS",
            "GEOMETRY_INTERSECTIONS",
        ),
    ] {
        let path = fixtures.join(file);
        let response = run(&["compute", path.to_str().unwrap()], 0);
        let result = &response["result"];
        assert_eq!(result["trace"]["knowledge_id"], id);
        assert_eq!(
            result["knowledge_decision"]["activation"]["knowledge_id"],
            id
        );
        assert_eq!(result["answer"]["kind"], kind);
        assert_eq!(result["verification"]["status"], "VERIFIED");
        assert_eq!(result["verification"]["formal_status"], "NOT_CHECKED");
        assert!(result["explanation"][0].as_str().unwrap().contains(id));
        assert!(response["formal_status"].is_null());
    }
    let path = fixtures.join("coincident_circles.json");
    let infinite = run(&["compute", path.to_str().unwrap()], 0);
    assert_eq!(
        infinite["result"]["answer"]["intersection"]["infinite"],
        true
    );
    assert_eq!(
        infinite["result"]["answer"]["intersection"]["relation"],
        "COINCIDENT"
    );
    assert!(infinite["result"]["explanation"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().unwrap().contains("交点は無限個")));
    let path = fixtures.join("point_circles.json");
    let point = run(&["compute", path.to_str().unwrap()], 0);
    assert_eq!(point["result"]["answer"]["intersection"]["infinite"], false);
    assert_eq!(
        point["result"]["answer"]["intersection"]["points"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let directory = temp();
    let path = directory.join("invalid.json");
    for request in [
        serde_json::json!({"operation":"PLANE_DISTANCE","a":[],"b":[]}),
        serde_json::json!({"operation":"LINE_LINE_INTERSECTIONS","first":{"a":{"numerator":0,"denominator":1},"b":{"numerator":0,"denominator":1},"c":{"numerator":0,"denominator":1}},"second":{"a":{"numerator":1,"denominator":1},"b":{"numerator":0,"denominator":1},"c":{"numerator":0,"denominator":1}}}),
    ] {
        write(&path, &request);
        run(&["compute", path.to_str().unwrap()], 4);
    }
    fs::remove_dir_all(directory).unwrap();
}
#[test]
fn arguments_and_output_contract() {
    for flag in ["--help", "--version"] {
        assert!(Command::new(env!("CARGO_BIN_EXE_mathlang"))
            .arg(flag)
            .status()
            .unwrap()
            .success());
    }
    let r = run(&["bogus"], 2);
    assert_eq!(r["execution_status"], "ERROR");
    assert_eq!(r["error"]["category"], "INPUT");
    let p = temp();
    let path = p.join("result.json");
    let o = fixtures::usm().remove(0).0;
    let model = fixtures::model(&[o]);
    let input = p.join("model.json");
    write(&input, &model);
    let v = run(
        &[
            "model",
            "check",
            input.to_str().unwrap(),
            "--output",
            path.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(
        v,
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap()
    );
    run(
        &[
            "model",
            "check",
            input.to_str().unwrap(),
            "--output",
            path.to_str().unwrap(),
        ],
        8,
    );
    let result = Command::new(env!("CARGO_BIN_EXE_mathlang"))
        .args(["model", "check", input.to_str().unwrap(), "--quiet"])
        .output()
        .unwrap();
    assert!(result.stdout.is_empty());
}
#[test]
fn models_normalization_and_comparison() {
    let p = temp();
    let path = p.join("model.json");
    let other = p.join("other.json");
    let o = fixtures::usm().remove(0).0;
    let mut m = fixtures::model(&[o]);
    m.definitions
        .insert("q".into(), MathExpr::Constant(Constant::Rational(2, 4)));
    write(&path, &m);
    let before = fs::read(&path).unwrap();
    let v = run(&["model", "normalize", path.to_str().unwrap()], 0);
    assert_eq!(
        v["result"]["definitions"]["q"],
        json!({"Constant":{"Rational":[1,2]}})
    );
    assert_eq!(before, fs::read(&path).unwrap());
    run(&["model", "inspect", path.to_str().unwrap()], 0);
    let v = run(
        &["compare", path.to_str().unwrap(), path.to_str().unwrap()],
        0,
    );
    assert_eq!(v["result"]["comparability"], "CONDITIONALLY_COMPARABLE");
    assert!(v["result"]["ranking"].is_null());
    m.proof_obligations[0].goal = MathExpr::eq(
        MathExpr::Constant(Constant::Natural(1)),
        MathExpr::Constant(Constant::Natural(2)),
    );
    write(&other, &m);
    assert_eq!(
        run(
            &["compare", path.to_str().unwrap(), other.to_str().unwrap()],
            0
        )["result"]["comparability"],
        "NOT_COMPARABLE"
    );
    m.proof_obligations[0].goal = MathExpr::var("unbound");
    write(&other, &m);
    run(&["model", "check", other.to_str().unwrap()], 3);
    let mut v = json!(m);
    v["surprise"] = json!(true);
    write(&other, &v);
    run(&["model", "check", other.to_str().unwrap()], 2);
    fs::write(&other, "not json").unwrap();
    run(&["model", "check", other.to_str().unwrap()], 2);
}
#[test]
fn plan_and_candidates_never_prove() {
    let p = temp();
    let path = p.join("obligation.json");
    let mut o = fixtures::usm().remove(0).0;
    o.context = Context::default();
    o.assumptions.clear();
    o.goal = MathExpr::forall(
        "x",
        MathType::Bool,
        MathExpr::eq(MathExpr::var("x"), MathExpr::Constant(Constant::Bool(true))),
    );
    write(&path, &o);
    let v = run(&["proof", "plan", path.to_str().unwrap()], 0);
    assert_eq!(v["formal_status"], "UNKNOWN");
    assert!(!v["result"]["nodes"].as_array().unwrap().is_empty());
    let v = run(&["proof", "counterexample", path.to_str().unwrap()], 0);
    assert_eq!(v["formal_status"], "UNKNOWN");
    assert_eq!(v["result"]["candidates"].as_array().unwrap().len(), 1);
    o.goal = MathExpr::forall(
        "x",
        MathType::Finite(1001),
        MathExpr::eq(MathExpr::var("x"), MathExpr::var("x")),
    );
    write(&path, &o);
    run(&["proof", "counterexample", path.to_str().unwrap()], 6);
    o.goal = MathExpr::forall(
        "x",
        MathType::Nat,
        MathExpr::eq(MathExpr::var("x"), MathExpr::var("x")),
    );
    write(&path, &o);
    run(&["proof", "counterexample", path.to_str().unwrap()], 4);
}
#[test]
fn proof_plan_uses_supplied_knowledge_catalogue() {
    let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../mirp/knowledge/usm_math_v0_1_1/catalogue");
    let views: Vec<Value> =
        serde_json::from_slice(&fs::read(pack.join("ir_views.json")).unwrap()).unwrap();
    let p = temp();
    let path = p.join("obligation.json");
    write(&path, &views[0]["obligation"]);
    let id = views[0]["knowledge_id"].as_str().unwrap();
    let legacy = run(&["proof", "plan", path.to_str().unwrap()], 0);
    assert!(legacy["result"]["nodes"][0]["source_knowledge"]
        .as_array()
        .unwrap()
        .is_empty());
    let catalogue = pack.join("all_with_legacy.json");
    let v = run(
        &[
            "proof",
            "plan",
            path.to_str().unwrap(),
            "--knowledge",
            catalogue.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(v["formal_status"], "UNKNOWN");
    assert!(v["result"]["nodes"][0]["source_knowledge"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"] == id));
    assert_ne!(
        v["result"]["knowledge_revision"],
        legacy["result"]["knowledge_revision"]
    );
    let v = run(&["knowledge", "inspect", catalogue.to_str().unwrap()], 0);
    assert_eq!(v["result"]["summary"]["units"], 245);
    assert_eq!(v["result"]["summary"]["formal_ir_conclusions"], 18);
    assert_eq!(
        v["result"]["summary"]["conclusion_formats"],
        serde_json::json!({"MathIR":18,"Lean4.ElaboratedProposition.v1":198,"DESCRIPTIVE_TEXT":29})
    );
    run(
        &[
            "proof",
            "plan",
            path.to_str().unwrap(),
            "--knowledge",
            p.join("missing.json").to_str().unwrap(),
        ],
        8,
    );
}
#[test]
fn pipeline_runs_lean_only_for_dsn_computable_cases() {
    let p = temp();
    let inputs = p.join("inputs");
    fs::create_dir(&inputs).unwrap();
    let (o, recipe, refutation) = fixtures::usm().remove(0);
    write(
        &inputs.join("a-ok.json"),
        &json!({"obligation":o,"recipe":recipe,"refutation":refutation}),
    );
    let mut bad = json!(o);
    bad["id"] = json!("LIMIT");
    bad["goal"] = json!({"Limit":{"Variable":"x"}});
    write(&inputs.join("b-limit.json"), &bad);
    let out = p.join("run");
    let v = run(
        &[
            "pipeline",
            inputs.to_str().unwrap(),
            "--lean-isolation",
            "skip",
            "--output",
            out.to_str().unwrap(),
        ],
        0,
    );
    let summary = &v["result"]["summary"];
    assert_eq!(summary["cases"], 2);
    assert_eq!(summary["dsn_computable"], 1);
    assert_eq!(summary["lean_checked"], 0);
    assert_eq!(summary["blocked"][0]["id"], "LIMIT");
    assert_eq!(summary["blocked"][0]["blocked_at"], "ir_decode");
    assert!(v["result"]["stage2"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["formal_status"] == "UNKNOWN" && s["lean_checked"] == false));
    for f in [
        "stage1_results.json",
        "stage2_results.json",
        "summary.json",
        "environment.json",
        "artifact_manifest.json",
    ] {
        assert!(out.join(f).exists(), "{f}");
    }
    // Output directories are never reused.
    run(
        &[
            "pipeline",
            inputs.to_str().unwrap(),
            "--lean-isolation",
            "skip",
            "--output",
            out.to_str().unwrap(),
        ],
        8,
    );
    let v = run(
        &[
            "pipeline",
            "usm",
            "--lean-isolation",
            "skip",
            "--output",
            p.join("usm").to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(v["result"]["summary"]["dsn_computable"], 9);
}
#[test]
fn evidence_integrity_and_stale_revision() {
    let p = temp();
    let o = fixtures::usm().remove(0).0;
    let input = p.join("proof_obligations.json");
    write(&input, &vec![o.clone()]);
    let proof = VerificationEvidence::unresolved(&o, FormalStatus::Unknown, "unproved").unwrap();
    let dir = proof.persist(&p.join("registry"), &o, None, None).unwrap();
    let v = run(&["evidence", "validate", dir.to_str().unwrap()], 0);
    assert_eq!(v["formal_status"], "UNKNOWN");
    assert!(v["result"]["revision_current"].is_null());
    let mut r = ModelRegistry::default();
    let mut m = fixtures::model(&[o]);
    r.register(m.clone()).unwrap();
    m.revision = 2;
    for o in &mut m.proof_obligations {
        o.model_revision = 2;
    }
    r.register(m).unwrap();
    let reg = p.join("registry.json");
    write(&reg, &r);
    run(
        &[
            "evidence",
            "validate",
            dir.to_str().unwrap(),
            "--registry",
            reg.to_str().unwrap(),
        ],
        7,
    );
    run(
        &[
            "knowledge",
            "impact",
            reg.to_str().unwrap(),
            "--revision",
            "1",
        ],
        0,
    );
    let mut knowledge = mathlang_mirp::knowledge::KnowledgeSpace::legacy();
    let mut knowledge_registry = ModelRegistry::default();
    knowledge_registry.import_knowledge(&knowledge);
    let id = knowledge.units().next().unwrap().knowledge_id.clone();
    let mut target = fixtures::usm().remove(0).0;
    target.dependencies = vec![knowledge_registry.snapshot(&id).unwrap()];
    let mut dependent = fixtures::model(&[target.clone()]);
    dependent.dependencies = target.dependencies.clone();
    knowledge_registry.register(dependent).unwrap();
    let evidence =
        VerificationEvidence::unresolved(&target, FormalStatus::Unknown, "pending").unwrap();
    let kroot = p.join("knowledge-target");
    fs::create_dir(&kroot).unwrap();
    write(&kroot.join("proof_obligations.json"), &target);
    let kdir = evidence
        .persist(&kroot.join("registry"), &target, None, None)
        .unwrap();
    let mut units: Vec<_> = knowledge.units().cloned().collect();
    units
        .iter_mut()
        .find(|u| u.knowledge_id == id)
        .unwrap()
        .priority += 1;
    knowledge = mathlang_mirp::knowledge::KnowledgeSpace::empty();
    knowledge.register_batch(units).unwrap();
    knowledge_registry.import_knowledge(&knowledge);
    let kr = p.join("knowledge-registry.json");
    write(&kr, &knowledge_registry);
    run(
        &[
            "evidence",
            "validate",
            kdir.to_str().unwrap(),
            "--registry",
            kr.to_str().unwrap(),
        ],
        7,
    );
    let impact = run(
        &[
            "knowledge",
            "impact",
            kr.to_str().unwrap(),
            "--revision",
            "1",
        ],
        0,
    );
    assert!(!impact["result"]["models"][0]["stale_targets"]
        .as_array()
        .unwrap()
        .is_empty());
    let path = dir.join("evidence.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    v["proof_result"] = json!("PROVED");
    write(&path, &v);
    run(&["evidence", "validate", dir.to_str().unwrap()], 7);
    run(
        &["evidence", "show", p.join("missing").to_str().unwrap()],
        7,
    );
}
#[test]
fn config_and_paths() {
    let p = temp();
    let config = p.join("config.toml");
    fs::write(&config, "[verification]\nmax_rss_mib = 4096\n").unwrap();
    run(&["doctor", "--config", config.to_str().unwrap()], 4);
    fs::write(&config, "[cli]\noutput_format = 'nonsense'\n").unwrap();
    run(&["doctor", "--config", config.to_str().unwrap()], 2);
    fs::write(&config, "[runtime]\nmode = 'cloud'\n").unwrap();
    run(&["doctor", "--config", config.to_str().unwrap()], 4);
    run(&["knowledge", "update", "anything.json"], 4);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&p, p.join("link")).unwrap();
        assert!(mathlang_cli::safe_path(&p.join("link/out")).is_err());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let directory = p.join("readonly");
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
        let denied = directory.join("result.json");
        run(
            &[
                "knowledge",
                "update",
                "unused.json",
                "--output",
                denied.to_str().unwrap(),
            ],
            8,
        );
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(mathlang_cli::safe_path(&p.join("../outside")).is_err());
}

#[test]
fn classical_physics_cli_preserves_units_context_and_conditional_evidence() {
    let fixtures = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for op in [
        "constant_acceleration",
        "newton_force",
        "newton_acceleration",
        "constant_force_work",
        "kinetic_energy",
        "work_energy",
    ] {
        let file = fixtures.join(format!("physics_{op}.json"));
        let response = run(&["compute", file.to_str().unwrap()], 0);
        assert_eq!(
            response["result"]["trace"]["knowledge_id"],
            format!("PHYSICS_{}", op.to_uppercase())
        );
        assert_eq!(response["result"]["answer"]["kind"], "PHYSICS");
        assert_eq!(
            response["result"]["answer"]["result"]["context"]["frame"]["id"],
            "lab"
        );
        assert_eq!(
            response["result"]["answer"]["result"]["applicability"],
            "CONDITIONAL_ON_DECLARED_ASSUMPTIONS"
        );
        assert_eq!(response["result"]["verification"]["status"], "VERIFIED");
        assert_eq!(
            response["result"]["verification"]["formal_status"],
            "NOT_CHECKED"
        );
    }
    let dir = temp();
    let path = dir.join("request.json");
    let base: Value =
        serde_json::from_slice(&fs::read(fixtures.join("physics_work_energy.json")).unwrap())
            .unwrap();
    let mut v = base.clone();
    v["net_work"]["value"]["numerator"] = json!(71);
    write(&path, &v);
    let response = run(&["compute", path.to_str().unwrap()], 0);
    assert_eq!(
        response["result"]["answer"]["result"]["outcome"]["consistent"],
        false
    );
    assert_eq!(
        response["result"]["answer"]["result"]["outcome"]["residual"]["value"]["numerator"],
        "-1"
    );
    for v in [
        {
            let mut v = base.clone();
            v["net_work"]["unit"] = json!("N");
            v
        },
        {
            let mut v = base.clone();
            v["final_velocity"]["frame_id"] = json!("other");
            v
        },
        {
            let mut v = base.clone();
            v["context"]["assumptions"] = json!([]);
            v
        },
        {
            let mut v = base.clone();
            v["context"]["frame"]["kind"] = json!("ROTATING");
            v
        },
        {
            let mut v = base.clone();
            v["context"]["model"] = json!("RELATIVISTIC_PARTICLE");
            v
        },
    ] {
        write(&path, &v);
        run(&["compute", path.to_str().unwrap()], 4);
    }
    let mut v = base;
    v["context"]["injected"] = json!(true);
    write(&path, &v);
    run(&["compute", path.to_str().unwrap()], 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn finite_quantum_cli_preserves_exact_complex_states_and_error_contracts() {
    let fixtures = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for op in [
        "normalize",
        "inner_product",
        "born",
        "expectation",
        "density_matrix",
        "unitary",
    ] {
        let file = fixtures.join(format!("quantum_{op}.json"));
        let response = run(&["compute", file.to_str().unwrap()], 0);
        assert_eq!(
            response["result"]["trace"]["knowledge_id"],
            format!("QUANTUM_{}", op.to_uppercase())
        );
        assert_eq!(response["result"]["answer"]["kind"], "QUANTUM");
        assert_eq!(
            response["result"]["answer"]["result"]["basis"]["id"],
            "qubit_z"
        );
        assert_eq!(response["result"]["verification"]["status"], "VERIFIED");
        assert_eq!(
            response["result"]["verification"]["method"],
            "EXACT_COMPLEX_IDENTITY_CHECK"
        );
        assert_eq!(
            response["result"]["verification"]["formal_status"],
            "NOT_CHECKED"
        );
    }
    let dir = temp();
    let path = dir.join("request.json");
    let base: Value =
        serde_json::from_slice(&fs::read(fixtures.join("quantum_born.json")).unwrap()).unwrap();
    let normalize = run(
        &[
            "compute",
            fixtures.join("quantum_normalize.json").to_str().unwrap(),
        ],
        0,
    );
    let mut v = base.clone();
    v["state"] = normalize["result"]["answer"]["result"]["outcome"]["state"].clone();
    v["state"]["kind"] = json!("PURE");
    write(&path, &v);
    let response = run(&["compute", path.to_str().unwrap()], 0);
    assert_eq!(
        response["result"]["answer"]["result"]["outcome"]["probabilities"],
        json!([{"numerator":"1","denominator":"2"},{"numerator":"1","denominator":"2"}])
    );
    for v in [
        {
            let mut v = base.clone();
            v["state"]["squared_scale"] = json!({"numerator":1,"denominator":1});
            v
        },
        {
            let mut v = base.clone();
            v["state"]["basis_id"] = json!("other");
            v
        },
        {
            let mut v = base.clone();
            v["projectors"].as_array_mut().unwrap().pop();
            v
        },
        {
            let mut v = base.clone();
            v["state"]["amplitudes"] = json!([]);
            v
        },
        {
            let mut v = base.clone();
            v["state"]["amplitudes"][0]["real"]["denominator"] = json!(0);
            v
        },
    ] {
        write(&path, &v);
        run(&["compute", path.to_str().unwrap()], 4);
    }
    let mut v = base;
    v["state"]["unexamined"] = json!(true);
    write(&path, &v);
    run(&["compute", path.to_str().unwrap()], 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn qrm_quantum_extension_runs_through_cli_including_requests_larger_than_argv_limit() {
    let fixtures = std::path::Path::new(mathlang_cli::ROOT).join("mirp/fixtures/calculation");
    for op in ["mix", "effect_score", "charpoly"] {
        let file = fixtures.join(format!("quantum_{op}.json"));
        let response = run(&["compute", file.to_str().unwrap()], 0);
        assert_eq!(
            response["result"]["trace"]["knowledge_id"],
            format!("QUANTUM_{}", op.to_uppercase())
        );
        assert_eq!(response["result"]["verification"]["status"], "VERIFIED");
    }
    // 32-dimensional maximally mixed state with zero entries written as 0/10^40:
    // the JSON request exceeds Linux's 128 KiB single-argument limit.
    let n = 32;
    let big = format!("1{}", "0".repeat(40));
    let entries: Vec<Vec<Value>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| {
                    let (num, den) = if i == j {
                        ("1".to_string(), "32".to_string())
                    } else {
                        ("0".to_string(), big.clone())
                    };
                    json!({"real":{"numerator":num,"denominator":den},
                           "imaginary":{"numerator":"0","denominator":big}})
                })
                .collect()
        })
        .collect();
    let request = json!({"operation":"QUANTUM_DENSITY_MATRIX",
        "basis":{"id":"b","labels":(0..n).map(|i| format!("e{i}")).collect::<Vec<_>>()},
        "state":{"kind":"MIXED","basis_id":"b","entries":entries}});
    let body = serde_json::to_vec(&request).unwrap();
    assert!(body.len() > 131_072, "request must exceed argv limit");
    let directory = temp();
    let input = directory.join("large.json");
    fs::write(&input, body).unwrap();
    let response = run(&["compute", input.to_str().unwrap()], 0);
    assert_eq!(
        response["result"]["answer"]["result"]["outcome"]["purity"],
        json!({"numerator":"1","denominator":"32"})
    );
}
