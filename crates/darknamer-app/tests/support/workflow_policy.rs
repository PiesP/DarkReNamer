use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Deserialize)]
struct Workflow {
    #[serde(rename = "on")]
    triggers: BTreeMap<String, Option<Dispatch>>,
    #[serde(default)]
    permissions: BTreeMap<String, String>,
    #[serde(default)]
    env: BTreeMap<String, Scalar>,
    concurrency: Option<Concurrency>,
    jobs: BTreeMap<String, Job>,
}

#[derive(Deserialize)]
struct Dispatch {
    #[serde(default)]
    inputs: BTreeMap<String, Input>,
}

#[derive(Deserialize)]
struct Input {
    required: Option<bool>,
    #[serde(rename = "type")]
    kind: Option<String>,
    default: Option<Scalar>,
    #[serde(default)]
    options: Vec<Scalar>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Scalar {
    String(String),
    Bool(bool),
    Integer(i64),
}

impl Scalar {
    fn text(&self) -> String {
        match self {
            Self::String(value) => value.clone(),
            Self::Bool(value) => value.to_string(),
            Self::Integer(value) => value.to_string(),
        }
    }
}

#[derive(Deserialize)]
struct Concurrency {
    #[serde(rename = "cancel-in-progress")]
    cancel_in_progress: bool,
}

#[derive(Deserialize)]
struct Job {
    name: Option<String>,
    #[serde(rename = "if")]
    condition: Option<String>,
    #[serde(rename = "runs-on")]
    runs_on: String,
    #[serde(default)]
    permissions: BTreeMap<String, String>,
    #[serde(default)]
    env: BTreeMap<String, Scalar>,
    environment: Option<Environment>,
    strategy: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    needs: Vec<String>,
    #[serde(default)]
    outputs: BTreeMap<String, String>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Environment {
    name: String,
}

#[derive(Deserialize)]
struct Step {
    name: Option<String>,
    id: Option<String>,
    #[serde(rename = "if")]
    condition: Option<Scalar>,
    #[serde(rename = "continue-on-error")]
    continue_on_error: Option<Scalar>,
    uses: Option<String>,
    shell: Option<String>,
    run: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, Scalar>,
    #[serde(default)]
    with: BTreeMap<String, Scalar>,
}

struct Experiment<'a> {
    path: &'a str,
    source: &'a str,
    job: &'a str,
    retains_artifact: bool,
    required: &'a [&'a str],
    forbidden: &'a [&'a str],
}

fn parse(path: &str, source: &str) -> Result<Workflow, String> {
    yaml_serde::from_str(source).map_err(|error| format!("{path} is not valid YAML: {error}"))
}

fn require(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn permissions(
    path: &str,
    actual: &BTreeMap<String, String>,
    expected: &[(&str, &str)],
) -> Result<(), String> {
    let expected = expected
        .iter()
        .map(|(name, access)| ((*name).to_owned(), (*access).to_owned()))
        .collect::<BTreeMap<_, _>>();
    require(
        actual == &expected,
        format!("{path} permissions must be {expected:?}, found {actual:?}"),
    )
}

fn manual_only(path: &str, workflow: &Workflow) -> Result<(), String> {
    require(
        workflow.triggers.len() == 1 && workflow.triggers.contains_key("workflow_dispatch"),
        format!("{path} must only support workflow_dispatch"),
    )
}

fn dispatch_inputs<'a>(
    path: &str,
    workflow: &'a Workflow,
) -> Result<&'a BTreeMap<String, Input>, String> {
    workflow
        .triggers
        .get("workflow_dispatch")
        .and_then(Option::as_ref)
        .map(|dispatch| &dispatch.inputs)
        .ok_or_else(|| format!("{path} must declare workflow_dispatch inputs"))
}

fn only_job<'a>(path: &str, workflow: &'a Workflow, name: &str) -> Result<&'a Job, String> {
    require(
        workflow.jobs.len() == 1,
        format!("{path} must contain exactly one job"),
    )?;
    workflow
        .jobs
        .get(name)
        .ok_or_else(|| format!("{path} must contain the {name} job"))
}

fn action_name(uses: &str) -> &str {
    uses.split_once('@').map_or(uses, |(name, _)| name)
}

fn action_is_immutable(uses: &str) -> bool {
    uses.split_once('@').is_some_and(|(_, revision)| {
        revision.len() == 40
            && revision
                .bytes()
                .all(|value| value.is_ascii_digit() || (b'a'..=b'f').contains(&value))
    })
}

fn action_policy(path: &str, job: &Job, allowed: &[&str]) -> Result<(), String> {
    for uses in job.steps.iter().filter_map(|step| step.uses.as_deref()) {
        require(
            allowed.contains(&action_name(uses)) && action_is_immutable(uses),
            format!("{path} action must be allowlisted and pinned to a lowercase commit: {uses}"),
        )?;
    }
    Ok(())
}

fn scalar_is_explicit_boolean(value: &Scalar, expected: bool) -> bool {
    match value {
        Scalar::Bool(value) => *value == expected,
        Scalar::String(value) => {
            let expected = if expected { "true" } else { "false" };
            let value = value.trim();
            value == expected
                || value
                    .strip_prefix("${{")
                    .and_then(|value| value.strip_suffix("}}"))
                    .is_some_and(|value| value.trim() == expected)
        }
        Scalar::Integer(_) => false,
    }
}

fn steps_are_mandatory(path: &str, job: &Job) -> Result<(), String> {
    require(
        job.steps.iter().all(|step| {
            step.condition
                .as_ref()
                .is_none_or(|value| scalar_is_explicit_boolean(value, true))
                && step
                    .continue_on_error
                    .as_ref()
                    .is_none_or(|value| scalar_is_explicit_boolean(value, false))
        }),
        format!("{path} policy steps must execute and propagate failures"),
    )
}

fn named_step<'a>(path: &str, job: &'a Job, name: &str) -> Result<&'a Step, String> {
    let matches = job
        .steps
        .iter()
        .filter(|step| step.name.as_deref() == Some(name))
        .collect::<Vec<_>>();
    require(
        matches.len() == 1,
        format!("{path} must have exactly one {name} step"),
    )?;
    Ok(matches[0])
}

fn step_condition(path: &str, step: &Step, expected: Option<&str>) -> Result<(), String> {
    require(
        step.condition.as_ref().map(Scalar::text).as_deref() == expected
            && step.continue_on_error.is_none(),
        format!(
            "{path} {} must keep its condition and propagate failures",
            step.name.as_deref().unwrap_or("unnamed step")
        ),
    )
}

