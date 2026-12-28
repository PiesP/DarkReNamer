//! WSL entry point for RDP, native SSH dispatch and core task decisions.
//! Never run this on the guest or accept PowerShell code as input.
#![forbid(unsafe_code)]

use std::process::{Command, ExitCode};

const POWERSHELL: &str = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";
const PRELUDE: &str = r#"$ErrorActionPreference="Stop"; $env:PSModulePath="$PSHOME\Modules;C:\Program Files\WindowsPowerShell\Modules"; "#;
const DEFAULT_HELPER: &str = r#"(Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "DarkReNamerVmTools\rdp\desktop-session.ps1")"#;

fn literal(value: &str) -> String {
    // PowerShell also recognizes typographic quotes as delimiters. Emit
    // these characters outside the literal rather than changing path data.
    let mut quoted = String::from("'");
    for c in value.chars() {
        match c {
            '\'' => quoted.push_str("''"),
            '\u{2018}'..='\u{201b}' => quoted.push_str(&format!("' + [char]{} + '", c as u32)),
            _ => quoted.push(c),
        }
    }
    quoted.push('\'');
    if value.contains(['‘', '’', '‚', '‛']) {
        format!("({quoted})")
    } else {
        quoted
    }
}

fn script(args: &[String]) -> Result<String, &'static str> {
    let [action, helper, rest @ ..] = args else {
        return Err("Missing desktop action or helper.");
    };
    let helper = if helper.is_empty() {
        DEFAULT_HELPER.to_owned()
    } else {
        literal(helper)
    };
    let options = match (action.as_str(), rest) {
        ("start", [kind, name, scale, geometry @ ..]) => {
            let selector = match kind.as_str() {
                "ssh" if ssh_alias(name) => "-ExpectedSshHost",
                "vm" if !name.is_empty() => "-ExpectedVmName",
                _ => return Err("Invalid desktop selector."),
            };
            if !matches!(
                scale.as_str(),
                "100" | "125" | "150" | "175" | "200" | "250" | "300"
            ) {
                return Err("Invalid desktop scale.");
            }
            let dimensions = match geometry {
                [] => String::new(),
                [w, h] => match (w.parse::<u16>(), h.parse::<u16>()) {
                    (Ok(width @ 800..=8192), Ok(height @ 600..=4320)) => {
                        format!(" -DesktopWidth {width} -DesktopHeight {height}")
                    }
                    _ => return Err("Invalid desktop geometry."),
                },
                _ => return Err("Incomplete desktop geometry."),
            };
            format!(
                "Start {selector} {} -ScalePercent {scale}{dimensions}",
                literal(name)
            )
        }
        ("stop", [path, id]) => {
            if !matches!(
                path.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', _, ..]
            ) || path.contains(['\r', '\n'])
                || id.len() != 32
                || !id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
            {
                return Err("Invalid desktop lease.");
            }
            format!("Stop -LeasePath {} -LeaseId {}", literal(path), literal(id))
        }
        _ => return Err("Unexpected desktop action or arguments."),
    };
    Ok(format!("{PRELUDE}& {helper} -Action {options}"))
}

fn ssh_alias(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}

