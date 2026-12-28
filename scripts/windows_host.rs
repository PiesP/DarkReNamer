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

struct HostOptions<'a>(std::collections::BTreeMap<&'a str, &'a str>);

impl<'a> HostOptions<'a> {
    fn parse(args: &'a [String]) -> Result<Self, &'static str> {
        let mut options = std::collections::BTreeMap::new();
        let (pairs, remainder) = args.as_chunks::<2>();
        for pair in pairs {
            if !pair[0].starts_with("--")
                || options.insert(pair[0].as_str(), pair[1].as_str()).is_some()
            {
                return Err("Invalid or repeated host option.");
            }
        }
        if !remainder.is_empty() {
            return Err("Missing host option value.");
        }
        Ok(Self(options))
    }

    fn take(&mut self, name: &str) -> Option<&'a str> {
        self.0.remove(name)
    }

    fn finish(self) -> Result<(), &'static str> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("Unexpected host option.")
        }
    }

    fn scale(&mut self) -> Result<&'a str, &'static str> {
        match self.take("--desktop-scale") {
            Some(scale @ ("100" | "125" | "150" | "175" | "200" | "250" | "300")) => Ok(scale),
            _ => Err("Invalid desktop scale."),
        }
    }

    fn geometry(&mut self) -> Result<Option<(u16, u16)>, &'static str> {
        match (self.take("--desktop-width"), self.take("--desktop-height")) {
            (None, None) => Ok(None),
            (Some(w), Some(h)) => match (w.parse(), h.parse()) {
                (Ok(width @ 800..=8192), Ok(height @ 600..=4320)) => Ok(Some((width, height))),
                _ => Err("Invalid desktop geometry."),
            },
            _ => Err("Incomplete desktop geometry."),
        }
    }

    fn lease_id(&mut self) -> Result<&'a str, &'static str> {
        self.take("--lease-id")
            .filter(|id| {
                id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or("Invalid desktop lease.")
    }
}

fn desktop_script(args: &[String]) -> Result<String, &'static str> {
    let [action, rest @ ..] = args else {
        return Err("Missing desktop action.");
    };
    let mut options = HostOptions::parse(rest)?;
    let helper = options
        .take("--desktop-helper")
        .filter(|path| !path.is_empty())
        .map_or_else(|| DEFAULT_HELPER.to_owned(), literal);
    let action_arguments = match action.as_str() {
        "desktop-start" => {
            let (selector, name) = match (options.take("--ssh-host"), options.take("--vm-name")) {
                (Some(name), None) if ssh_alias(name) => ("-ExpectedSshHost", name),
                (None, Some(name)) if !name.is_empty() => ("-ExpectedVmName", name),
                _ => return Err("Invalid desktop selector."),
            };
            let scale = options.scale()?;
            let dimensions = options
                .geometry()?
                .map_or_else(String::new, |(width, height)| {
                    format!(" -DesktopWidth {width} -DesktopHeight {height}")
                });
            format!(
                "Start {selector} {} -ScalePercent {scale}{dimensions}",
                literal(name)
            )
        }
        "desktop-stop" => {
            let path = options
                .take("--lease-path")
                .filter(|path| {
                    matches!(
                        path.as_bytes(),
                        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', _, ..]
                    ) && !path.contains(['\r', '\n'])
                })
                .ok_or("Invalid desktop lease.")?;
            let id = options.lease_id()?;
            format!("Stop -LeasePath {} -LeaseId {}", literal(path), literal(id))
        }
        _ => return Err("Unexpected desktop action."),
    };
    options.finish()?;
    Ok(format!("{PRELUDE}& {helper} -Action {action_arguments}"))
}

