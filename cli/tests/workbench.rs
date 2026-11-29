use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Workbench(Child);
impl Drop for Workbench {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(address: &str, headers: &str, body: &str) -> (u16, String) {
    let mut client = TcpStream::connect(address).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    write!(
        client,
        "{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .expect("valid HTTP response");
    let code = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, body.into())
}

#[test]
#[ignore = "requires permission to bind and connect to a loopback HTTP server"]
fn workbench_reuses_all_three_calculation_paths_and_checks_request_origin() {
    let mut server = Workbench(
        Command::new(env!("CARGO_BIN_EXE_mathlang"))
            .args(["serve", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut url = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    let origin = url.trim();
    let address = origin.strip_prefix("http://").expect("loopback server URL");
    assert!(address.starts_with("127.0.0.1:"));

    let (code, html) = request(
        address,
        &format!("GET / HTTP/1.1\r\nHost: {address}\r\n"),
        "",
    );
    assert_eq!(code, 200);
    assert!(html.contains("数式ワークベンチ") && html.contains("sandbox=\"allow-scripts\""));

    let post = |mode: &str, expression: &str, requester: &str| {
        let headers = format!("POST /api/calculate HTTP/1.1\r\nHost: {address}\r\nOrigin: {requester}\r\nContent-Type: application/json\r\n");
        let input = json!({"mode":mode,"expression":expression}).to_string();
        let (code, response) = request(address, &headers, &input);
        (code, serde_json::from_str::<Value>(&response).unwrap())
    };

    let (code, quadratic) = post("solve", r"\frac{x^{2}}{2}=1", origin);
    assert_eq!(code, 200);
    assert_eq!(quadratic["status"], "検算済み");
    assert_eq!(quadratic["answer"], r"x \in \{-\sqrt{2}, \sqrt{2}\}");
    assert!(quadratic["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|step| step == "x^{2} - 2 = 0"));
    assert!(quadratic["graph"].as_str().unwrap().contains("√2"));

    let (code, system) = post("solve", r"\begin{cases} x=2 \\ y=3 \end{cases}", origin);
    assert_eq!(code, 200);
    assert_eq!(system["normalized"], json!(["x = 2", "y = 3"]));
    assert!(system["graph"]
        .as_str()
        .unwrap()
        .contains("\"exact\":[\"2\",\"3\"]"));

    let (code, function) = post("algebra", r"f(t)=t^{2}; f(2)", origin);
    assert_eq!(code, 200);
    assert_eq!(function["answer"], "f(2) = 4");
    assert!(function["graph"]
        .as_str()
        .unwrap()
        .contains("\"exact\":[\"2\",\"4\"]"));

    let (code, exact) = post("exact", r"\sqrt{72}", origin);
    assert_eq!(code, 200);
    assert_eq!(exact["answer"], r"6 \cdot \sqrt{2}");
    assert!(exact["graph"].is_null());

    let (code, trig) = post("algebra", "f(t)=sin(t); f(π/6)", origin);
    assert_eq!(code, 200);
    assert_eq!(trig["status"], "検算済み");
    assert!(trig["answer"].as_str().unwrap().ends_with(r"= \frac{1}{2}"));
    assert!(trig["graph"]
        .as_str()
        .unwrap()
        .contains("\"exact\":[\"π/6\",\"1/2\"]"));
    let (code, approximate) = post("exact", "e", origin);
    assert_eq!(code, 200);
    assert_eq!(approximate["status"], "近似値");

    for (expression, operation, point) in [
        ("f(x)=ln(x); f(e)", "ln", r#"["e","1"]"#),
        ("f(x)=log(x); f(100)", "log", r#"["100","2"]"#),
        ("f(x)=exp(x); f(0)", "exp", r#"["0","1"]"#),
    ] {
        let (code, response) = post("algebra", expression, origin);
        assert_eq!(code, 200);
        assert_eq!(response["status"], "検算済み");
        let graph = response["graph"].as_str().unwrap();
        assert!(graph.contains(&format!(r#""op":"{operation}""#)));
        assert!(graph.contains(&format!(r#""exact":{point}"#)));
    }
    let (code, identity) = post("exact", "ln(e)=1", origin);
    assert_eq!(code, 200);
    assert_eq!(identity["status"], "入力した関係は成立");
    let (code, domain) = post("algebra", "f(x)=ln(x); f(0)", origin);
    assert_eq!(code, 422);
    assert!(domain["error"]
        .as_str()
        .unwrap()
        .contains("positive argument"));

    let (code, derivative) = post("algebra", r"\frac{d}{dx}{\sin(2x)+\ln(x)}", origin);
    assert_eq!(code, 200);
    assert_eq!(derivative["status"], "厳密な導関数");
    assert!(derivative["answer"]
        .as_str()
        .unwrap()
        .starts_with("f'(x) = "));
    assert!(derivative["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|step| step.as_str().unwrap().contains("合成関数の微分")));
    let graph = derivative["graph"].as_str().unwrap();
    let data = graph
        .split_once(r#"<script id="graph-data" type="application/json">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let data: Value = serde_json::from_str(data).unwrap();
    let series = data["series"].as_array().unwrap();
    assert_eq!(series.len(), 2);
    assert_eq!(series[1]["domain"], series[0]["expression"]);
    assert!(series[1]["label"].as_str().unwrap().starts_with("f'(x) = "));

    let (code, definite) = post("algebra", r"\int_{\pi}^{0}{\sin(t)}\,dt", origin);
    assert_eq!(code, 200);
    assert_eq!(definite["status"], "厳密な積分結果");
    assert!(definite["answer"].as_str().unwrap().ends_with("= -2"));
    assert!(definite["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row.as_str().unwrap().contains(r"\right]_")));
    let graph = definite["graph"].as_str().unwrap();
    assert!(graph.contains(r#""labels":["π","0"]"#));
    assert!(graph.contains(r#""op":"sin"#));

    let (code, indefinite) = post("algebra", r"\int{\ln(x)}\,dx", origin);
    assert_eq!(code, 200);
    assert!(indefinite["answer"].as_str().unwrap().ends_with("+ C"));
    assert!(indefinite["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row.as_str().unwrap().contains("部分積分")));
    assert!(!indefinite["graph"]
        .as_str()
        .unwrap()
        .contains("\"interval\":"));

    for (input, method, formula, answer) in [
        (
            r"\int{x exp(x²)}\,dx",
            "置換積分",
            r"\int \exp(u)\,du",
            r"(\frac{1}{2} \cdot \exp((x)^{2})) + C",
        ),
        (
            r"\int{x exp(x)}\,dx",
            "部分積分",
            r"uv - \int v\,du",
            r"((x \cdot \exp(x)) - \exp(x)) + C",
        ),
    ] {
        let (code, result) = post("algebra", input, origin);
        assert_eq!(code, 200);
        assert_eq!(result["status"], "厳密な積分結果");
        assert!(result["answer"].as_str().unwrap().ends_with(answer));
        for snippet in [method, formula] {
            assert!(result["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row.as_str().unwrap().contains(snippet)));
        }
        assert!(result["graph"].as_str().unwrap().contains(r#""op":"exp"#));
    }

    let (code, invalid) = post("algebra", "x^{6}", origin);
    assert_eq!(code, 422);
    assert!(invalid["error"].as_str().unwrap().contains("exponent"));
    let (code, denied) = post("exact", "1", "http://example.test");
    assert_eq!(code, 403);
    assert!(denied.get("answer").is_none());
    assert_eq!(
        request(address, "GET / HTTP/1.1\r\nHost: example.test\r\n", "").0,
        403
    );
}