// Only the standard source-built SSH core suite uses this entry point.
// No command text, diagnostic selector or extra pwsh arguments are accepted.
fn ssh_core(args: &[String]) -> Result<Command, &'static str> {
    let [
        pwsh,
        alias,
        timeout,
        manifest,
        profile,
        sid,
        vm,
        read,
        write,
    ] = args
    else {
        return Err("Invalid SSH core argument count.");
    };
    let timeout = timeout
        .parse::<u16>()
        .map_err(|_| "Invalid test timeout.")?;
    let fd = |s: &str| s.parse::<i32>().ok().filter(|v| *v >= 3);
    let (Some(read), Some(write)) = (fd(read), fd(write)) else {
        return Err("Invalid task poll pipes.");
    };
    let parts: Vec<_> = sid.split('-').collect();
    if !std::path::Path::new(pwsh).is_absolute()
        || !ssh_alias(alias)
        || !(10..=1800).contains(&timeout)
        || !digest(manifest)
        || (!profile.is_empty() && !digest(profile))
        || read == write
        || parts.len() != 8
        || parts[..4] != ["S", "1", "5", "21"]
        || !parts[4..]
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Invalid SSH core binding.");
    }
    if !vm.is_empty() && !vm_id(vm) {
        return Err("Invalid VM identity.");
    }
    let root = std::env::current_dir().map_err(|_| "Cannot resolve the native bundle.")?;
    let mut cmd = Command::new(pwsh);
    cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
        .arg(root.join("run-windows-vm-tests.ps1"))
        .arg("-BundleRoot")
        .arg(&root)
        .args([
            "-SshHost",
            alias,
            "-TestTimeoutSeconds",
            &timeout.to_string(),
            "-ExpectedBundleManifestSha256",
            manifest,
            "-TaskKind",
            "core",
        ]);
    if !profile.is_empty() {
        cmd.args([
            "-AcceptanceProfileId",
            "vm-automated-v2-owned-resources",
            "-AcceptanceProfileSha256",
            profile,
        ]);
    }
    cmd.args(["-ExpectedDesktopSid", sid]);
    if !vm.is_empty() {
        cmd.args(["-ExpectedGuestVmId", vm]);
    }
    cmd.args([
        "-NativePollRead",
        &read.to_string(),
        "-NativePollWrite",
        &write.to_string(),
    ]);
    Ok(cmd)
}

fn decision(line: &str) -> Option<&'static str> {
    let mut fields = line.split_ascii_whitespace();
    let state = fields.next()?;
    let registered = fields.next()?.parse::<i64>().ok()?;
    let observed = fields.next()?.parse::<i64>().ok()?;
    let result = fields.next()?.parse::<u32>().ok()?;
    let status = fields.next()?;
    if registered < 0
        || observed < 0
        || fields.next().is_some()
        || !matches!(state, "ready" | "ready-insensitive" | "other")
        || !matches!(status, "passed" | "failed" | "absent")
    {
        return None;
    }
    Some(if state == "other" {
        "wait"
    } else if state != "ready" || observed <= registered {
        if result == 0 { "wait" } else { "early" }
    } else {
        match (status, result) {
            ("absent", 0) => "missing",
            ("absent", _) => "early",
            ("passed", 1..) => "nonzero",
            _ => "collect",
        }
    })
}

fn vm_id(vm: &str) -> bool {
    vm.len() == 36
        && vm.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
        && vm != "00000000-0000-0000-0000-000000000000"
}

fn supported_version(version: &str) -> bool {
    let components: Option<Vec<_>> = version
        .split('.')
        .map(|s| {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse::<i32>().ok()
        })
        .collect();
    components.is_some_and(|v| (2..=4).contains(&v.len()) && (v[0], v[1]) >= (7, 4))
}

fn frame(input: &mut impl std::io::BufRead) -> Result<String, &'static str> {
    use std::io::{BufRead, Read};
    let mut line = String::new();
    input
        .take(256)
        .read_line(&mut line)
        .map_err(|_| "Cannot read controller event.")?;
    if line.pop() != Some('\n') || !line.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err("Invalid or incomplete controller event.");
    }
    Ok(line)
}

fn send(output: &mut impl std::io::Write, line: &str) -> Result<(), &'static str> {
    writeln!(output, "{line}")
        .and_then(|()| output.flush())
        .map_err(|_| "Cannot send controller action.")
}

