//! ProblemIntent Foundation layer. The MIRP state schema is unchanged.

pub mod parser;
pub mod runtime;
pub mod schema;

pub use parser::{parse_problem, ParseOutcome};
pub fn parse_dsn_expression(text: &str) -> Result<crate::intent::AlgebraExpression, String> {
    parser::parse_expression(text, true)
}
pub use runtime::*;
pub use schema::*;
