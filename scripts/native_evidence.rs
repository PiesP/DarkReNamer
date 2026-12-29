//! Validate native Windows libtest output and screenshot evidence on the host.
//! Child crash tests can print their own (filtered) summaries before the parent.
#![forbid(unsafe_code)]

mod crc32;
use std::io::{self, Read};
use std::process::ExitCode;

const LIMIT: u64 = 4 * 1024 * 1024;
const MISSING: &str = "Rust test stdout must contain a test result summary.";
const MALFORMED: &str = "Invalid final Rust test summary.";
const FILTERED: &str = "The final Rust test harness must not filter tests.";
const EMPTY: &str = "A non-main Rust test harness reported zero tests.";

#[derive(Debug, PartialEq)]
struct Summary {
    outcome: &'static str,
    passed: i32,
    failed: i32,
    ignored: i32,
}

fn decimal<'a>(input: &mut &'a str, suffix: &str) -> Result<&'a str, &'static str> {
    let (digits, rest) = input.split_once(suffix).ok_or(MALFORMED)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MALFORMED);
    }
    *input = rest;
    Ok(digits)
}

fn parse(bytes: &[u8], main: bool) -> Result<Summary, &'static str> {
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
    // Match complete records first. An overflowing final count is a hard
    // error, not a reason to fall back to an earlier child result.
    let (outcome, fields) = text
        .split('\n')
        .rev()
        .find_map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let line = line.strip_prefix("test result: ")?;
            let (outcome, mut line) = line.split_once(". ")?;
            let outcome = match outcome {
                "ok" => "ok",
                "FAILED" => "FAILED",
                _ => return None,
            };
            let passed = decimal(&mut line, " passed; ").ok()?;
            let failed = decimal(&mut line, " failed; ").ok()?;
            let ignored = decimal(&mut line, " ignored; ").ok()?;
            decimal(&mut line, " measured; ").ok()?;
            let filtered = decimal(&mut line, " filtered out;").ok()?;
            (!line.contains('\r')).then_some((outcome, [passed, failed, ignored, filtered]))
        })
        .ok_or(MISSING)?;
    let [passed, failed, ignored, filtered] =
        fields.map(|field| field.parse::<i32>().map_err(|_| MALFORMED));
    let (passed, failed, ignored, filtered) = (passed?, failed?, ignored?, filtered?);
    if filtered != 0 {
        return Err(FILTERED);
    }
    if !main && passed == 0 && failed == 0 && ignored == 0 {
        return Err(EMPTY);
    }
    Ok(Summary {
        outcome,
        passed,
        failed,
        ignored,
    })
}

// Only validate the native screenshot envelope here. Pixel-level profiles
// separately own DEFLATE decoding, filtering and visual assertions.
const BAD_PNG: &str = "Language capture has an invalid PNG structure.";
const BAD_SIZE: &str = "Language capture PNG dimensions differ from the recorded window.";

fn png(data: &[u8]) -> Result<(u32, u32), &'static str> {
    let mut rest = data.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or(BAD_PNG)?;
    let mut dimensions = None;
    let mut started = false;
    let mut has_data = false;
    let mut ended = false;
    for index in 0..4096 {
        let (length, body) = rest.split_first_chunk::<4>().ok_or(BAD_PNG)?;
        let size = u32::from_be_bytes(*length) as usize;
        let (part, tail) = body
            .split_at_checked(size.checked_add(4).ok_or(BAD_PNG)?)
            .ok_or(BAD_PNG)?;
        let (crc, tail) = tail.split_first_chunk::<4>().ok_or(BAD_PNG)?;
        if crc32::crc32(part) != u32::from_be_bytes(*crc) {
            return Err(BAD_PNG);
        }
        let (kind, payload) = part.split_at(4);
        if !kind.iter().all(u8::is_ascii_alphabetic) || !kind[2].is_ascii_uppercase() {
            return Err(BAD_PNG);
        }
        match kind {
            b"IHDR" if index == 0 && size == 13 => {
                if payload[8] != 8 || !matches!(payload[9], 2 | 6) || payload[10..] != [0; 3] {
                    return Err(BAD_PNG);
                }
                let width = u32::from_be_bytes(payload[..4].try_into().map_err(|_| BAD_PNG)?);
                let height = u32::from_be_bytes(payload[4..8].try_into().map_err(|_| BAD_PNG)?);
                if !(1..=16384).contains(&width)
                    || !(1..=16384).contains(&height)
                    || width * height > 100_000_000
                {
                    return Err(BAD_SIZE);
                }
                dimensions = Some((width, height));
            }
            b"IDAT" if dimensions.is_some() && !ended => {
                started = true;
                has_data |= size > 0;
            }
            b"IEND" if size == 0 && has_data && tail.is_empty() => {
                return dimensions.ok_or(BAD_PNG);
            }
            b"tRNS" => return Err(BAD_PNG),
            _ if dimensions.is_some() && kind[0].is_ascii_lowercase() => {
                ended |= started;
            }
            _ => return Err(BAD_PNG),
        }
        rest = tail;
    }
    Err(BAD_PNG)
}