// One transaction, in order. The adapter retains the live PSSession, Windows
// handles and paths. No endpoint-provided strings become command fragments.
fn control_core(
    args: &[String],
    input: &mut impl std::io::BufRead,
    output: &mut impl std::io::Write,
) -> Result<(), &'static str> {
    let [alias, expected_vm, timeout, profile] = args else {
        return Err("Missing controller binding.");
    };
    if !ssh_alias(alias)
        || (expected_vm != "-" && !vm_id(expected_vm))
        || !timeout
            .parse::<u16>()
            .is_ok_and(|n| (10..=1800).contains(&n))
        || !matches!(profile.as_str(), "v1" | "v2")
    {
        return Err("Invalid controller binding.");
    }

    let request = frame(input)?;
    let fields: Vec<_> = request.split(' ').collect();
    let ["connect", host, version] = fields.as_slice() else {
        return Err("Expected SSH session request.");
    };
    if *host != alias || !supported_version(version) {
        return Err("SSH host or PowerShell version mismatch.");
    }
    send(output, &format!("connect {alias} yes yes no"))?;

    let endpoint = frame(input)?;
    let fields: Vec<_> = endpoint.split(' ').collect();
    let ["endpoint", "Win32NT", version, "admin", vm] = fields.as_slice() else {
        return Err("Unexpected Windows endpoint.");
    };
    if !supported_version(version)
        || (expected_vm != "-" && *vm != expected_vm)
        || !(vm_id(vm) || (*vm == "-" && profile == "v1" && expected_vm == "-"))
    {
        return Err("Guest identity or PowerShell version mismatch.");
    }
    send(output, "stage")?;

    const SUITE_SECONDS: u64 = 2400;
    let schedule = frame(input)?;
    let fields: Vec<_> = schedule.split(' ').collect();
    let ["schedule", name, session, seconds, suite, lane] = fields.as_slice() else {
        return Err("Expected native task request.");
    };
    let session = session
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or("Invalid desktop session.")?;
    if !name
        .strip_prefix("DarkReNamerTests-")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9'|b'a'..=b'f')))
        || *suite != SUITE_SECONDS.to_string()
        || *seconds != timeout
        || *lane != profile
    {
        return Err("Native task binding mismatch.");
    }
    // The four paths are substituted as data in the guest before its existing
    // trusted-root rewrite and registration checks. Keep register/start atomic.
    let suffix = if profile == "v2" {
        " -AcceptanceProfileId vm-automated-v2-owned-resources"
    } else {
        ""
    };
    let limit = SUITE_SECONDS + 60;
    let action = format!(
        r#"schedule {limit} -NoProfile -NonInteractive -WindowStyle Normal -File "{{0}}" -BundleRoot "{{1}}" -ExpectedSessionId {session} -TestTimeoutSeconds {timeout} -OutputRoot "{{2}}" -RuntimeRoot "{{3}}"{suffix}"#
    );
    send(output, &action)?;

    let running = frame(input)?;
    let registered = running
        .strip_prefix(&format!("running {name} "))
        .filter(|s| s.parse::<i64>().is_ok_and(|n| n >= 0))
        .ok_or("Task registration mismatch.")?;
    let started = std::time::Instant::now();
    send(output, "poll")?;
    loop {
        let sample = frame(input)?;
        if sample.split_ascii_whitespace().nth(1) != Some(registered) {
            return Err("Task registration changed.");
        }
        let verdict = decision(&sample).ok_or("Invalid task sample.")?;
        if verdict == "wait" && started.elapsed().as_secs() >= SUITE_SECONDS {
            send(output, "timeout")?;
            return Err("VM test suite timed out.");
        }
        send(output, verdict)?;
        match verdict {
            "wait" => {}
            "collect" => break,
            _ => return Err("Native task failed."),
        }
    }
    if frame(input)? != format!("closed {name}") {
        return Err("Missing task and session closure.");
    }
    send(output, "done")
}

