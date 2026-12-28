//! Standalone build-side verifier. The caller retains read-only handles, hashes
//! the inputs and supplies a raw DEFLATE decoder for the admitted ZIP slice.
#![forbid(unsafe_code)]
#[path = "../crc32.rs"]
mod crc32;
mod pdb;
mod pe;
mod symbols;

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

const PE_LIMIT: u64 = 256 * 1024 * 1024;
const SYMBOL_LIMIT: u64 = 128 * 1024 * 1024;

fn read(file: File, max: u64) -> io::Result<Vec<u8>> {
    let size = file.metadata()?.len();
    if size > max {
        return Err(io::Error::other(
            "Binary measurement input grew beyond the byte limit.",
        ));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::Error::other("Binary measurement input changed length."));
    }
    Ok(bytes)
}

fn measure(
    exe: &Path,
    pdb_path: &Path,
    archive: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = File::open(exe)?;
    if !(1..=PE_LIMIT).contains(&file.metadata()?.len()) {
        return Err("Executable size must be from 1 through 268435456 bytes.".into());
    }
    let pe = pe::parse(&read(file, PE_LIMIT)?, archive.is_none())?;
    let file = File::open(pdb_path)?;
    match file.metadata()?.len() {
        0 => return Err("PdbPath must not be empty.".into()),
        n if n > SYMBOL_LIMIT => return Err("PdbPath must not exceed 134217728 bytes.".into()),
        _ => (),
    }
    let zip = archive.map(File::open).transpose()?;
    if let Some(f) = &zip {
        match f.metadata()?.len() {
            0 => return Err("DebugSymbolsZipPath must not be empty.".into()),
            n if n > SYMBOL_LIMIT => {
                return Err("DebugSymbolsZipPath must not exceed 134217728 bytes.".into());
            }
            _ => (),
        }
    }
    let pdb = read(file, SYMBOL_LIMIT)?;
    let identity = pdb::parse(&pdb)?;
    if identity != pe.identity {
        return Err("PDB GUID and age do not match the executable CodeView identity.".into());
    }
    if let Some(file) = zip {
        let bytes = read(file, SYMBOL_LIMIT)?;
        let member = symbols::parse(&bytes, pdb.len())?;
        if member.deflate {
            // Request exactly one compressed range. Do not trust a decoder
            // that silently stops at the ZIP's declared uncompressed length.
            println!(
                "inflate {} {} {}",
                member.offset,
                member.compressed,
                pdb.len()
            );
            io::stdout().flush()?;
            member.compare(io::stdin().lock(), &pdb)?;
        } else {
            member.compare(&bytes[member.offset..][..member.compressed], &pdb)?;
        }
    }
    // Names contain only printable ASCII. Tabs and line breaks delimit records.
    let mut out = io::stdout().lock();
    let subsystem = if pe.console {
        "windows-console"
    } else {
        "windows-gui"
    };
    write!(out, "{subsystem}\t")?;
    for byte in identity {
        write!(out, "{byte:02x}")?;
    }
    writeln!(out, "\t{}", pe.sections.len())?;
    for section in pe.sections {
        writeln!(
            out,
            "{}\t{}\t{}",
            section.name, section.virtual_bytes, section.raw_bytes
        )?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [exe, pdb, rest @ ..] = args.as_slice() else {
        return ExitCode::from(2);
    };
    let zip = match rest {
        [] => None,
        [file] => Some(Path::new(file)),
        _ => return ExitCode::from(2),
    };
    match measure(exe.as_ref(), pdb.as_ref(), zip) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
