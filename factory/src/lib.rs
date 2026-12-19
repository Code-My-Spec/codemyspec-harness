//! CodeMySpec's line: `line.json`, read as the factory's config.

/// The line as the harness is given it.
pub fn line() -> factory::Config {
    serde_json::from_str(include_str!("../line.json")).expect("line.json is a factory config")
}

pub mod copy;
pub mod parts;
pub mod report;

/// The server's tools each role may use, by the role's name. A role not named has none of them.
pub fn role_tools(role: &str) -> Vec<String> {
    let roles: serde_json::Value = serde_json::from_str(include_str!("../roles.json")).expect("roles.json is JSON");
    roles[role].as_array().into_iter().flatten().filter_map(|tool| tool.as_str().map(str::to_string)).collect()
}
