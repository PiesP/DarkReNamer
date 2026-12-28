//! WSL entry point for the two operations of the locally provisioned RDP helper.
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
                "ssh"
                    if (1..=128).contains(&name.len())
                        && name.as_bytes()[0].is_ascii_alphanumeric()
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) =>
                {
                    "-ExpectedSshHost"
                }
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

fn command(args: &[String]) -> Result<Command, &'static str> {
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
    match command(&args) {
        Ok(mut cmd) => {
            // Keep the caller's exact PID, pipe and timeout ownership across WSL interop.
            use std::os::unix::process::CommandExt;
            eprintln!("Could not run Windows desktop helper: {}", cmd.exec());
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