pub(super) fn validate_ci_docs_routing_source(source: &str) -> Result<(), String> {
    const PATH: &str = ".github/workflows/ci.yaml";
    // Extra commands inside this step can execute proposed code before the
    // trusted decision, even when all expected policy fragments remain present.
    const CLASSIFIER_BOOTSTRAP: &str = r#"set -euo pipefail
docs_only=false
base=''
if [[ "$EVENT_NAME" == pull_request || "$EVENT_NAME" == merge_group ]]; then
  if git fetch --no-tags origin +refs/heads/master:refs/remotes/origin/master; then
    base="$(git rev-parse --verify 'refs/remotes/origin/master^{commit}')"
  fi
elif [[ "$EVENT_NAME" == push ]]; then
  base="$EVENT_BEFORE"
fi
head="$(git rev-parse HEAD)"
if [[ "$base" =~ ^[0-9a-f]{40}$ && "$head" == "$EVENT_SHA" ]] &&
   git merge-base --is-ancestor "$base" "$head"; then
  work="$(mktemp -d "$RUNNER_TEMP/darkrenamer-docs.XXXXXXXX")"
  trap 'rm -rf -- "$work"' EXIT
  if git show "$base:scripts/classify_ci_docs.rs" > "$work/policy.rs" &&
     (cd "$work" &&
      rustup run --install "$POLICY_RUST" rustc --version > version &&
      grep -Eq "^rustc ${POLICY_RUST//./[.]} [(]" version &&
      rustup run "$POLICY_RUST" rustc --edition=2024 policy.rs -o classify) &&
     "$work/classify" "$base" "$head" > "$work/decision" &&
     cmp -s "$work/decision" <(printf true); then
    docs_only=true
  fi
fi
printf 'docs_only=%s\n' "$docs_only" >> "$GITHUB_OUTPUT""#;
    const LINT_PREPARER: &str = r#"$helper = Join-Path $env:RUNNER_TEMP 'prepare-tooling-linter.py'
$revision = 'b721aff63e4cc1fe3f372a6e1d54f66ccd41f6d3'
Write-Host "Linter preparer revision: $revision"
git fetch --no-tags --depth=1 origin $revision
if ($LASTEXITCODE -ne 0) { throw 'Could not fetch the protected linter source.' }
git show "${revision}:scripts/prepare-tooling-linter.py" > $helper
if ($LASTEXITCODE -ne 0) { throw 'The protected linter preparer is missing.' }
"DARKRENAMER_LINT_PREPARER=$helper" >> $env:GITHUB_ENV"#;
    const TOOLING_SCOPE: &str =
        "${{ github.event_name == 'workflow_dispatch' && 'All' || 'Current' }}";
    const FULL: &str = "${{ !cancelled() && steps.checkout.outcome == 'success' && (needs.classify.result != 'success' || needs.classify.outputs.docs_only != 'true') }}";
    const FULL_AFTER_INVENTORY: &str = "${{ !cancelled() && steps.inventory.outcome == 'success' && (needs.classify.result != 'success' || needs.classify.outputs.docs_only != 'true') }}";
    const DOCS: &str = "${{ !cancelled() && steps.checkout.outcome == 'success' && needs.classify.result == 'success' && needs.classify.outputs.docs_only == 'true' }}";
    const DOCS_AFTER_INVENTORY: &str = "${{ !cancelled() && steps.inventory.outcome == 'success' && needs.classify.result == 'success' && needs.classify.outputs.docs_only == 'true' }}";
    let workflow = parse(PATH, source)?;
    require(
        workflow
            .triggers
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            == ["merge_group", "pull_request", "push", "workflow_dispatch"],
        format!("{PATH} must retain push, PR, merge queue, and manual triggers"),
    )?;
    permissions(PATH, &workflow.permissions, &[("contents", "read")])?;
    require(
        workflow.env.len() == 1
            && workflow
                .env
                .get("TOOLING_TEST_SCOPE")
                .map(Scalar::text)
                .as_deref()
                == Some(TOOLING_SCOPE),
        format!("{PATH} must select All for manual tooling runs and Current otherwise"),
    )?;
    require(
        workflow
            .concurrency
            .as_ref()
            .is_some_and(|concurrency| concurrency.cancel_in_progress)
            && workflow.jobs.keys().map(String::as_str).collect::<Vec<_>>()
                == ["classify", "quality", "security", "unit", "windows"],
        format!("{PATH} must retain concurrency and exactly four required gates"),
    )?;
    let classifier = workflow.jobs.get("classify").ok_or("missing classifier")?;
    require(
        classifier.runs_on == "ubuntu-24.04"
            && classifier.needs.is_empty()
            && classifier.condition.is_none()
            && classifier.outputs.get("docs_only").map(String::as_str)
                == Some("${{ steps.classify.outputs.docs_only }}")
            && classifier.steps.len() == 2
            && classifier
                .steps
                .iter()
                .filter_map(|step| step.name.as_deref())
                .collect::<Vec<_>>()
                == [
                    "Checkout source and history",
                    "Classify with protected policy",
                ]
            && classifier.env.is_empty(),
        format!("{PATH} classifier must run independently and emit one decision"),
    )?;
    action_policy(PATH, classifier, &["actions/checkout"])?;
    checkout_is_read_only(PATH, classifier)?;
    let classifier_checkout = named_step(PATH, classifier, "Checkout source and history")?;
    require(
        with_is(classifier_checkout, "fetch-depth", "0")
            && classifier_checkout.run.is_none()
            && classifier_checkout.env.is_empty(),
        format!("{PATH} classifier must fetch complete history"),
    )?;
    step_condition(PATH, classifier_checkout, None)?;
    let classifier_script = named_step(PATH, classifier, "Classify with protected policy")?;
    step_condition(PATH, classifier_script, None)?;
    require(
        classifier_script.id.as_deref() == Some("classify")
            && classifier_script.shell.as_deref() == Some("bash")
            && classifier_script.env.len() == 4
            && [
                ("EVENT_NAME", "${{ github.event_name }}"),
                ("EVENT_SHA", "${{ github.sha }}"),
                ("EVENT_BEFORE", "${{ github.event.before }}"),
            ]
            .iter()
            .all(|(name, expected)| {
                classifier_script
                    .env
                    .get(*name)
                    .map(Scalar::text)
                    .as_deref()
                    == Some(*expected)
            })
            && classifier_script
                .env
                .get("POLICY_RUST")
                .map(Scalar::text)
                .as_deref()
                == include_str!("../../../../rust-toolchain.toml")
                    .lines()
                    .find_map(|line| line.strip_prefix("channel = \"")?.strip_suffix('"'))
            && classifier_script.run.as_deref().map(str::trim) == Some(CLASSIFIER_BOOTSTRAP),
        format!("{PATH} must classify complete trees with protected policy"),
    )?;

    let security = workflow
        .jobs
        .get("security")
        .ok_or("missing security job")?;
    require(
        security.name.as_deref() == Some("pr-gate/security")
            && security.needs.is_empty()
            && security.condition.is_none(),
        format!("{PATH} security must run independently"),
    )?;

    for (job_name, gate_name, step_names, docs_name, expected_count) in [
        (
            "quality",
            "pr-gate/quality",
            &[
                "Install pinned Rust toolchain",
                "Test tooling",
                "Check formatting and lints",
            ][..],
            "Rust and tooling verification not required for this change",
            9,
        ),
        (
            "unit",
            "pr-gate/unit",
            &["Install pinned Rust toolchain", "Run workspace tests"][..],
            "Workspace tests not required for this change",
            4,
        ),
        (
            "windows",
            "pr-gate/windows",
            &[
                "Report the Windows JavaScript Action runtime",
                "Install pinned Rust toolchain",
                "Test tooling",
                "Validate Windows tests and lints",
                "Test optimized workspace artifacts",
                "Build the compatibility executable",
            ][..],
            "Windows verification not required for this change",
            11,
        ),
    ] {
        let job = workflow.jobs.get(job_name).ok_or("missing required gate")?;
        require(
            job.name.as_deref() == Some(gate_name)
                && job.needs == ["classify"]
                && job.condition.as_deref() == Some("${{ !cancelled() }}")
                && job.steps.len() == expected_count,
            format!("{PATH} {gate_name} must run after classification failure or success"),
        )?;
        if job_name == "windows" {
            const REPORT: &str = "PiesP/browser-core/.github/actions/report-runner-node";
            let actions = ["actions/checkout", REPORT, "actions/setup-python"];
            let report = named_step(PATH, job, "Report the Windows JavaScript Action runtime")?;
            require(
                action_sequence(job) == actions
                    && report.uses.as_deref().map(action_name) == Some(REPORT),
                format!("{PATH} must report the Windows Action interpreter"),
            )?;
            action_policy(PATH, job, &actions)?;
        } else {
            action_policy(PATH, job, &["actions/checkout", "actions/setup-python"])?;
        }
        checkout_is_read_only(PATH, job)?;
        let checkout = named_step(PATH, job, "Checkout source")?;
        require(
            checkout.id.as_deref() == Some("checkout"),
            format!("{PATH} {gate_name} checkout must expose its outcome"),
        )?;
        step_condition(PATH, checkout, Some("${{ !cancelled() }}"))?;
        for name in step_names {
            let condition = if job_name == "quality" && *name != "Install pinned Rust toolchain" {
                FULL_AFTER_INVENTORY
            } else {
                FULL
            };
            let condition = if *name == "Test tooling" {
                if job_name == "quality" {
                    "${{ !cancelled() && steps.inventory.outcome == 'success' && steps.verify-python.outcome == 'success' && (needs.classify.result != 'success' || needs.classify.outputs.docs_only != 'true') }}"
                } else {
                    "${{ !cancelled() && steps.checkout.outcome == 'success' && steps.verify-python.outcome == 'success' && (needs.classify.result != 'success' || needs.classify.outputs.docs_only != 'true') }}"
                }
            } else {
                condition
            };
            step_condition(PATH, named_step(PATH, job, name)?, Some(condition))?;
        }
        let docs = named_step(PATH, job, docs_name)?;
        step_condition(
            PATH,
            docs,
            Some(if job_name == "quality" {
                DOCS_AFTER_INVENTORY
            } else {
                DOCS
            }),
        )?;
        require(
            docs.run
                .as_deref()
                .is_some_and(|run| run.contains("not required for this documentation change")),
            format!("{PATH} {gate_name} must explain its successful documentation no-op"),
        )?;
    }

    let quality = workflow.jobs.get("quality").ok_or("missing quality job")?;
    for (job, platform) in [
        (quality, "Ubuntu"),
        (
            workflow.jobs.get("windows").ok_or("missing Windows job")?,
            "Windows",
        ),
    ] {
        let preparer = named_step(PATH, job, "Read the reviewed linter preparer")?;
        step_condition(
            PATH,
            preparer,
            Some("${{ !cancelled() && steps.verify-python.outcome == 'success' }}"),
        )?;
        require(
            preparer.shell.as_deref() == Some("pwsh")
                && preparer.run.as_deref().map(str::trim) == Some(LINT_PREPARER)
                && preparer.env.is_empty()
                && job.steps.windows(2).any(|pair| {
                    pair[0].name == preparer.name && pair[1].name.as_deref() == Some("Test tooling")
                }),
            format!("{PATH} must stage the reviewed linter preparer before {platform} tooling"),
        )?;
        let tooling = named_step(PATH, job, "Test tooling")?;
        require(
            job.steps
                .iter()
                .take_while(|s| s.name != tooling.name)
                .any(|s| s.name.as_deref() == Some("Install pinned Rust toolchain")),
            format!("{PATH} must provision Rust before {platform} tooling"),
        )?;
        let command = format!(
            "./scripts/test-tooling.ps1 -Platform {platform} -Scope $env:TOOLING_TEST_SCOPE"
        );
        require(
            !job.env.contains_key("TOOLING_TEST_SCOPE")
                && !tooling.env.contains_key("TOOLING_TEST_SCOPE")
                && !tooling.env.contains_key("DARKRENAMER_LINT_PREPARER")
                && tooling.shell.as_deref() == Some("pwsh")
                && tooling.run.as_deref().map(str::trim) == Some(command.as_str()),
            format!("{PATH} must run {platform} tooling with the workflow-selected scope"),
        )?;
    }
    let inventory = named_step(PATH, quality, "Enforce the Rust-only source tree")?;
    require(
        inventory.id.as_deref() == Some("inventory"),
        format!("{PATH} must expose the document inventory result"),
    )?;
    step_condition(
        PATH,
        inventory,
        Some("${{ !cancelled() && steps.checkout.outcome == 'success' }}"),
    )?;
    require(
        inventory.run.as_deref().is_some_and(|run| {
            run.contains("git ls-files '*.md' '*.txt'")
                && run.contains("config/tracked-documents.txt")
                && run.contains("exit 1")
        }),
        format!("{PATH} must always enforce the document inventory"),
    )?;
    let unit = workflow.jobs.get("unit").ok_or("missing unit job")?;
    let windows = workflow.jobs.get("windows").ok_or("missing Windows job")?;
    script_contract(
        PATH,
        &script(quality),
        &[
            "./scripts/test-tooling.ps1 -Platform Ubuntu",
            "cargo fmt --all -- --check",
            "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings",
        ],
        &[],
    )?;
    script_contract(
        PATH,
        &script(unit),
        &["cargo test --workspace --all-targets --all-features --locked"],
        &[],
    )?;
    script_contract(
        PATH,
        &script(windows),
        &[
            "./scripts/test-tooling.ps1 -Platform Windows",
            "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings",
            "DARKRENAMER_REQUIRE_WINDOWS_BACKEND_CAPABILITIES = '1'",
            "cargo test --workspace --all-targets --all-features --locked -- --nocapture",
            "cargo test --release --workspace --all-targets --all-features --locked -- --nocapture",
            "cargo build --release --locked --package darknamer-app --bin DarkReNamer",
            "$env:DARKRENAMER_VERIFY_BUILT_BINARY = '1'",
            "./scripts/test-tooling.ps1 -Id measure-windows-binary",
        ],
        &[],
    )?;
    Ok(())
}