fn uuid_v4_hex() -> std::io::Result<String> {
    use std::fmt::Write as _;
    use std::io::Read as _;

    let mut random = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    random[6] = (random[6] & 0x0f) | 0x40;
    random[8] = (random[8] & 0x3f) | 0x80;
    let mut hex = String::with_capacity(32);
    for byte in random {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(hex)
}

fn cleanup_handshake(args: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    let mut options = HostOptions::parse(args)?;
    let lease_id = options.lease_id()?;
    let sid = options
        .take("--sid")
        .filter(|s| valid_runner_sid(s))
        .ok_or("Invalid desktop SID.")?;
    options.finish()?;
    let nonce = uuid_v4_hex()?;
    Ok(format!(
        r#"{{"nonce":"{nonce}","lease_id":"{lease_id}","sid":"{sid}"}}"#
    ))
}

fn desktop_lease_document(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write as _;

    let mut options = HostOptions::parse(args)?;
    let root = options
        .take("--evidence-root")
        .filter(|path| !path.is_empty())
        .ok_or("Missing desktop evidence root.")?;
    let lease_id = options.lease_id()?;
    let scale = options.scale()?;
    let (width, height) = options.geometry()?.map_or_else(
        || ("null".to_owned(), "null".to_owned()),
        |(width, height)| (width.to_string(), height.to_string()),
    );
    let stop_status = options
        .take("--stop-status")
        .filter(|s| matches!(*s, "stopped" | "failed"))
        .ok_or("Invalid desktop stop status.")?;
    let expected_dpi = options
        .take("--expected-dpi")
        .ok_or("Missing desktop DPI.")?
        .parse::<u32>()?;
    options.finish()?;
    let cleanup = stop_status == "stopped";
    let document = format!(
        r#"{{
  "schema_version": 1,
  "mode": "managed-rdp",
  "lease_id": "{lease_id}",
  "requested_scale": {scale},
  "requested_width": {width},
  "requested_height": {height},
  "expected_dpi": {expected_dpi},
  "start_status": "ready",
  "stop_status": "{stop_status}",
  "cleanup_observed": {cleanup}
}}
"#
    );
    let root = std::path::Path::new(root);
    let destination = root.join("desktop-lease.json");
    let temporary = root.join(format!("desktop-lease.json.new-{}", uuid_v4_hex()?));
    let mut open = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = open.write_all(document.as_bytes());
    drop(open);
    let published = written.and_then(|()| std::fs::rename(&temporary, destination));
    if published.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    published?;
    Ok(())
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

fn valid_runner_sid(sid: &str) -> bool {
    let parts: Vec<_> = sid.split('-').collect();
    parts.len() == 8
        && parts[..4] == ["S", "1", "5", "21"]
        && parts[4..]
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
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
    if !std::path::Path::new(pwsh).is_absolute()
        || !ssh_alias(alias)
        || !(10..=1800).contains(&timeout)
        || !digest(manifest)
        || (!profile.is_empty() && !digest(profile))
        || read == write
        || !valid_runner_sid(sid)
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
    let ["endpoint", "Win32NT", version, "admin", vm, channel] = fields.as_slice() else {
        return Err("Unexpected Windows endpoint.");
    };
    if !vm_id(channel)
        || !supported_version(version)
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

    // Bind registration and retirement to this exact open runspace.
    // The guest independently checks the plan and the registered COM object.
    let registration = frame(input)?;
    let fields: Vec<_> = registration.split(' ').collect();
    let ["register", connection, task, sid] = fields.as_slice() else {
        return Err("Expected native registration request.");
    };
    if connection != channel || task != name || !valid_runner_sid(sid) || sid.len() > 64 {
        return Err("Registration identity changed.");
    }
    // TASK_CREATE | TASK_DONT_ADD_PRINCIPAL_ACE, interactive token,
    // highest run level, single executable action and protected DACL.
    let descriptor = format!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x20089;;;{sid})(A;;0;;;OW)");
    send(
        output,
        &format!("create {name} {sid} 18 3 1 0 {descriptor}"),
    )?;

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
    if frame(input)? != format!("release {channel} {name} {registered}") {
        return Err("Task retirement binding changed.");
    }
    send(output, &format!("unregister {name}"))?;
    if frame(input)? != format!("removed {channel} {name}") {
        return Err("Missing task removal receipt.");
    }
    send(output, &format!("disconnect {channel}"))?;
    if frame(input)? != format!("closed {channel} {name}") {
        return Err("Missing task and session closure.");
    }
    send(output, "done")
}

