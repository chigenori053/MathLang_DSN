use crate::{Error, Format, Result};

pub fn render(format: Format, notation: &str) -> Result<String> {
    let mut rows = notation.lines().filter(|line| !line.trim().is_empty());
    let first = rows
        .next()
        .ok_or_else(|| Error::new(9, "empty math output"))?;
    let tex = if let Some(second) = rows.next() {
        let lines = [first, second].into_iter().chain(rows).collect::<Vec<_>>();
        format!(
            "\\begin{{gathered}}\n{}\n\\end{{gathered}}",
            lines.join(" \\\\\n")
        )
    } else {
        first.to_owned()
    };
    match format {
        Format::Latex => Ok(format!("{tex}\n")),
        Format::Markdown => Ok(format!("$$\n{tex}\n$$\n")),
        Format::Html => Ok(include_str!("math_export.html").replace("{{math}}", &html_text(&tex))),
        _ => Err(Error::new(9, "expected a math export format")),
    }
}

fn html_text(tex: &str) -> String {
    let mut output = String::new();
    for ch in tex.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            _ => output.push(ch),
        }
    }
    output
}
