//! Run each warmup and recorded iteration as a separate locked Cargo invocation.
#![forbid(unsafe_code)]

use std::process::Command;

#[cfg(not(test))]
fn main() {
    use std::env;
    let value = |name| env::var(name).unwrap_or_default();
    if let Err(message) = run(
        &value("SELECTED_COUNT"),
        &value("SELECTED_TOPOLOGY"),
        &value("RECORDED_REPETITIONS"),
        |cmd| cmd.status().map(|s| s.success()),
    ) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn select(
    value: &str,
    choices: &'static [&'static str],
) -> Result<&'static [&'static str], String> {
    if value == "all" {
        return Ok(choices);
    }
    let index = choices
        .iter()
        .position(|&v| v == value)
        .ok_or_else(|| format!("Invalid planning benchmark selection: {value}"))?;
    Ok(&choices[index..=index])
}

fn run(
    count: &str,
    topology: &str,
    repetitions: &str,
    mut invoke: impl FnMut(&mut Command) -> std::io::Result<bool>,
) -> Result<(), String> {
    let counts = select(count, &["100", "1000", "10000"])?;
    let topologies = select(topology, &["same-parent", "unique-parent", "deep-parent"])?;
    let repetitions = match repetitions {
        "1" => 1,
        "3" => 3,
        _ => return Err("Expected one or three recorded repetitions".to_owned()),
    };
    for count in counts {
        for topology in topologies {
            for iteration in 0..=repetitions {
                let mut cmd = Command::new("cargo");
                cmd.args([
                    "test",
                    "--package",
                    "darknamer-app",
                    "--test",
                    "rename_windows_backend",
                    "benchmark_durable_production_path",
                    "--locked",
                    "--release",
                    "--",
                    "--ignored",
                    "--exact",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env("DARKRENAMER_BENCH_COUNT", count)
                .env("DARKRENAMER_BENCH_TOPOLOGY", topology)
                .env("DARKRENAMER_BENCH_ITERATION", iteration.to_string());
                let failure = || {
                    format!(
                        "Planning benchmark failed: count={count} topology={topology} iteration={iteration}"
                    )
                };
                if !invoke(&mut cmd).map_err(|error| format!("{}: {error}", failure()))? {
                    return Err(failure());
                }
            }
        }
    }
    Ok(())
}

#[test]
fn exact_cargo_contract_and_order() -> Result<(), String> {
    let mut seen = Vec::new();
    run("all", "all", "3", |cmd| {
        assert_eq!(cmd.get_program(), "cargo");
        let expected = "test --package darknamer-app --test rename_windows_backend benchmark_durable_production_path --locked --release -- --ignored --exact --nocapture --test-threads=1";
        assert!(cmd.get_args().eq(expected.split_ascii_whitespace()));
        let fields: std::collections::BTreeMap<_, _> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?)))
            .collect();
        assert_eq!(fields.len(), 3);
        seen.push(format!(
            "{}/{}/{}",
            fields["DARKRENAMER_BENCH_COUNT"],
            fields["DARKRENAMER_BENCH_TOPOLOGY"],
            fields["DARKRENAMER_BENCH_ITERATION"]
        ));
        Ok(true)
    })?;
    assert_eq!(seen.len(), 36);
    for (i, row) in seen.iter().enumerate() {
        let count = [100, 1000, 10000][i / 12];
        let topology = ["same-parent", "unique-parent", "deep-parent"][i / 4 % 3];
        assert_eq!(row, &format!("{count}/{topology}/{}", i % 4));
    }
    Ok(())
}

#[test]
fn stop_on_first_failure() {
    let mut calls = 0;
    let result = run("1000", "deep-parent", "1", |_| {
        calls += 1;
        Ok(false)
    });
    assert_eq!(calls, 1);
    assert_eq!(
        result.err().as_deref(),
        Some("Planning benchmark failed: count=1000 topology=deep-parent iteration=0")
    );
    for args in [
        ("0", "all", "3"),
        ("100", "unknown", "1"),
        ("all", "all", "2"),
    ] {
        assert!(
            run(args.0, args.1, args.2, |_| {
                calls += 1;
                Ok(true)
            })
            .is_err()
        );
    }
    assert_eq!(calls, 1);
}
