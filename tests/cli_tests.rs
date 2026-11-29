use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

fn woltctl_cmd(tmp: &TempDir) -> Command {
    let cfg_path = tmp.path().join("config.toml");
    let data_dir = tmp.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();

    let mut cmd = Command::cargo_bin("woltctl").unwrap();
    cmd.env("WOLTCTL_CONFIG", &cfg_path)
        .env("WOLTCTL_DATA_DIR", &data_dir);
    cmd
}

#[test]
fn help_includes_unofficial_disclaimer() {
    let tmp = TempDir::new().unwrap();
    woltctl_cmd(&tmp)
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("unofficial"))
        .stdout(predicate::str::contains("NOT affiliated"));
}

#[test]
fn mock_cli_end_to_end_flow_and_cancel_by_default() {
    let tmp = TempDir::new().unwrap();

    woltctl_cmd(&tmp)
        .args(["--mock", "auth", "login", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"authenticated\": true"));

    woltctl_cmd(&tmp)
        .args([
            "--mock",
            "location",
            "add",
            "--label",
            "Home",
            "--city",
            "Helsinki",
            "--street",
            "Market Sq",
            "--building",
            "10",
            "--lat",
            "60.1699",
            "--lon",
            "24.9384",
            "--select",
            "--json",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"is_selected\": true"));

    woltctl_cmd(&tmp)
        .args(["--mock", "restaurants", "list", "--open", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("mock-smash-burgers"));

    woltctl_cmd(&tmp)
        .args(["--mock", "search", "margherita", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Pizza Margherita"));

    woltctl_cmd(&tmp)
        .args([
            "--mock",
            "cart",
            "add",
            "mock-smash-burgers",
            "item-fries",
            "--count",
            "2",
            "--json",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"subtotal_minor\": 800"));

    woltctl_cmd(&tmp)
        .args(["--mock", "checkout", "preview", "--tip", "1.50", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"tip_minor\": 150"));

    // Pressing Enter (empty input / default No) MUST cancel checkout with code 130
    woltctl_cmd(&tmp)
        .args(["--mock", "checkout", "confirm", "--tip", "1.50"])
        .write_stdin("\n")
        .assert()
        .code(130);

    // Explicit "y" confirms in --mock mode
    woltctl_cmd(&tmp)
        .args([
            "--mock",
            "--json",
            "checkout",
            "confirm",
            "--tip",
            "1.50",
            "--idempotency-key",
            "cli-mock-order-1",
        ])
        .write_stdin("y\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"submitted_via_api\": true"));

    woltctl_cmd(&tmp)
        .args(["--mock", "orders", "history", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("mock-purchase-001"));

    woltctl_cmd(&tmp)
        .args(["--mock", "reorder", "last", "--replace", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Crispy Fries"));

    woltctl_cmd(&tmp)
        .args([
            "--mock",
            "reorder",
            "mock-purchase-001",
            "--replace",
            "--json",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Double Smash Burger"));

    woltctl_cmd(&tmp)
        .args(["--mock", "promotions", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("20% off Smash Combos"));
}
