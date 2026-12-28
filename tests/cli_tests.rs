//! Runs the real `hc` binary and checks what it prints.

use assert_cmd::Command;
use predicates::str::contains;
use serde_json::json;

fn hc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hc"))
}

#[test]
fn version_flag_prints_the_package_version() {
    hc().arg("--version")
        .assert()
        .success()
        .stdout(format!("hc {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn lists_shows_who_can_see_each_list() {
    // The API answers `public: true` even for private lists.
    let list = |id: i64, name: &str, privacy: i64| {
        json!({
            "id": id, "name": name, "books_count": 1,
            "public": true, "privacy_setting_id": privacy
        })
    };
    let mut server = mockito::Server::new();
    server
        .mock("POST", "/")
        .with_body(
            json!({ "data": { "me": [{ "lists": [
                list(1, "Open", 1), list(2, "Friends", 2), list(3, "Secret", 3)
            ] }] } })
            .to_string(),
        )
        .create();

    hc().arg("lists")
        .env("HARDCOVER_API_KEY", "test")
        .env("HARDCOVER_API_URL", server.url())
        .assert()
        .success()
        .stdout(contains("Open - 1 books (public)"))
        .stdout(contains("Friends - 1 books (followers only)"))
        .stdout(contains("Secret - 1 books (private)"));
}