fn direct_core(args: &[String]) -> Result<String, &'static str> {
    let mut options = HostOptions::parse(args)?;
    let root = options
        .take("--bundle-root")
        .filter(|path| {
            matches!(
                path.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', _, ..]
            ) && !path.contains(['\r', '\n'])
        })
        .ok_or("Invalid Direct bundle root.")?;
    let vm = options
        .take("--vm-name")
        .filter(|v| !v.is_empty())
        .ok_or("Missing Direct VM.")?;
    let helper = options
        .take("--credential-helper")
        .filter(|v| !v.is_empty())
        .ok_or("Missing credential helper.")?;
    let timeout = options
        .take("--test-timeout-seconds")
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|v| (10..=1800).contains(v))
        .ok_or("Invalid test timeout.")?;
    let sid = options
        .take("--expected-desktop-sid")
        .filter(|v| valid_runner_sid(v))
        .ok_or("Invalid desktop SID.")?;
    let manifest = options
        .take("--manifest")
        .filter(|v| digest(v))
        .ok_or("Invalid manifest digest.")?;
    let expected = match options.take("--expected-vm-id") {
        Some(id) if vm_id(id) => Some(literal(id)),
        None => None,
        _ => return Err("Invalid VM identity."),
    };
    let profile = match options.take("--profile-sha256") {
        Some(hash) if digest(hash) => format!(
            " -AcceptanceProfileId 'vm-automated-v2-owned-resources' -AcceptanceProfileSha256 '{}'",
            hash
        ),
        None => String::new(),
        _ => return Err("Invalid profile digest."),
    };
    options.finish()?;
    let script = literal(&format!(r"{root}\run-windows-vm-tests.ps1"));
    let host_id = expected
        .as_ref()
        .map_or_else(String::new, |id| format!(" -ExpectedVmId {id}"));
    let guest_id = expected.map_or_else(String::new, |id| format!(" -ExpectedGuestVmId {id}"));
    Ok(format!(
        "{PRELUDE}& {script} -BundleRoot {} -VmName {} -CredentialHelper {}{host_id} -TestTimeoutSeconds {timeout} -TaskKind 'core'{profile} -ExpectedDesktopSid '{sid}'{guest_id} -ExpectedBundleManifestSha256 '{manifest}'",
        literal(root),
        literal(vm),
        literal(helper)
    ))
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
        .arg(match args {
            [mode, rest @ ..] if mode == "direct-core" => direct_core(rest)?,
            _ => desktop_script(args)?,
        });
    Ok(cmd)
}

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let local = match args.as_slice() {
        [mode, rest @ ..] if mode == "desktop-lease" => Some(desktop_lease_document(rest)),
        [mode, rest @ ..] if mode == "cleanup-handshake" => {
            Some(cleanup_handshake(rest).and_then(|json| {
                use std::io::Write as _;
                std::io::stdout().lock().write_all(json.as_bytes())?;
                Ok(())
            }))
        }
        _ => None,
    };
    if let Some(result) = local {
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(reason) => {
                eprintln!("{reason}");
                ExitCode::FAILURE
            }
        };
    }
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
        desktop_script(&input.iter().map(|v| v.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn control_requires_one_bound_session_task_and_closure() {
        let task = "DarkReNamerTests-0123456789abcdef0123456789abcdef";
        let vm = "aaaaaaaa-bbbb-cccc-dddd-000000000001";
        let args = ["vm", vm, "300", "v2"].map(String::from);
        let events = format!(
            "connect vm 7.4
endpoint Win32NT 7.4.2 admin {vm} {vm}
schedule {task} 7 300 2400 v2
register {vm} {task} S-1-5-21-1-2-3-1001
running {task} 11
ready 11 11 0 passed
ready 11 12 0 passed
release {vm} {task} 11
removed {vm} {task}
closed {vm} {task}\n"
        );
        let mut out = Vec::new();
        control_core(&args, &mut events.as_bytes(), &mut out).unwrap();
        let actions = String::from_utf8(out).unwrap();
        let lines: Vec<_> = actions.lines().collect();
        assert_eq!(&lines[..2], ["connect vm yes yes no", "stage"]);
        assert!(lines[2].starts_with("schedule 2460 -NoProfile "));
        assert!(lines[2].contains("-ExpectedSessionId 7 -TestTimeoutSeconds 300"));
        assert!(lines[2].ends_with("-AcceptanceProfileId vm-automated-v2-owned-resources"));
        assert_eq!(
            lines[3],
            format!(
                "create {task} S-1-5-21-1-2-3-1001 18 3 1 0 D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x20089;;;S-1-5-21-1-2-3-1001)(A;;0;;;OW)"
            )
        );
        assert_eq!(&lines[4..7], ["poll", "wait", "collect"]);
        assert_eq!(lines[7], format!("unregister {task}"));
        assert_eq!(lines[8], format!("disconnect {vm}"));
        assert_eq!(lines[9], "done");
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
            events.replace("register a", "register b"),
            events.replace("S-1-5-21", "S-1-5-32"),
            events.replace("release a", "release b"),
            events.replace("removed a", "removed b"),
            events.replace("closed a", "closed b"),
            events.replace(
                &format!("{task} 11\nremoved"),
                &format!("{task} 12\nremoved"),
            ),
            events.split("release ").next().unwrap().to_owned(),
            events.split("removed ").next().unwrap().to_owned(),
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
    fn direct_uses_the_fixed_vm_script_and_binds_both_identities() {
        let sha = "c".repeat(64);
        let id = "aaaaaaaa-bbbb-cccc-dddd-000000000001";
        let args = [
            "--vm-name",
            "VM's 이름",
            "--credential-helper",
            r"C:\my helper.ps1",
            "--bundle-root",
            r"C:\user's evidence",
            "--expected-desktop-sid",
            "S-1-5-21-1-2-3-4",
            "--manifest",
            &sha,
            "--test-timeout-seconds",
            "300",
            "--expected-vm-id",
            id,
            "--profile-sha256",
            &sha,
        ]
        .map(String::from);
        let script = direct_core(&args).unwrap();
        assert_eq!(
            script,
            format!(
                r#"{PRELUDE}& 'C:\user''s evidence\run-windows-vm-tests.ps1' -BundleRoot 'C:\user''s evidence' -VmName 'VM''s 이름' -CredentialHelper 'C:\my helper.ps1' -ExpectedVmId '{id}' -TestTimeoutSeconds 300 -TaskKind 'core' -AcceptanceProfileId 'vm-automated-v2-owned-resources' -AcceptanceProfileSha256 '{sha}' -ExpectedDesktopSid 'S-1-5-21-1-2-3-4' -ExpectedGuestVmId '{id}' -ExpectedBundleManifestSha256 '{sha}'"#
            )
        );
        let unbound = direct_core(&args[..12]).unwrap();
        assert!(!unbound.contains("VmId") && !unbound.contains("ProfileId"));
        for (index, bad) in [
            (1, ""),
            (3, ""),
            (5, r"\\wsl.localhost\Debian"),
            (7, "unknown"),
            (9, "not-a-digest"),
            (11, "9"),
            (13, "other"),
            (15, ""),
        ] {
            let mut changed = args.clone();
            changed[index] = bad.to_owned();
            assert!(direct_core(&changed).is_err());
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
        let start =
            |selector, name, scale| ["desktop-start", selector, name, "--desktop-scale", scale];
        for bad in [
            &["other", "--ssh-host", "test", "--desktop-scale", "100"][..],
            &start("--ssh-host", "-option", "100"),
            &start("--ssh-host", "other host", "100"),
            &start("--vm-name", "", "100"),
            &start("--vm-name", "vm", "110"),
        ] {
            assert!(plan(bad).is_err(), "{bad:?}");
        }
        let valid = start("--vm-name", "vm", "100");
        let mut extra = valid.to_vec();
        for options in [
            &["--desktop-width", "900"][..],
            &["--desktop-width", "799", "--desktop-height", "600"],
            &["--desktop-width", "8192", "--desktop-height", "4321"],
            &["--desktop-scale", "100"],
            &["--ssh-host", "second"],
            &["--command", "unexpected"],
        ] {
            extra.extend(options);
            assert!(plan(&extra).is_err(), "{extra:?}");
            extra.truncate(valid.len());
        }
        let id = "0123456789abcdef0123456789abcdef";
        assert!(
            plan(&[
                "desktop-stop",
                "--lease-path",
                r"C:\tmp\lease",
                "--lease-id",
                id
            ])
            .is_ok()
        );
        assert!(plan(&["desktop-stop", "--lease-path", "relative", "--lease-id", id]).is_err());
        assert!(
            plan(&[
                "desktop-stop",
                "--lease-path",
                r"C:\tmp\lease",
                "--lease-id",
                "wrong"
            ])
            .is_err()
        );
    }

    #[test]
    fn host_values_preserve_ordinary_and_typographic_quotes() {
        let helper = r"C:\도구\O'Brien’s.ps1";
        let quoted = r"('C:\도구\O''Brien' + [char]8217 + 's.ps1')";
        let start = plan(&[
            "desktop-start",
            "--desktop-helper",
            helper,
            "--vm-name",
            "‘VM’",
            "--desktop-scale",
            "125",
        ])
        .expect("valid start");
        assert_eq!(
            start,
            format!(
                "{PRELUDE}& {quoted} -Action Start -ExpectedVmName ('' + [char]8216 + 'VM' + [char]8217 + '') -ScalePercent 125"
            )
        );
        let id = "0123456789abcdef0123456789abcdef";
        let stop = plan(&[
            "desktop-stop",
            "--desktop-helper",
            helper,
            "--lease-path",
            r"C:\임시\a‚b‛",
            "--lease-id",
            id,
        ])
        .expect("valid stop");
        assert_eq!(
            stop,
            format!(
                r"{PRELUDE}& {quoted} -Action Stop -LeasePath ('C:\임시\a' + [char]8218 + 'b' + [char]8219 + '') -LeaseId '{id}'"
            )
        );
    }

    #[test]
    fn fixed_host_and_policy() {
        let args = [
            "desktop-start",
            "--ssh-host",
            "test-vm",
            "--desktop-scale",
            "200",
        ]
        .map(String::from);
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