fn command(args: &[String]) -> Result<Command, &'static str> {
    if let [mode, rest @ ..] = args
        && mode == "ssh-core"
    {
        return ssh_core(rest);
    }
    let mut cmd = Command::new(POWERSHELL);
    cmd.current_dir("/mnt/c")
        .args([
            "-WindowStyle",
            "Hidden",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-Command",
        ])
        .arg(script(args)?);
    Ok(cmd)
}

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [mode, rest @ ..] = args.as_slice()
        && mode == "control-core"
    {
        return match control_core(
            rest,
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(reason) => {
                eprintln!("{reason}");
                ExitCode::FAILURE
            }
        };
    }
    match command(&args) {
        Ok(mut cmd) => {
            // Keep the caller's exact PID, pipe and timeout ownership across WSL interop.
            use std::os::unix::process::CommandExt;
            eprintln!("Could not run host controller: {}", cmd.exec());
            ExitCode::FAILURE
        }
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(input: &[&str]) -> Result<String, &'static str> {
        script(&input.iter().map(|v| v.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn control_requires_one_bound_session_task_and_closure() {
        let task = "DarkReNamerTests-0123456789abcdef0123456789abcdef";
        let vm = "aaaaaaaa-bbbb-cccc-dddd-000000000001";
        let args = ["vm", vm, "300", "v2"].map(String::from);
        let events = format!(
            "connect vm 7.4
endpoint Win32NT 7.4.2 admin {vm}
schedule {task} 7 300 2400 v2
running {task} 11
ready 11 11 0 passed
ready 11 12 0 passed
closed {task}\n"
        );
        let mut out = Vec::new();
        control_core(&args, &mut events.as_bytes(), &mut out).unwrap();
        let actions = String::from_utf8(out).unwrap();
        let lines: Vec<_> = actions.lines().collect();
        assert_eq!(&lines[..2], ["connect vm yes yes no", "stage"]);
        assert!(lines[2].starts_with("schedule 2460 -NoProfile "));
        assert!(lines[2].contains("-ExpectedSessionId 7 -TestTimeoutSeconds 300"));
        assert!(lines[2].ends_with("-AcceptanceProfileId vm-automated-v2-owned-resources"));
        assert_eq!(&lines[3..], ["poll", "wait", "collect", "done"]);
        for bad in [
            events.replace("connect vm", "connect other"),
            events.replace("7.4.2", "7.3.9"),
            events.replace("admin", "user"),
            events.replace(vm, "-"),
            events.replace(vm, &vm.to_ascii_uppercase()),
            events.replace("300 2400", "301 2400"),
            events.replace("2400 v2", "2400 v1"),
            events.replace("running Dark", "running X"),
            events.replace("ready 11 12", "ready 9 12"),
            events.replace("closed Dark", "closed X"),
            events.split("closed").next().unwrap().to_owned(),
        ] {
            let mut out = Vec::new();
            assert!(control_core(&args, &mut bad.as_bytes(), &mut out).is_err());
            assert!(!out.ends_with(b"done\n"));
        }
    }

    #[test]
    fn only_a_fresh_ready_task_can_be_collected() {
        for (line, verdict) in [
            ("other 1 2 1 passed", "wait"),
            ("ready-insensitive 1 2 1 failed", "early"),
            ("ready 1 0 0 passed", "wait"),
            ("ready 1 1 0 failed", "wait"),
            ("ready 1 1 4294967295 absent", "early"),
            ("ready 1 2 0 absent", "missing"),
            ("ready 1 2 1 absent", "early"),
            ("ready 1 2 1 passed", "nonzero"),
            ("ready 1 2 0 passed", "collect"),
            ("ready 1 2 4294967295 failed", "collect"),
        ] {
            assert_eq!(decision(line), Some(verdict), "{line}");
        }
        for line in [
            "other -1 0 0 passed",
            "ready 0 -1 0 passed",
            "ready 0 1 4294967296 failed",
            "ready 0 1 -1 passed",
            "ready 0 1 0 passed extra",
            "other 0 1 0",
            "forged 1 2 0 passed",
            "ready 1 2 0 bogus",
        ] {
            assert_eq!(decision(line), None, "{line}");
        }
    }

    #[test]
    fn ssh_dispatch_binds_the_fixed_core_script() {
        let hash = "b".repeat(64);
        let args = [
            "/usr/bin/pwsh",
            "vm",
            "300",
            &hash,
            &hash,
            "S-1-5-21-1-2-3-1001",
            "10000000-0000-0000-0000-000000000000",
            "3",
            "4",
        ]
        .map(String::from);
        let cmd = ssh_core(&args).unwrap();
        let root = std::env::current_dir().unwrap();
        assert_eq!(cmd.get_program(), "/usr/bin/pwsh");
        assert!(cmd.get_args().eq([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-File",
            root.join("run-windows-vm-tests.ps1").to_str().unwrap(),
            "-BundleRoot",
            root.to_str().unwrap(),
            "-SshHost",
            "vm",
            "-TestTimeoutSeconds",
            "300",
            "-ExpectedBundleManifestSha256",
            &hash,
            "-TaskKind",
            "core",
            "-AcceptanceProfileId",
            "vm-automated-v2-owned-resources",
            "-AcceptanceProfileSha256",
            &hash,
            "-ExpectedDesktopSid",
            &args[5],
            "-ExpectedGuestVmId",
            &args[6],
            "-NativePollRead",
            "3",
            "-NativePollWrite",
            "4"
        ]));
        for (index, value) in [
            (0, "pwsh"),
            (1, "-File"),
            (2, "9"),
            (3, ""),
            (4, "abc"),
            (5, "S-1-5"),
            (6, "00000000-0000-0000-0000-000000000000"),
            (7, "2"),
            (8, "3"),
        ] {
            let mut bad = args.clone();
            bad[index] = value.to_owned();
            assert!(ssh_core(&bad).is_err());
        }
        assert!(ssh_core(&args[..8]).is_err());
    }

    #[test]
    fn only_typed_operations_are_admitted() {
        for bad in [
            &["other", "", "ssh", "test", "100"][..],
            &["start", "", "ssh", "-option", "100"],
            &["start", "", "ssh", "other host", "100"],
            &["start", "", "vm", "", "100"],
            &["start", "", "vm", "vm", "110"],
            &["start", "", "vm", "vm", "100", "900"],
            &["start", "", "vm", "vm", "100", "799", "600"],
            &["start", "", "vm", "vm", "100", "8192", "4321"],
            &["stop", "", r"C:\tmp\lease", "wrong"],
            &["stop", "", "relative", "0123456789abcdef0123456789abcdef"],
            &[
                "stop",
                "",
                r"C:\tmp\lease",
                "0123456789abcdef0123456789abcdef",
                "extra",
            ],
        ] {
            assert!(plan(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn host_values_preserve_ordinary_and_typographic_quotes() {
        let helper = r"C:\도구\O'Brien’s.ps1";
        let quoted = r"('C:\도구\O''Brien' + [char]8217 + 's.ps1')";
        let start = plan(&["start", helper, "vm", "‘VM’", "125"]).expect("valid start");
        assert_eq!(
            start,
            format!(
                "{PRELUDE}& {quoted} -Action Start -ExpectedVmName ('' + [char]8216 + 'VM' + [char]8217 + '') -ScalePercent 125"
            )
        );
        let id = "0123456789abcdef0123456789abcdef";
        let stop = plan(&["stop", helper, r"C:\임시\a‚b‛", id]).expect("valid stop");
        assert_eq!(
            stop,
            format!(
                r"{PRELUDE}& {quoted} -Action Stop -LeasePath ('C:\임시\a' + [char]8218 + 'b' + [char]8219 + '') -LeaseId '{id}'"
            )
        );
    }

    #[test]
    fn fixed_host_and_policy() {
        let args = ["start", "", "ssh", "test-vm", "200"].map(String::from);
        let cmd = command(&args).expect("valid host invocation");
        assert_eq!(cmd.get_program(), POWERSHELL);
        assert_eq!(cmd.get_current_dir(), Some(std::path::Path::new("/mnt/c")));
        let expected = format!(
            "{PRELUDE}& {DEFAULT_HELPER} -Action Start -ExpectedSshHost 'test-vm' -ScalePercent 200"
        );
        assert!(cmd.get_args().eq([
            "-WindowStyle",
            "Hidden",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-Command",
            &expected
        ]));
    }
}
