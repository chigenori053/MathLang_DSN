use crate::{
    commands, envelope, graph, run_id, Cli, Command, Config, Error, Format, Result, SolveNotation,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const BODY_LIMIT: usize = 65_536;
const EXPRESSION_LIMIT: usize = 8192;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Solve,
    Algebra,
    Exact,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    mode: Mode,
    expression: String,
}

pub fn serve(port: u16, config: Config) -> Result<()> {
    let server = Server::http((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|error| Error::new(5, error))?;
    let address = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| Error::new(5, "missing workbench address"))?;
    let host = address.to_string();
    let origin = format!("http://{host}");
    println!("{origin}");
    for mut request in server.incoming_requests() {
        let (status, kind, body) = handle(&mut request, &host, &origin, &config);
        let response = Response::from_string(body)
            .with_status_code(StatusCode(status))
            .with_header(header("Content-Type", kind))
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header("X-Content-Type-Options", "nosniff"));
        let _ = request.respond(response);
    }
    Ok(())
}

fn header(field: &'static str, value: &'static str) -> Header {
    Header::from_bytes(field, value).expect("static HTTP header")
}

fn values<'a>(request: &'a Request, field: &'static str) -> impl Iterator<Item = &'a str> {
    request
        .headers()
        .iter()
        .filter(move |header| header.field.equiv(field))
        .map(|header| header.value.as_str())
}

fn error_response(status: u16, message: impl ToString) -> (u16, &'static str, String) {
    (
        status,
        "application/json; charset=utf-8",
        json!({"error":message.to_string()}).to_string(),
    )
}

fn handle(
    request: &mut Request,
    host: &str,
    origin: &str,
    config: &Config,
) -> (u16, &'static str, String) {
    if !one_host(request, host) {
        return error_response(403, "ローカルのワークベンチ URL を使ってください。");
    }
    match (request.method(), request.url()) {
        (&Method::Get, "/") => (
            200,
            "text/html; charset=utf-8",
            include_str!("web/index.html").into(),
        ),
        (&Method::Get, "/workbench.js") => (
            200,
            "text/javascript; charset=utf-8",
            include_str!("web/workbench.js").into(),
        ),
        (&Method::Post, "/api/calculate") => {
            if values(request, "Origin").any(|value| value != origin) {
                return error_response(403, "別のページからの計算リクエストは受け付けません。");
            }
            let mut types = values(request, "Content-Type");
            let json_type = types.next().is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
            });
            if !json_type || types.next().is_some() {
                return error_response(
                    415,
                    "Content-Type は application/json を指定してください。",
                );
            }
            drop(types);
            if request
                .body_length()
                .is_some_and(|length| length > BODY_LIMIT)
            {
                return error_response(413, "入力が長すぎます。");
            }
            let mut body = Vec::new();
            let limited = request
                .as_reader()
                .take((BODY_LIMIT + 1) as u64)
                .read_to_end(&mut body);
            if let Err(error) = limited {
                return error_response(400, error);
            }
            if body.len() > BODY_LIMIT {
                return error_response(413, "入力が長すぎます。");
            }
            let input = match serde_json::from_slice::<Input>(&body) {
                Ok(input) => input,
                Err(error) => return error_response(400, error),
            };
            match calculate(input, config) {
                Ok(result) => (200, "application/json; charset=utf-8", result.to_string()),
                Err(error) => {
                    error_response(if error.exit >= 5 { 500 } else { 422 }, error.message)
                }
            }
        }
        _ => error_response(404, "ページが見つかりません。"),
    }
}

fn one_host(request: &Request, host: &str) -> bool {
    let mut hosts = values(request, "Host");
    hosts.next() == Some(host) && hosts.next().is_none()
}

fn calculate(input: Input, config: &Config) -> Result<Value> {
    let expression = input.expression.trim();
    if expression.is_empty() || expression.len() > EXPRESSION_LIMIT {
        return Err(Error::new(
            2,
            "DSN 数式を1文字以上、8192バイト以内で入力してください。",
        ));
    }
    let mut envelope = envelope("workbench", &run_id());
    let command = match input.mode {
        Mode::Solve => Some(Command::Solve {
            problem: expression.into(),
            input_notation: SolveNotation::Dsn,
            check_solutions: None,
            within: None,
        }),
        Mode::Algebra => Some(Command::Algebra {
            expression: expression.into(),
            emit_ir: false,
        }),
        Mode::Exact => None,
    };
    let result = if let Some(command) = command {
        let cli = Cli {
            command,
            format: None,
            output: None,
            config: None,
            quiet: false,
            verbose: false,
        };
        commands::execute(&cli, config, Format::Html, &mut envelope)
    } else {
        commands::compute_dsn(expression, false, &mut envelope)
    };
    let result_data = &envelope["result"];
    result.map_err(|mut error| {
        if let Some(diagnostic) = result_data["diagnostic"].as_str() {
            error.message = diagnostic.into();
        }
        error
    })?;
    let notation = result_data["dsn_notation"]
        .as_str()
        .ok_or_else(|| Error::new(9, "計算結果に表示用の数式がありません。"))?;
    let mut rows: Vec<_> = notation
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let answer = rows
        .pop()
        .ok_or_else(|| Error::new(9, "計算結果が空です。"))?;
    let mut graph_html = None;
    let mut normalized = Vec::new();
    if !matches!(input.mode, Mode::Exact) {
        match graph::preview(result_data) {
            Ok((html, labels)) => {
                graph_html = Some(html);
                if result_data.get("answer").is_some()
                    && !matches!(
                        result_data["answer"]["kind"].as_str(),
                        Some("SCIENTIFIC_DERIVATIVE" | "SCIENTIFIC_INTEGRAL")
                    )
                {
                    normalized = labels;
                }
            }
            Err(error) if error.exit == 4 => {}
            Err(error) => return Err(error),
        }
    }
    let status = if let Some(matches) = result_data["relation_holds"].as_bool() {
        if matches {
            "入力した関係は成立"
        } else {
            "入力した関係は不成立"
        }
    } else {
        match (
            result_data["verification"]["status"].as_str(),
            result_data["result"]["status"].as_str(),
        ) {
            (Some("VERIFIED"), _) | (_, Some("COMPLETE")) => "検算済み",
            (Some("APPROXIMATE"), _) => "近似値",
            (Some("EXACT"), _) if result_data["answer"]["kind"] == "SCIENTIFIC_INTEGRAL" => {
                "厳密な積分結果"
            }
            (Some("EXACT"), _) => "厳密な導関数",
            (Some("SYMBOLIC"), _) => "関数式",
            (Some("UNKNOWN"), _) => "等式の厳密判定なし",
            (_, Some("PARTIAL")) => "一部の解を検算済み",
            _ => "解の判定は未確定",
        }
    };
    Ok(
        json!({"answer":answer,"steps":rows,"normalized":normalized,"status":status,"graph":graph_html}),
    )
}