// The GUI producer supplies a little-endian width and a row-major RGBA crop.
// The offline verifier independently decodes the original PNG and measures it.
fn ink(data: &[u8]) -> Result<String, &'static str> {
    const BAD: &str = "Invalid native label crop.";
    let (width, rgba) = data.split_first_chunk::<4>().ok_or(BAD)?;
    let width = u32::from_le_bytes(*width) as usize;
    if !(1..=8192).contains(&width)
        || rgba.is_empty()
        || !rgba.len().is_multiple_of(width * 4)
        || rgba.len() / (width * 4) > 8192
    {
        return Err(BAD);
    }
    let (mut left, mut top, mut right, mut bottom, mut count) = (width, 8192, 0, 0, 0usize);
    for (i, &[r, g, b, alpha]) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if alpha != 255 {
            return Err("Raster proof requires an opaque screenshot.");
        }
        if r.max(g).max(b) < 120 {
            let (x, y) = (i % width, i / width);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = y;
            count += 1;
        }
    }
    if count == 0 {
        return Err("Native label crop contains no fixed-threshold ink.");
    }
    Ok(format!(
        "{left} {top} {} {} {count}",
        right - left + 1,
        bottom - top + 1
    ))
}

fn verify(input: impl Read, mode: &str) -> Result<String, &'static str> {
    let limit = match mode {
        "ink" => 128 * 1024 * 1024 + 4,
        "png" => 128 * 1024 * 1024,
        "language" => 8 * 1024 * 1024,
        "main" | "suite" => LIMIT,
        _ => return Err("Unknown native evidence kind."),
    };
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read native evidence.")?;
    if bytes.len() as u64 > limit {
        return Err("VM test output exceeds its size bound.");
    }
    if mode == "ink" {
        ink(&bytes)
    } else if matches!(mode, "main" | "suite") {
        let s = parse(&bytes, mode == "main")?;
        Ok(format!(
            "{} {} {} {} 0",
            s.outcome, s.passed, s.failed, s.ignored
        ))
    } else {
        let (width, height) = png(&bytes)?;
        Ok(format!("{width} {height}"))
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(mode) = args.next() else {
        return ExitCode::from(2);
    };
    if args.next().is_some() {
        return ExitCode::from(2);
    }
    match verify(io::stdin().lock(), mode.to_str().unwrap_or_default()) {
        Ok(response) => {
            println!("{response}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;";

    #[test]
    fn label_crop_is_opaque_rectangular_and_strictly_below_threshold() {
        let mut data = vec![
            2, 0, 0, 0, 0, 120, 0, 255, 119, 119, 119, 255, 0, 0, 120, 255, 0, 0, 0, 255,
        ];
        assert_eq!(verify(&data[..], "ink").unwrap(), "1 0 1 2 2");
        assert!(ink(&data[..16]).is_err());
        assert!(ink(&data[..4]).is_err());
        data[0] = 0;
        assert!(ink(&data).is_err());
        data[0] = 1;
        assert_eq!(
            ink(&data[..8]),
            Err("Native label crop contains no fixed-threshold ink.")
        );
        data[7] = 254;
        assert_eq!(
            ink(&data),
            Err("Raster proof requires an opaque screenshot.")
        );
    }

    #[test]
    fn selects_final_complete_parent() {
        let child = OK.replace("0 filtered", "8 filtered");
        let record = format!("\u{feff}{child}\r\n{OK}\r\ntest result: ok. 1 passed;");
        assert_eq!(
            verify(record.as_bytes(), "suite").as_deref(),
            Ok("ok 3 0 1 0")
        );
        assert_eq!(
            parse(format!("{OK}\n{child}").as_bytes(), false),
            Err(FILTERED)
        );
        let overflow = OK.replace("3 passed", "2147483648 passed");
        assert_eq!(
            parse(format!("{OK}\n{overflow}").as_bytes(), false),
            Err(MALFORMED)
        );
        assert_eq!(
            parse(format!("{OK}\r").as_bytes(), false).map(|s| s.passed),
            Ok(3)
        );
    }

    #[test]
    fn zero_and_capture_bounds() {
        let zero = OK
            .replace("3 passed", "0 passed")
            .replace("1 ignored", "0 ignored");
        assert_eq!(parse(zero.as_bytes(), false), Err(EMPTY));
        assert!(parse(zero.as_bytes(), true).is_ok());
        let mut data = vec![b' '; LIMIT as usize - OK.len() - 1];
        data.push(b'\n');
        data.extend_from_slice(OK.as_bytes());
        assert!(verify(&data[..], "suite").is_ok());
        data.push(b' ');
        assert_eq!(
            verify(&data[..], "suite"),
            Err("VM test output exceeds its size bound.")
        );
    }
}
