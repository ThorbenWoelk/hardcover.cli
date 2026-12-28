//! Runs every `hc` subcommand against a mock server and validates each request it
//! sends (the query and its variables) against the published Hardcover schema in
//! `data/schema/schema.graphql`.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use apollo_compiler::request::coerce_variable_values;
use apollo_compiler::response::JsonMap;
use apollo_compiler::validation::Valid;
use apollo_compiler::{ExecutableDocument, Schema};
use assert_cmd::Command;
use mockito::Server;
use serde_json::{Value, json};

/// Book ID that the mock server reports as missing from the user's library.
const NOT_IN_LIBRARY: i64 = 404;

/// One invocation per line. Every subcommand and every long flag must appear here;
/// `every_subcommand_and_flag_is_covered` fails otherwise.
const INVOCATIONS: &str = r#"
me
search dune --query-type Author --limit 5 --page 2
search dune --isbn 9780441172719
search dune --isbn 0441172717
book 1
book dune
book-create Title --pages 300 --date 2026-01-01
editions 1
isbn 9780441172719
author 1
series 1
user someone
character 1
character harry-potter
tags --category 1 --limit 5 --offset 5
tags
notifications --limit 5 --offset 5
prompts --limit 5 --offset 5
follow 1 --entity-type Book
unfollow 1 --entity-type Book
tag 1 Fantasy Epic --entity-type Book
formats
platforms
publishers --limit 5 --offset 5
my-books --status read --limit 5 --offset 5
my-books --all
set-status 1 read --rating 4.5 --notes n --date-added 2026-01-01 --edition-id 2 --privacy 1 --review r --recommended-for Bob
set-status 404 read --rating 4.5 --notes n --date-added 2026-01-01 --edition-id 2 --privacy 1 --review r --recommended-for Bob
rate 1 4.5
update 1 --status read --rating 5 --notes n --date-added 2026-01-01 --last-read 2026-01-02 --started 2026-01-01 --edition-id 2 --privacy 1 --recommended-by Al --recommended-for Bob --review r --spoilers true
remove-book 1
reads 1
read-add 1 --started 2026-01-01 --finished 2026-01-02 --edition-id 2 --progress 0.5 --pages 150
read-update 1 --started 2026-01-01 --finished 2026-01-02 --edition-id 2 --progress 0.5 --pages 150
read-delete 1
journals --book-id 1 --limit 5
journals
journal-add 1 note --entry e --date 2026-01-01 --edition-id 2 --privacy 1
journal-update 1 --event note --entry e --date 2026-01-01 --edition-id 2 --privacy 1
journal-delete 1
lists
list 1
list-create Name --description d --ranked true --privacy 1
list-update 1 --name n --description d --ranked true --privacy 1
list-add 1 1 --position 1 --edition-id 2
list-remove 1
list-delete 1
list-follow 1
list-unfollow 1
following
like 1 --likeable-type Activity
unlike 1 --likeable-type Activity
profile-update --name n --bio b --location l --username u --link https://example.com
goals
trending --limit 5 --offset 5 --days 7
feed --limit 5 --offset 5
"#;

fn invocations() -> Vec<Vec<&'static str>> {
    INVOCATIONS
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.split_whitespace().collect())
        .collect()
}

fn load_schema() -> Valid<Schema> {
    Schema::parse_and_validate(
        include_str!("../data/schema/schema.graphql"),
        "schema.graphql",
    )
    .unwrap_or_else(|e| panic!("schema.graphql is not valid: {}", e.errors))
}

fn validate(schema: &Valid<Schema>, request: &Value) -> Result<(), String> {
    let query = request["query"].as_str().expect("request has a query");
    let doc = ExecutableDocument::parse_and_validate(schema, query, "query.graphql")
        .map_err(|e| e.errors.to_string())?;
    let operation = doc.operations.get(None).map_err(|e| format!("{e:?}"))?;
    let variables: JsonMap = match request.get("variables") {
        Some(vars) => serde_json::from_value(vars.clone()).map_err(|e| e.to_string())?,
        None => JsonMap::new(),
    };
    coerce_variable_values(schema, operation, &variables)
        .map(|_| ())
        .map_err(|e| format!("invalid variables {}: {e:?}", request["variables"]))
}