pub(super) fn validate_ci_docs_routing() -> Result<(), String> {
    validate_ci_docs_routing_source(include_str!("../../../../.github/workflows/ci.yaml"))
}

fn is_hosted_windows_runner(label: &str) -> bool {
    label == "windows-latest"
        || label
            .strip_prefix("windows-")
            .and_then(|year| year.parse::<u16>().ok())
            .is_some_and(|year| year >= 2022)
}

fn actions<'a>(job: &'a Job, name: &str) -> Vec<&'a Step> {
    job.steps
        .iter()
        .filter(|step| step.uses.as_deref().map(action_name) == Some(name))
        .collect()
}

fn action_sequence(job: &Job) -> Vec<&str> {
    job.steps
        .iter()
        .filter_map(|step| step.uses.as_deref())
        .map(action_name)
        .collect()
}

fn with_is(step: &Step, name: &str, expected: &str) -> bool {
    step.with.get(name).map(Scalar::text).as_deref() == Some(expected)
}

fn script(job: &Job) -> String {
    job.steps
        .iter()
        .filter_map(|step| step.run.as_deref())
        .map(|run| {
            run.replace("`\r\n", " ")
                .replace("`\n", " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn script_contract(
    path: &str,
    actual: &str,
    required: &[&str],
    forbidden: &[&str],
) -> Result<(), String> {
    for value in required {
        require(
            actual.contains(value),
            format!("{path} script contract is missing: {value}"),
        )?;
    }
    for value in forbidden {
        require(
            !actual.contains(value),
            format!("{path} script contract is forbidden: {value}"),
        )?;
    }
    Ok(())
}

fn checkout_is_read_only(path: &str, job: &Job) -> Result<(), String> {
    let checkouts = actions(job, "actions/checkout");
    require(
        checkouts.len() == 1
            && checkouts[0]
                .with
                .get("persist-credentials")
                .is_some_and(|value| matches!(value, Scalar::Bool(false))),
        format!("{path} must check out once without persisted credentials"),
    )
}

fn candidate_source_policy(path: &str, job: &Job) -> Result<(), String> {
    let checkout = actions(job, "actions/checkout");
    require(
        checkout.len() == 1 && with_is(checkout[0], "ref", "${{ github.sha }}"),
        format!("{path} candidate must check out the workflow event SHA"),
    )?;
    let checkout_index = job
        .steps
        .iter()
        .position(|step| step.uses.as_deref().map(action_name) == Some("actions/checkout"))
        .ok_or_else(|| format!("{path} candidate checkout is missing"))?;
    let source_indices = job
        .steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| (step.id.as_deref() == Some("source")).then_some(index))
        .collect::<Vec<_>>();
    let install_index = job
        .steps
        .iter()
        .position(|step| {
            step.run
                .as_deref()
                .is_some_and(|run| run.contains("install-verified-release-tools.ps1"))
        })
        .ok_or_else(|| format!("{path} candidate tool installation is missing"))?;
    require(
        source_indices.len() == 1
            && checkout_index < source_indices[0]
            && source_indices[0] < install_index,
        format!("{path} candidate must verify source before tool installation"),
    )?;
    let source_run = job.steps[source_indices[0]]
        .run
        .as_deref()
        .ok_or_else(|| format!("{path} candidate source verification is missing"))?;
    script_contract(
        path,
        source_run,
        &[
            "$eventSha = '${{ github.sha }}'",
            "$eventSha -cnotmatch '^[0-9a-f]{40}$'",
            "$sourceCommit = git rev-parse HEAD",
            "$sourceCommit -cnotmatch '^[0-9a-f]{40}$'",
            "$sourceCommit -cne $eventSha",
            "git ls-remote origin refs/heads/master",
            "$remoteMaster[0] -cnotmatch '^[0-9a-f]{40}\\trefs/heads/master$'",
            "($remoteMaster[0] -split \"`t\")[0] -cne $sourceCommit",
            "$epoch = git show -s --format=%ct $sourceCommit",
            "source_commit=$sourceCommit",
            "SOURCE_DATE_EPOCH=$epoch",
        ],
        &[],
    )
}

fn env_is_bound(path: &str, job: &Job, name: &str, expected: &str) -> Result<(), String> {
    let bindings = job
        .steps
        .iter()
        .filter_map(|step| step.env.get(name))
        .map(Scalar::text)
        .collect::<Vec<_>>();
    require(
        !bindings.is_empty() && bindings.iter().all(|value| value == expected),
        format!("{path} must bind every {name} occurrence to {expected}"),
    )
}

fn input_contract(
    path: &str,
    input: &Input,
    default: &str,
    options: &[&str],
) -> Result<(), String> {
    require(
        input.required == Some(true) && input.kind.as_deref() == Some("choice"),
        format!("{path} input must be a required choice"),
    )?;
    require(
        input.default.as_ref().map(Scalar::text).as_deref() == Some(default)
            && input.options.iter().map(Scalar::text).collect::<Vec<_>>() == options,
        format!("{path} input choices must be {options:?} with default {default}"),
    )
}

fn profile_dispatch_inputs(
    path: &str,
    inputs: &BTreeMap<String, Input>,
    string_names: &[&str],
    extra_count: usize,
    message: &str,
) -> Result<(), String> {
    require(
        inputs.len() == string_names.len() + 1 + extra_count
            && string_names.iter().all(|name| {
                inputs.get(*name).is_some_and(|input| {
                    input.required == Some(true)
                        && input.kind.as_deref() == Some("string")
                        && input.default.is_none()
                        && input.options.is_empty()
                })
            }),
        message,
    )?;
    let profile = inputs.get("profile_id").ok_or_else(|| message.to_owned())?;
    input_contract(
        path,
        profile,
        "vm-automated-v2-owned-resources",
        &[
            "vm-automated-v2-owned-resources",
            "vm-automated-v1-win11-ntfs",
        ],
    )
}

fn promotion_dispatch_inputs(
    path: &str,
    inputs: &BTreeMap<String, Input>,
    string_names: &[&str],
    message: &str,
) -> Result<(), String> {
    profile_dispatch_inputs(path, inputs, string_names, 2, message)?;
    input_contract(
        path,
        inputs.get("release_channel").ok_or(message)?,
        "release",
        &["release", "prerelease"],
    )?;
    let latest = inputs.get("make_latest").ok_or(message)?;
    require(
        latest.required == Some(true)
            && latest.kind.as_deref() == Some("boolean")
            && matches!(latest.default, Some(Scalar::Bool(false)))
            && latest.options.is_empty(),
        format!("{path} make_latest must be a required boolean defaulting to false"),
    )
}

fn validate_experiment(experiment: &Experiment<'_>) -> Result<(), String> {
    let workflow = parse(experiment.path, experiment.source)?;
    manual_only(experiment.path, &workflow)?;
    permissions(
        experiment.path,
        &workflow.permissions,
        &[("contents", "read")],
    )?;
    require(
        workflow
            .concurrency
            .as_ref()
            .is_some_and(|concurrency| !concurrency.cancel_in_progress),
        format!(
            "{} must serialize runs without cancellation",
            experiment.path
        ),
    )?;
    let job = only_job(experiment.path, &workflow, experiment.job)?;
    require(
        is_hosted_windows_runner(&job.runs_on) && job.strategy.is_none(),
        format!(
            "{} must retain one serial hosted Windows job",
            experiment.path
        ),
    )?;
    permissions(experiment.path, &job.permissions, &[])?;
    require(
        job.environment.is_none(),
        format!("{} must not access an environment", experiment.path),
    )?;
    checkout_is_read_only(experiment.path, job)?;
    steps_are_mandatory(experiment.path, job)?;
    let allowed_actions = if experiment.retains_artifact {
        &["actions/checkout", "actions/upload-artifact"][..]
    } else {
        &["actions/checkout"][..]
    };
    action_policy(experiment.path, job, allowed_actions)?;
    for name in ["actions/attest", "actions/cache"] {
        require(
            actions(job, name).is_empty(),
            format!("{} must not use {name}", experiment.path),
        )?;
    }
    require(
        (actions(job, "actions/upload-artifact").len() == 1) == experiment.retains_artifact,
        format!("{} artifact retention differs from policy", experiment.path),
    )?;
    script_contract(
        experiment.path,
        &script(job),
        experiment.required,
        &[
            experiment.forbidden,
            &[
                "cargo publish",
                "gh release",
                "git ls-remote",
                "git push",
                "DARKRENAMER_BENCH_EVIDENCE_CLASS = 'physical'",
                "DARKRENAMER_BENCH_MEDIA = 'ssd'",
                "DARKRENAMER_BENCH_MEDIA = 'hdd'",
            ],
        ]
        .concat(),
    )
}

pub(super) fn validate_ci_security_tools_cache() -> Result<(), String> {
    validate_ci_security_tools_cache_source(include_str!("../../../../.github/workflows/ci.yaml"))
}

pub(super) fn validate_ci_security_tools_cache_source(source: &str) -> Result<(), String> {
    const PATH: &str = ".github/workflows/ci.yaml";
    const CACHE_ACTION: &str = "actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9";
    const TOOLS_ROOT: &str = "${{ runner.temp }}/darkrenamer-security-tools";
    const CACHE_KEY: &str = "darkrenamer-security-tools-${{ runner.os }}-${{ runner.arch }}-rust-${{ hashFiles('rust-toolchain.toml') }}-audit-${{ hashFiles('config/release-tool-integrity.json', 'config/cargo-audit-0.23.0-patched.lock', 'scripts/build-patched-cargo-audit.py') }}-deny-${{ steps.scanner-pins.outputs.deny-version }}";
    const PIN_COMMAND: &str =
        "\"$DARKRENAMER_PYTHON\" -I scripts/run-scheduled-rust-audit.py --emit-pins";

    let workflow = parse(PATH, source)?;
    let security = workflow
        .jobs
        .get("security")
        .ok_or_else(|| format!("{PATH} must retain its security job"))?;

    checkout_is_read_only(PATH, security)?;
    action_policy(
        PATH,
        security,
        &["actions/checkout", "actions/setup-python", "actions/cache"],
    )?;

    for (name, job) in &workflow.jobs {
        let caches = actions(job, "actions/cache");
        require(
            (name == "security" && caches.len() == 1) || (name != "security" && caches.is_empty()),
            format!("{PATH} must cache tools only once and only in the security job"),
        )?;
    }

    let cache = actions(security, "actions/cache")[0];
    require(
        cache.id.as_deref() == Some("security-tools-cache")
            && cache.uses.as_deref() == Some(CACHE_ACTION)
            && cache.with.len() == 2
            && with_is(cache, "path", TOOLS_ROOT)
            && with_is(cache, "key", CACHE_KEY)
            && !cache.with.contains_key("restore-keys"),
        format!(
            "{PATH} security tools cache must use the pinned action, exact tools root, and source/lock/builder-and-toolchain-bound key without restore prefixes"
        ),
    )?;

    let pin_steps = security
        .steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step.id.as_deref() == Some("scanner-pins"))
        .collect::<Vec<_>>();
    require(
        pin_steps.len() == 1,
        format!("{PATH} must contain one reviewed scanner pin step"),
    )?;
    let (pin_index, pins) = pin_steps[0];
    require(
        pins.run.as_deref().map(str::trim) == Some(PIN_COMMAND)
            && pins.condition.is_none()
            && pins.continue_on_error.is_none()
            && pins.env.is_empty(),
        format!("{PATH} must read reviewed scanner pins without conditions or overrides"),
    )?;

    let install_steps = security
        .steps
        .iter()
        .enumerate()
        .filter(|(_, step)| {
            step.run
                .as_deref()
                .is_some_and(|run| run.contains("cargo install --locked"))
        })
        .collect::<Vec<_>>();
    require(
        install_steps.len() == 1,
        format!("{PATH} must contain one security tool installation step"),
    )?;
    let (install_index, install) = install_steps[0];
    let install_script = install.run.as_deref().unwrap_or_default();
    require(
        install.condition.as_ref().map(Scalar::text).as_deref()
            == Some("steps.security-tools-cache.outputs.cache-hit != 'true'")
            && install.continue_on_error.is_none()
            && install.env.len() == 2
            && install
                .env
                .get("SECURITY_TOOLS_ROOT")
                .map(Scalar::text)
                .as_deref()
                == Some(TOOLS_ROOT)
            && install.env.get("DENY_VERSION").map(Scalar::text).as_deref()
                == Some("${{ steps.scanner-pins.outputs.deny-version }}")
            && install_script
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                == [
                    "\"$DARKRENAMER_PYTHON\" -I scripts/build-patched-cargo-audit.py --destination \"$SECURITY_TOOLS_ROOT/bin\" --work \"$RUNNER_TEMP/darkrenamer-cargo-audit-build\"",
                    "cargo install --locked --root \"$SECURITY_TOOLS_ROOT\" cargo-deny --version \"$DENY_VERSION\"",
                ],
        format!(
            "{PATH} must build the reviewed cargo-audit closure and install locked cargo-deny into the isolated root only on an exact cache miss"
        ),
    )?;

    let scanner_script_steps = security
        .steps
        .iter()
        .enumerate()
        .filter(|(_, step)| {
            step.run
                .as_deref()
                .is_some_and(|run| run.contains("scripts/run-scheduled-rust-audit.py"))
        })
        .collect::<Vec<_>>();
    require(
        scanner_script_steps.len() == 2,
        format!("{PATH} must contain one pin reader and one security audit execution step"),
    )?;
    let (audit_index, audit) = scanner_script_steps
        .into_iter()
        .find(|(index, _)| *index != pin_index)
        .ok_or_else(|| format!("{PATH} is missing the security audit execution step"))?;
    let audit_commands = audit
        .run
        .as_deref()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    require(
        audit.condition.is_none()
            && audit.continue_on_error.is_none()
            && audit
                .env
                .get("SECURITY_TOOLS_ROOT")
                .map(Scalar::text)
                .as_deref()
                == Some(TOOLS_ROOT)
            && audit_commands == ["\"$DARKRENAMER_PYTHON\" -I scripts/run-scheduled-rust-audit.py"],
        format!("{PATH} must always run the shared version, freshness and completion validator"),
    )?;

    let cache_index = security
        .steps
        .iter()
        .position(|step| step.id.as_deref() == Some("security-tools-cache"))
        .ok_or_else(|| format!("{PATH} is missing the security tools cache step"))?;
    require(
        pin_index < cache_index && cache_index < install_index && install_index < audit_index,
        format!(
            "{PATH} must select reviewed pins, restore, conditionally install, then validate and execute the security tools"
        ),
    )
}

pub(super) fn validate_hosted_capability_gates() -> Result<(), String> {
    for (path, source) in [
        (
            ".github/workflows/ci.yaml",
            include_str!("../../../../.github/workflows/ci.yaml"),
        ),
        (
            ".github/workflows/release.yaml",
            include_str!("../../../../.github/workflows/release.yaml"),
        ),
    ] {
        let workflow = parse(path, source)?;
        if path.ends_with("ci.yaml") {
            let quality = workflow
                .jobs
                .get("quality")
                .ok_or_else(|| format!("{path} must retain its Ubuntu quality job"))?;
            validate_ci_docs_routing_source(source)?;
            require(
                quality.runs_on.starts_with("ubuntu-"),
                format!("{path} must retain its hosted Ubuntu tooling lane"),
            )?;
        }
        let job = workflow
            .jobs
            .get("windows")
            .ok_or_else(|| format!("{path} must retain its Windows job"))?;
        require(
            is_hosted_windows_runner(&job.runs_on),
            format!("{path} must retain its hosted Windows lane"),
        )?;
        if path.ends_with("release.yaml") {
            steps_are_mandatory(path, job)?;
            action_policy(
                path,
                job,
                &[
                    "actions/checkout",
                    "actions/setup-python",
                    "actions/upload-artifact",
                ],
            )?;
        }
    }
    Ok(())
}

fn candidate_isolation_policy(path: &str, workflow: &Workflow) -> Result<(), String> {
    permissions(path, &workflow.permissions, &[("contents", "read")])?;
    require(
        workflow.jobs.len() == 2,
        "candidate must separate build and attestation jobs",
    )?;
    let build = workflow
        .jobs
        .get("windows")
        .ok_or("missing candidate build job")?;
    let sign = workflow
        .jobs
        .get("attest")
        .ok_or("missing candidate signing job")?;
    permissions(path, &build.permissions, &[("contents", "read")])?;
    permissions(
        path,
        &sign.permissions,
        &[
            ("actions", "read"),
            ("contents", "read"),
            ("id-token", "write"),
            ("attestations", "write"),
            ("artifact-metadata", "write"),
        ],
    )?;
    require(
        sign.needs == ["windows"]
            && sign.condition.as_deref()
                == Some("github.ref == 'refs/heads/master' && needs.windows.result == 'success'")
            && is_hosted_windows_runner(&sign.runs_on),
        "signing must require the successful build in a fresh hosted job",
    )?;
    for (name, value) in [
        ("source_commit", "${{ steps.source.outputs.source_commit }}"),
        ("handoff_name", "${{ steps.source.outputs.handoff_name }}"),
        (
            "artifact_id",
            "${{ steps.candidate_artifact.outputs.artifact-id }}",
        ),
        (
            "artifact_digest",
            "${{ steps.candidate_artifact.outputs.artifact-digest }}",
        ),
    ] {
        require(
            build.outputs.get(name).map(String::as_str) == Some(value),
            format!("candidate build must expose immutable output {name}"),
        )?;
    }
    checkout_is_read_only(path, sign)?;
    steps_are_mandatory(path, sign)?;
    action_policy(path, sign, &["actions/checkout", "actions/attest"])?;
    require(
        actions(build, "actions/attest").is_empty()
            && actions(sign, "actions/upload-artifact").is_empty()
            && action_sequence(sign) == ["actions/checkout", "actions/attest", "actions/attest"]
            && sign.steps.len() == 5
            && sign.steps[1].id.as_deref() == Some("verified_candidate"),
        "signing must validate immutable data, attest it, and preserve the original artifact",
    )?;
    let verify = &sign.steps[1];
    for (name, value) in [
        (
            "BUILD_SOURCE_SHA",
            "${{ needs.windows.outputs.source_commit }}",
        ),
        (
            "BUILD_ARTIFACT_ID",
            "${{ needs.windows.outputs.artifact_id }}",
        ),
        (
            "BUILD_ARTIFACT_DIGEST",
            "${{ needs.windows.outputs.artifact_digest }}",
        ),
        (
            "BUILD_ARTIFACT_NAME",
            "${{ needs.windows.outputs.handoff_name }}",
        ),
    ] {
        require(
            verify.env.get(name).map(Scalar::text).as_deref() == Some(value),
            format!("signing must bind {name} to the successful build output"),
        )?;
    }
    script_contract(
        path,
        &script(build),
        &["install-verified-release-tools.ps1"],
        &["cargo install", "rustup toolchain install", "gh release"],
    )?;
    script_contract(
        path,
        &script(sign),
        &[
            "download-verified-candidate-artifact.ps1",
            "-ArtifactId $env:BUILD_ARTIFACT_ID",
            "-ExpectedArtifactSha256 $env:BUILD_ARTIFACT_DIGEST",
            "validate-release-handoff.ps1",
            "$sourceCommit -cne $eventSha",
            "$env:BUILD_SOURCE_SHA -cne $eventSha",
            "git ls-remote origin refs/heads/master",
            "$env:BUILD_ARTIFACT_NAME -cne $expectedName",
            "$handoff.workflow_run -cne $env:GITHUB_RUN_ID",
        ],
        &[
            "cargo ",
            "rustup ",
            "Start-Process",
            "Invoke-Expression",
            "./dist/",
            "& dist/",
            "install-verified-release-tools.ps1",
            "gh release",
        ],
    )
}

#[test]
fn candidate_isolation_rejects_privilege_and_handoff_drift() -> Result<(), String> {
    let path = ".github/workflows/release.yaml";
    let source = include_str!("../../../../.github/workflows/release.yaml");
    candidate_isolation_policy(path, &parse(path, source)?)?;
    for permission in ["id-token", "attestations", "contents", "artifact-metadata"] {
        let mut changed = parse(path, source)?;
        changed
            .jobs
            .get_mut("windows")
            .ok_or("missing build job")?
            .permissions
            .insert(permission.to_owned(), "write".to_owned());
        assert!(candidate_isolation_policy(path, &changed).is_err());
    }
    let mut inherited = parse(path, source)?;
    inherited
        .jobs
        .get_mut("windows")
        .ok_or("missing build job")?
        .permissions
        .clear();
    inherited
        .permissions
        .insert("id-token".to_owned(), "write".to_owned());
    assert!(candidate_isolation_policy(path, &inherited).is_err());
    for (old, new) in [
        ("needs.windows.result == 'success'", "always()"),
        ("${{ needs.windows.outputs.artifact_id }}", "123"),
        ("${{ needs.windows.outputs.artifact_digest }}", "unapproved"),
        ("$sourceCommit -cne $eventSha", "$false"),
        ("$env:BUILD_SOURCE_SHA -cne $eventSha", "$false"),
        ("$env:BUILD_ARTIFACT_NAME -cne $expectedName", "$false"),
    ] {
        require(source.contains(old), format!("fixture must contain {old}"))?;
        assert!(
            candidate_isolation_policy(path, &parse(path, &source.replace(old, new))?).is_err()
        );
    }
    let mut execute = parse(path, source)?;
    execute
        .jobs
        .get_mut("attest")
        .ok_or("missing signing job")?
        .steps[1]
        .run
        .as_mut()
        .ok_or("missing signing validation")?
        .push_str("\nStart-Process dist/DarkReNamer.exe");
    assert!(candidate_isolation_policy(path, &execute).is_err());
    let mut skip = parse(path, source)?;
    skip.jobs
        .get_mut("attest")
        .ok_or("missing signing job")?
        .steps[2]
        .condition = Some(Scalar::Bool(false));
    assert!(candidate_isolation_policy(path, &skip).is_err());
    Ok(())
}

pub(super) fn validate_release_handoff_policy() -> Result<(), String> {
    let candidate_path = ".github/workflows/release.yaml";
    let candidate = parse(
        candidate_path,
        include_str!("../../../../.github/workflows/release.yaml"),
    )?;
    manual_only(candidate_path, &candidate)?;
    permissions(
        candidate_path,
        &candidate.permissions,
        &[("contents", "read")],
    )?;
    candidate_isolation_policy(candidate_path, &candidate)?;
    let candidate_job = candidate
        .jobs
        .get("windows")
        .ok_or("missing candidate build job")?;
    require(
        candidate_job.condition.as_deref() == Some("github.ref == 'refs/heads/master'")
            && is_hosted_windows_runner(&candidate_job.runs_on),
        "candidate workflow must run only on master in its hosted Windows lane",
    )?;
    permissions(
        candidate_path,
        &candidate_job.permissions,
        &[("contents", "read")],
    )?;
    checkout_is_read_only(candidate_path, candidate_job)?;
    steps_are_mandatory(candidate_path, candidate_job)?;
    action_policy(
        candidate_path,
        candidate_job,
        &[
            "actions/checkout",
            "actions/setup-python",
            "actions/upload-artifact",
        ],
    )?;
    candidate_source_policy(candidate_path, candidate_job)?;
    let signing_job = candidate
        .jobs
        .get("attest")
        .ok_or("missing candidate signing job")?;
    let attestations = actions(signing_job, "actions/attest");
    let uploads = actions(candidate_job, "actions/upload-artifact");
    require(
        attestations.len() == 2
            && attestations
                .iter()
                .any(|step| with_is(step, "subject-path", "dist/*"))
            && attestations.iter().any(|step| {
                with_is(step, "subject-path", "dist/DarkReNamer.exe")
                    && with_is(step, "sbom-path", "dist/DarkReNamer.cdx.json")
            })
            && uploads.len() == 2
            && uploads[0].id.as_deref() == Some("candidate_artifact")
            && with_is(uploads[0], "path", "dist/")
            && with_is(uploads[0], "if-no-files-found", "error")
            && uploads[1].id.is_none()
            && with_is(
                uploads[1],
                "name",
                "DarkReNamer-footprint-${{ github.run_id }}-${{ github.run_attempt }}",
            )
            && with_is(
                uploads[1],
                "path",
                "${{ runner.temp }}/darkrenamer-footprint-detail.json",
            )
            && with_is(uploads[1], "if-no-files-found", "error")
            && action_sequence(candidate_job)
                == [
                    "actions/checkout",
                    "actions/setup-python",
                    "actions/upload-artifact",
                    "actions/upload-artifact",
                ],
        "candidate must attest and retain an addressable immutable handoff",
    )?;
    script_contract(candidate_path, &script(candidate_job), &[], &["gh release"])?;
    let promotion_path = ".github/workflows/promote-release.yaml";
    let promotion = parse(
        promotion_path,
        include_str!("../../../../.github/workflows/promote-release.yaml"),
    )?;
    manual_only(promotion_path, &promotion)?;
    let inputs = dispatch_inputs(promotion_path, &promotion)?;
    let names = [
        "candidate_artifact_id",
        "candidate_run_attempt",
        "candidate_run_id",
        "candidate_source_sha",
        "expected_exe_sha256",
        "expected_artifact_sha256",
        "ingress_archive_sha256",
        "ingress_archive_size",
        "ingress_asset_id",
        "ingress_release_id",
        "release_tag",
        "validation_run_attempt",
        "validation_run_id",
    ];
    promotion_dispatch_inputs(
        promotion_path,
        inputs,
        &names,
        "promotion inputs must bind the complete immutable candidate identity",
    )?;
    permissions(
        promotion_path,
        &promotion.permissions,
        &[("actions", "read"), ("contents", "read")],
    )?;
    let job = only_job(promotion_path, &promotion, "publish")?;
    require(
        job.condition.as_deref() == Some("github.ref == 'refs/heads/master'")
            && is_hosted_windows_runner(&job.runs_on)
            && job.environment.as_ref().map(|value| value.name.as_str()) == Some("release"),
        "promotion must run only on master in the protected release environment",
    )?;
    permissions(
        promotion_path,
        &job.permissions,
        &[
            ("actions", "read"),
            ("attestations", "read"),
            ("contents", "write"),
        ],
    )?;
    checkout_is_read_only(promotion_path, job)?;
    steps_are_mandatory(promotion_path, job)?;
    action_policy(
        promotion_path,
        job,
        &["actions/checkout", "actions/setup-python"],
    )?;
    require(
        action_sequence(job) == ["actions/checkout", "actions/setup-python"],
        "promotion must download approved original ZIP bytes through the bounded digest verifier",
    )?;
    require(
        actions(job, "actions/attest").is_empty(),
        "promotion must preserve the candidate provenance without creating a new attestation",
    )?;
    for (name, input) in [
        ("CANDIDATE_RUN_ID", "candidate_run_id"),
        ("CANDIDATE_RUN_ATTEMPT", "candidate_run_attempt"),
        ("CANDIDATE_ARTIFACT_ID", "candidate_artifact_id"),
        ("CANDIDATE_SOURCE_SHA", "candidate_source_sha"),
        ("EXPECTED_EXE_SHA256", "expected_exe_sha256"),
        ("EXPECTED_ARTIFACT_SHA256", "expected_artifact_sha256"),
        ("INGRESS_ARCHIVE_SHA256", "ingress_archive_sha256"),
        ("INGRESS_ARCHIVE_SIZE", "ingress_archive_size"),
        ("INGRESS_ASSET_ID", "ingress_asset_id"),
        ("INGRESS_RELEASE_ID", "ingress_release_id"),
        ("RELEASE_TAG", "release_tag"),
        ("VALIDATION_RUN_ATTEMPT", "validation_run_attempt"),
        ("VALIDATION_RUN_ID", "validation_run_id"),
        ("PROFILE_ID", "profile_id"),
        ("RELEASE_CHANNEL", "release_channel"),
        ("MAKE_LATEST", "make_latest"),
    ] {
        env_is_bound(
            promotion_path,
            job,
            name,
            &format!("${{{{ inputs.{input} }}}}"),
        )?;
    }
    let promotion_script = script(job);
    script_contract(
        promotion_path,
        &promotion_script,
        &[
            "run-vm-automated-hosted.ps1",
            "download-verified-candidate-artifact.ps1",
            "-ExpectedArtifactSha256 $env:EXPECTED_ARTIFACT_SHA256",
            "validate-release-publication.py verify-candidate",
            "verify-release-public-readback.ps1",
            "validate-vm-automated-authority.py validation-run",
            ".github/workflows/vm-acceptance.yaml",
            "--source-ref refs/heads/master",
            "--deny-self-hosted-runners",
            "validation-statement.json",
            "-ProfileId '${{ inputs.profile_id }}'",
            "$env:PROFILE_ID -cnotin @('vm-automated-v1-win11-ntfs', 'vm-automated-v2-owned-resources')",
        ],
        &["cargo build", "cargo test", "rustup toolchain install"],
    )?;
    // Executable promotion ordering is checked by the PowerShell AST suite.
    // Keep YAML structure, authority and release-binding checks here.

    let validation_path = ".github/workflows/vm-acceptance.yaml";
    let validation = parse(
        validation_path,
        include_str!("../../../../.github/workflows/vm-acceptance.yaml"),
    )?;
    manual_only(validation_path, &validation)?;
    let validation_inputs = dispatch_inputs(validation_path, &validation)?;
    let validation_names = [
        "candidate_artifact_id",
        "candidate_run_attempt",
        "candidate_run_id",
        "candidate_source_sha",
        "expected_exe_sha256",
        "ingress_archive_sha256",
        "ingress_archive_size",
        "ingress_asset_id",
        "ingress_release_id",
    ];
    profile_dispatch_inputs(
        validation_path,
        validation_inputs,
        &validation_names,
        0,
        "hosted VM validation inputs must bind candidate and private ingress identity",
    )?;
    permissions(
        validation_path,
        &validation.permissions,
        &[("contents", "read")],
    )?;
    require(
        validation
            .concurrency
            .as_ref()
            .is_some_and(|concurrency| !concurrency.cancel_in_progress),
        "hosted VM validation must serialize each private ingress without cancellation",
    )?;
    let validation_job = only_job(validation_path, &validation, "validate")?;
    require(
        validation_job.condition.as_deref() == Some("github.ref == 'refs/heads/master'")
            && is_hosted_windows_runner(&validation_job.runs_on)
            && validation_job.environment.is_none()
            && validation_job.strategy.is_none(),
        "hosted VM validation must use one trusted hosted Windows job on master",
    )?;
    permissions(
        validation_path,
        &validation_job.permissions,
        &[
            ("actions", "read"),
            ("artifact-metadata", "write"),
            ("attestations", "write"),
            ("contents", "write"),
            ("id-token", "write"),
        ],
    )?;
    checkout_is_read_only(validation_path, validation_job)?;
    steps_are_mandatory(validation_path, validation_job)?;
    env_is_bound(
        validation_path,
        validation_job,
        "PROFILE_ID",
        "${{ inputs.profile_id }}",
    )?;
    action_policy(
        validation_path,
        validation_job,
        &[
            "actions/checkout",
            "actions/setup-python",
            "actions/download-artifact",
            "actions/attest",
        ],
    )?;
    let validation_downloads = actions(validation_job, "actions/download-artifact");
    let validation_attestations = actions(validation_job, "actions/attest");
    require(
        validation_downloads.len() == 1
            && with_is(
                validation_downloads[0],
                "artifact-ids",
                "${{ inputs.candidate_artifact_id }}",
            )
            && with_is(
                validation_downloads[0],
                "run-id",
                "${{ inputs.candidate_run_id }}",
            )
            && with_is(
                validation_downloads[0],
                "github-token",
                "${{ github.token }}",
            )
            && with_is(
                validation_downloads[0],
                "repository",
                "${{ github.repository }}",
            )
            && validation_attestations.len() == 1
            && with_is(
                validation_attestations[0],
                "subject-path",
                "validation-statement.json",
            )
            && actions(validation_job, "actions/upload-artifact").is_empty()
            && action_sequence(validation_job)
                == [
                    "actions/checkout",
                    "actions/setup-python",
                    "actions/download-artifact",
                    "actions/attest",
                ],
        "hosted VM validation must download only the candidate and attest only the path-free statement",
    )?;
    script_contract(
        validation_path,
        &script(validation_job),
        &[
            "run-vm-automated-hosted.ps1",
            "gh attestation verify candidate/DarkReNamer.exe",
            ".github/workflows/release.yaml",
            "--source-ref refs/heads/master",
            "--deny-self-hosted-runners",
            "-ProfileId '${{ inputs.profile_id }}'",
            "$env:PROFILE_ID -cnotin @('vm-automated-v1-win11-ntfs', 'vm-automated-v2-owned-resources')",
        ],
        &["gh release", "upload-artifact", "artifact upload"],
    )
}

pub(super) fn validate_experimental_workflows() -> Result<(), String> {
    let planning_path = ".github/workflows/benchmark-planning.yaml";
    let planning_source = include_str!("../../../../.github/workflows/benchmark-planning.yaml");
    let planning = parse(planning_path, planning_source)?;
    let inputs = dispatch_inputs(planning_path, &planning)?;
    for (name, default, options) in [
        ("count", "all", &["all", "100", "1000", "10000"][..]),
        (
            "topology",
            "all",
            &["all", "same-parent", "unique-parent", "deep-parent"][..],
        ),
        (
            "variant",
            "baseline",
            &["baseline", "validation-skip-estimate"][..],
        ),
        ("repetitions", "3", &["1", "3"][..]),
    ] {
        let input = inputs
            .get(name)
            .ok_or_else(|| format!("{planning_path} is missing input {name}"))?;
        input_contract(planning_path, input, default, options)?;
    }
    let planning_job = planning
        .jobs
        .get("benchmark")
        .ok_or_else(|| format!("{planning_path} is missing its benchmark job"))?;
    for (name, input) in [
        ("SELECTED_COUNT", "count"),
        ("SELECTED_TOPOLOGY", "topology"),
        ("SELECTED_VARIANT", "variant"),
        ("RECORDED_REPETITIONS", "repetitions"),
    ] {
        env_is_bound(
            planning_path,
            planning_job,
            name,
            &format!("${{{{ inputs.{input} }}}}"),
        )?;
    }

    let measure = named_step(
        planning_path,
        planning_job,
        "Measure planning directionally on virtual storage",
    )?;
    require(
        measure.shell.as_deref() == Some("pwsh")
            && measure.run.as_deref().map(str::trim)
                == Some(
                    r#"$env:DARKRENAMER_BENCH_ROOT = $env:RUNNER_TEMP
$env:DARKRENAMER_BENCH_ROOT_PRIVATE = '1'
$env:DARKRENAMER_BENCH_EVIDENCE_CLASS = 'directional-hosted'
$env:DARKRENAMER_BENCH_MEDIA = 'virtual'
$env:DARKRENAMER_BENCH_VARIANT = $env:SELECTED_VARIANT
$env:DARKRENAMER_BENCH_SOURCE_SHA = $env:GITHUB_SHA
$env:DARKRENAMER_REQUIRE_WINDOWS_BACKEND_CAPABILITIES = '1'

$runner = Join-Path $env:RUNNER_TEMP 'benchmark_planning.exe'
rustc --edition=2024 -D warnings scripts/benchmark_planning.rs -o $runner
if ($LASTEXITCODE -ne 0) { throw 'Could not build the planning benchmark runner.' }
& $runner"#,
                ),
        "Planning must bind the hosted inputs, build the pinned runner and propagate its exit",
    )?;

    validate_experiment(&Experiment {
        path: planning_path,
        source: planning_source,
        job: "benchmark",
        retains_artifact: false,
        required: &[
            "DARKRENAMER_BENCH_ROOT_PRIVATE = '1'",
            "DARKRENAMER_BENCH_EVIDENCE_CLASS = 'directional-hosted'",
            "DARKRENAMER_BENCH_MEDIA = 'virtual'",
            "DARKRENAMER_REQUIRE_WINDOWS_BACKEND_CAPABILITIES = '1'",
        ],
        forbidden: &[],
    })
}

#[test]
fn candidate_source_policy_rejects_mutable_ref_and_removed_guards() -> Result<(), String> {
    let path = ".github/workflows/release.yaml";
    let source = include_str!("../../../../.github/workflows/release.yaml");
    let fresh = || parse(path, source);
    let valid = fresh()?;
    candidate_source_policy(
        path,
        valid
            .jobs
            .get("windows")
            .ok_or("missing fixture build job")?,
    )?;

    let mut mutable_checkout = fresh()?;
    let job = mutable_checkout
        .jobs
        .get_mut("windows")
        .ok_or("missing fixture job")?;
    let checkout = job
        .steps
        .iter_mut()
        .find(|step| step.uses.as_deref().map(action_name) == Some("actions/checkout"))
        .ok_or("missing fixture checkout")?;
    checkout
        .with
        .insert("ref".to_owned(), Scalar::String("master".to_owned()));
    assert!(
        candidate_source_policy(path, job)
            .as_ref()
            .is_err_and(|error| error.contains("workflow event SHA"))
    );

    for removed_guard in [
        "$eventSha -cnotmatch '^[0-9a-f]{40}$'",
        "$sourceCommit -cne $eventSha",
        "git ls-remote origin refs/heads/master",
        "($remoteMaster[0] -split \"`t\")[0] -cne $sourceCommit",
    ] {
        let mut weakened = fresh()?;
        let job = weakened
            .jobs
            .get_mut("windows")
            .ok_or("missing fixture job")?;
        let source_step = job
            .steps
            .iter_mut()
            .find(|step| step.id.as_deref() == Some("source"))
            .ok_or("missing fixture source step")?;
        let run = source_step
            .run
            .as_mut()
            .ok_or("missing fixture source script")?;
        require(run.contains(removed_guard), "fixture guard is missing")?;
        *run = run.replace(removed_guard, "'removed-guard'");
        assert!(
            candidate_source_policy(path, job)
                .as_ref()
                .is_err_and(|error| error.contains("script contract is missing")),
            "candidate policy must reject removal of {removed_guard}"
        );
    }

    let mut late_guard = fresh()?;
    let job = late_guard
        .jobs
        .get_mut("windows")
        .ok_or("missing fixture job")?;
    let source_index = job
        .steps
        .iter()
        .position(|step| step.id.as_deref() == Some("source"))
        .ok_or("missing fixture source step")?;
    let install_index = job
        .steps
        .iter()
        .position(|step| {
            step.run
                .as_deref()
                .is_some_and(|run| run.contains("install-verified-release-tools.ps1"))
        })
        .ok_or("missing fixture install step")?;
    job.steps.swap(source_index, install_index);
    assert!(
        candidate_source_policy(path, job)
            .as_ref()
            .is_err_and(|error| error.contains("before tool installation"))
    );
    Ok(())
}

#[test]
fn experiment_policy_rejects_automatic_triggers_and_write_permissions() {
    let fixture = r#"
name: unsafe experiment
on:
  workflow_dispatch:
  push:
permissions:
  contents: read
jobs:
  benchmark:
    runs-on: windows-2028
    steps: []
"#;
    let policy = Experiment {
        path: "unsafe-fixture.yaml",
        source: fixture,
        job: "benchmark",
        retains_artifact: false,
        required: &[],
        forbidden: &[],
    };
    let automatic = validate_experiment(&policy);
    assert!(
        automatic
            .as_ref()
            .is_err_and(|error| error.contains("only support workflow_dispatch"))
    );

    let write_fixture = fixture
        .replace("  push:\n", "")
        .replace("contents: read", "contents: write");
    let write = validate_experiment(&Experiment {
        source: &write_fixture,
        ..policy
    });
    assert!(
        write
            .as_ref()
            .is_err_and(|error| error.contains("permissions must be"))
    );
}

#[test]
fn experiment_policy_accepts_equivalent_yaml_layout() {
    let fixture = r#"
jobs:
  benchmark:
    steps:
      - with: { persist-credentials: false }
        uses: actions/checkout@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
      - run: Write-Host ready
    runs-on: windows-2025
concurrency: { cancel-in-progress: false }
permissions: { contents: read }
'on': { workflow_dispatch: null }
name: equivalent experiment
"#;
    let result = validate_experiment(&Experiment {
        path: "equivalent-fixture.yaml",
        source: fixture,
        job: "benchmark",
        retains_artifact: false,
        required: &[],
        forbidden: &[],
    });
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn experiment_policy_rejects_unpinned_actions_and_ambiguous_step_controls() {
    let fixture = r#"
name: policy fixture
on: { workflow_dispatch: null }
permissions: { contents: read }
concurrency: { cancel-in-progress: false }
jobs:
  benchmark:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
        with: { persist-credentials: false }
      - run: cargo test
"#;
    let validate = |source: &str| {
        validate_experiment(&Experiment {
            path: "policy-fixture.yaml",
            source,
            job: "benchmark",
            retains_artifact: false,
            required: &[],
            forbidden: &[],
        })
    };

    let moving_ref = fixture.replace("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "main");
    assert!(
        validate(&moving_ref)
            .as_ref()
            .is_err_and(|error| error.contains("pinned to a lowercase commit"))
    );
    let uppercase_ref = fixture.replace(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    );
    assert!(
        validate(&uppercase_ref)
            .as_ref()
            .is_err_and(|error| error.contains("lowercase commit"))
    );
    let wrong_runner = fixture.replace("windows-latest", "ubuntu-latest");
    assert!(
        validate(&wrong_runner)
            .as_ref()
            .is_err_and(|error| error.contains("Windows"))
    );
    let unapproved = fixture.replace(
        "      - run: cargo test",
        "      - uses: vendor/publish-action@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n      - run: cargo test",
    );
    assert!(
        validate(&unapproved)
            .as_ref()
            .is_err_and(|error| error.contains("allowlisted"))
    );
    let replace_step = |attributes: &str| {
        fixture.replace(
            "      - run: cargo test",
            &format!("      - {attributes}\n        run: cargo test"),
        )
    };

    assert!(validate(fixture).is_ok());
    for attributes in [
        "if: true\n        continue-on-error: false",
        "if: ${{true}}\n        continue-on-error: ${{    false    }}",
        "if: \"true\"\n        continue-on-error: \"false\"",
    ] {
        let source = replace_step(attributes);
        assert!(validate(&source).is_ok(), "must accept {attributes}");
    }

    for attributes in [
        "if: false",
        "if: ${{ 1 == 1 }}",
        "if: 1",
        "continue-on-error: true",
        "continue-on-error: ${{ 1 == 1 }}",
        "continue-on-error: 0",
    ] {
        let source = replace_step(attributes);
        assert!(
            validate(&source)
                .as_ref()
                .is_err_and(|error| error.contains("must execute and propagate failures")),
            "must reject {attributes}"
        );
    }
}

#[test]
fn promotion_contract_rejects_rebuilding() {
    let result = script_contract(
        "promotion-fixture.yaml",
        "./scripts/validate-release-handoff.ps1 cargo build --release gh release create",
        &[
            "./scripts/validate-release-handoff.ps1",
            "gh release create",
        ],
        &["cargo build", "cargo test"],
    );
    assert!(
        result
            .as_ref()
            .is_err_and(|error| error.contains("cargo build"))
    );
}

#[test]
fn promotion_profile_contract_rejects_missing_or_unbound_choices() -> Result<(), String> {
    let path = ".github/workflows/promote-release.yaml";
    let source = include_str!("../../../../.github/workflows/promote-release.yaml");
    let string_names = [
        "candidate_artifact_id",
        "candidate_run_attempt",
        "candidate_run_id",
        "candidate_source_sha",
        "expected_exe_sha256",
        "expected_artifact_sha256",
        "ingress_archive_sha256",
        "ingress_archive_size",
        "ingress_asset_id",
        "ingress_release_id",
        "release_tag",
        "validation_run_attempt",
        "validation_run_id",
    ];
    let fresh_inputs = || -> Result<BTreeMap<String, Input>, String> {
        let mut workflow = parse(path, source)?;
        Ok(workflow
            .triggers
            .remove("workflow_dispatch")
            .flatten()
            .ok_or("fixture is missing workflow_dispatch")?
            .inputs)
    };
    let valid = |inputs: &BTreeMap<String, Input>| {
        promotion_dispatch_inputs(path, inputs, &string_names, "promotion input contract")
    };

    assert!(valid(&fresh_inputs()?).is_ok());

    let mut missing = fresh_inputs()?;
    missing.remove("profile_id");
    assert!(valid(&missing).is_err());

    let mut unknown = fresh_inputs()?;
    unknown
        .get_mut("profile_id")
        .ok_or("fixture is missing profile_id")?
        .options
        .push(Scalar::String("unreviewed-profile".to_owned()));
    assert!(valid(&unknown).is_err());

    let mut wrong_default = fresh_inputs()?;
    wrong_default
        .get_mut("profile_id")
        .ok_or("fixture is missing profile_id")?
        .default = Some(Scalar::String("vm-automated-v1-win11-ntfs".to_owned()));
    assert!(valid(&wrong_default).is_err());

    let mut missing_channel = fresh_inputs()?;
    missing_channel.remove("release_channel");
    assert!(valid(&missing_channel).is_err());

    let mut unknown_channel = fresh_inputs()?;
    unknown_channel
        .get_mut("release_channel")
        .ok_or("fixture is missing release_channel")?
        .options
        .push(Scalar::String("nightly".to_owned()));
    assert!(valid(&unknown_channel).is_err());

    let mut wrong_latest_default = fresh_inputs()?;
    wrong_latest_default
        .get_mut("make_latest")
        .ok_or("fixture is missing make_latest")?
        .default = Some(Scalar::Bool(true));
    assert!(valid(&wrong_latest_default).is_err());

    let mut weakened_identity = fresh_inputs()?;
    weakened_identity
        .get_mut("candidate_source_sha")
        .ok_or("fixture is missing candidate_source_sha")?
        .required = Some(false);
    assert!(valid(&weakened_identity).is_err());

    let mut extra_input = fresh_inputs()?;
    extra_input.insert(
        "unreviewed_input".to_owned(),
        Input {
            required: Some(true),
            kind: Some("string".to_owned()),
            default: None,
            options: Vec::new(),
        },
    );
    assert!(valid(&extra_input).is_err());

    let mut workflow = parse(path, source)?;
    let job = workflow
        .jobs
        .get_mut("publish")
        .ok_or("fixture is missing publish")?;
    assert!(env_is_bound(path, job, "PROFILE_ID", "${{ inputs.profile_id }}").is_ok());
    assert!(
        env_is_bound(
            path,
            job,
            "RELEASE_CHANNEL",
            "${{ inputs.release_channel }}"
        )
        .is_ok()
    );
    assert!(env_is_bound(path, job, "MAKE_LATEST", "${{ inputs.make_latest }}").is_ok());
    *job.steps
        .iter_mut()
        .find_map(|step| step.env.get_mut("PROFILE_ID"))
        .ok_or("fixture is missing PROFILE_ID binding")? =
        Scalar::String("vm-automated-v1-win11-ntfs".to_owned());
    assert!(env_is_bound(path, job, "PROFILE_ID", "${{ inputs.profile_id }}").is_err());
    Ok(())
}