/// Just enough data for commands that need a first response to send a second request.
fn mock_response(request: &Value) -> Value {
    let user_books = if request["variables"]["book_id"] == NOT_IN_LIBRARY {
        json!([])
    } else {
        json!([{ "id": 7, "user_book_reads": [] }])
    };
    let ok = json!({ "id": 1, "success": true });
    let mut data = json!({
        "me": [{ "id": 1, "username": "tester", "user_books": user_books }],
        "books_trending": { "ids": [1, 2] },
    });
    for field in request["query"]
        .as_str()
        .unwrap()
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| {
            ["insert_", "update_", "delete_", "upsert_"]
                .iter()
                .any(|p| w.starts_with(p))
        })
    {
        data[field] = ok.clone();
    }
    json!({ "data": data })
}

fn hc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hc"))
}

#[test]
fn every_request_matches_the_schema() {
    let schema = load_schema();
    let requests: Arc<Mutex<Vec<Value>>> = Arc::default();
    let recorder = Arc::clone(&requests);
    let mut server = Server::new();
    server
        .mock("POST", "/")
        .with_body_from_request(move |req| {
            let request: Value = serde_json::from_slice(req.body().unwrap()).unwrap();
            let response = mock_response(&request).to_string();
            recorder.lock().unwrap().push(request);
            response.into()
        })
        .expect_at_least(1)
        .create();

    let mut failures = Vec::new();
    for args in invocations() {
        let output = hc()
            .args(&args)
            .env("HARDCOVER_API_URL", server.url())
            .env("HARDCOVER_API_KEY", "Bearer test-token")
            .output()
            .unwrap();
        let command = args.join(" ");
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            failures.push(format!("`hc {command}` failed: {stderr}"));
        }
        let sent = std::mem::take(&mut *requests.lock().unwrap());
        if sent.is_empty() {
            failures.push(format!("`hc {command}` sent no request"));
        }
        for request in sent {
            if let Err(e) = validate(&schema, &request) {
                failures.push(format!("`hc {command}` does not match the schema:\n{e}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problem(s):\n\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_subcommand_and_flag_is_covered() {
    let help = |args: &[&str]| {
        let output = hc().args(args).arg("--help").output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let top = help(&[]);
    let subcommands: Vec<&str> = top
        .split("Commands:\n")
        .nth(1)
        .unwrap()
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        // These never call the API.
        .filter(|name| !["login", "logout", "help"].contains(name))
        .collect();
    assert!(subcommands.len() > 40, "could not parse `hc --help`");

    let invocations = invocations();
    let mut missing = Vec::new();
    for name in subcommands {
        let used: BTreeSet<&str> = invocations
            .iter()
            .filter(|args| args[0] == name)
            .flatten()
            .copied()
            .collect();
        if used.is_empty() {
            missing.push(name.to_string());
            continue;
        }
        for line in help(&[name]).lines() {
            let flag = line
                .split_whitespace()
                .take(2)
                .find(|word| word.starts_with("--"));
            if let Some(flag) = flag
                && flag != "--help"
                && !used.contains(flag)
            {
                missing.push(format!("{name} {flag}"));
            }
        }
    }
    assert!(missing.is_empty(), "add to INVOCATIONS: {missing:?}");
}

#[test]
fn validation_rejects_unknown_fields_and_variables() {
    let schema = load_schema();
    let bad_field = json!({ "query": "{ me { id not_a_field } }" });
    assert!(validate(&schema, &bad_field).is_err());

    let query = "mutation ($id: Int!, $object: UserBookUpdateInput!) {
        update_user_book(id: $id, object: $object) { id }
    }";
    let request =
        |object: Value| json!({ "query": query, "variables": { "id": 1, "object": object } });
    assert_eq!(
        validate(&schema, &request(json!({ "rating": 4.5 }))),
        Ok(())
    );
    assert!(validate(&schema, &request(json!({ "owned": true }))).is_err());
}
