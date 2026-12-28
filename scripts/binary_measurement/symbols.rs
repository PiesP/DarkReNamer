//! The symbol ZIP contains one fixed ASCII member. Only its validated compressed
//! range reaches the host's raw DEFLATE decoder. Never extract an archive path.
use std::io::Read;

const NAME: &[u8] = b"DarkReNamer.pdb";
const MISSING_END: &str = "End of Central Directory record could not be found.";
const DIRECTORY: &str = "Invalid debug-symbol ZIP Central Directory.";
const INVALID: &str = "Invalid debug-symbol ZIP structure.";
const LAYOUT: &str = "Debug-symbol archive must contain exactly DarkReNamer.pdb at its root.";
const LENGTH: &str = "Debug-symbol archive PDB length does not match PdbPath.";

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(b[i..i + 2].try_into().expect("admitted ZIP field"))
}
fn word(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().expect("admitted ZIP field")) as usize
}

fn extra(mut bytes: &[u8]) -> Result<(), &'static str> {
    while !bytes.is_empty() {
        if bytes.len() < 4 || matches!(u16_at(bytes, 0), 1 | 0x9901) {
            return Err(INVALID);
        }
        bytes = bytes
            .get(4 + usize::from(u16_at(bytes, 2))..)
            .ok_or(INVALID)?;
    }
    Ok(())
}

pub struct Member {
    pub offset: usize,
    pub compressed: usize,
    pub deflate: bool,
    crc: u32,
}

pub fn parse(bytes: &[u8], expected: usize) -> Result<Member, &'static str> {
    let end = bytes.len().checked_sub(22).ok_or(MISSING_END)?;
    let pos = (end.saturating_sub(65535)..=end)
        .rev()
        .find(|&i| {
            bytes[i..].starts_with(b"PK\x05\x06") && i + usize::from(u16_at(bytes, i + 20)) == end
        })
        .ok_or(MISSING_END)?;
    let footer = &bytes[pos..];
    if word(footer, 4) != 0 || u16_at(footer, 8) != 1 || u16_at(footer, 10) != 1 {
        return Err(LAYOUT);
    }
    let start = word(footer, 16);
    let directory = bytes.get(start..pos).ok_or(DIRECTORY)?;
    if directory.len() < 46
        || directory.len() > 32768
        || u16_at(footer, 20) > 1024
        || directory.len() != word(footer, 12)
        || !directory.starts_with(b"PK\x01\x02")
    {
        return Err(DIRECTORY);
    }
    let name_len = usize::from(u16_at(directory, 28));
    let extra_len = usize::from(u16_at(directory, 30));
    if extra_len > 1024
        || u16_at(directory, 32) > 1024
        || directory.len() != 46 + name_len + extra_len + usize::from(u16_at(directory, 32))
    {
        return Err(INVALID);
    }
    if &directory[46..46 + name_len] != NAME {
        return Err(LAYOUT);
    }
    extra(&directory[46 + name_len..46 + name_len + extra_len])?;
    let flags = u16_at(directory, 8);
    let method = u16_at(directory, 10);
    let compressed = word(directory, 20);
    let attrs = word(directory, 38);
    if !matches!(method, 0 | 8) {
        return Err("The archive entry was compressed using an unsupported compression method.");
    }
    if flags & !0x080e != 0
        || u16_at(directory, 34) != 0
        || !matches!((attrs >> 16) & 0xf000, 0 | 0x8000)
        || attrs & 0x410 != 0
    {
        return Err(INVALID);
    }
    if word(directory, 24) != expected {
        return Err(LENGTH);
    }
    let local = bytes.get(word(directory, 42)..start).ok_or(INVALID)?;
    if local.len() < 30
        || !local.starts_with(b"PK\x03\x04")
        || u16_at(local, 6) != flags
        || u16_at(local, 8) != method
        || usize::from(u16_at(local, 26)) != NAME.len()
        || local.get(30..30 + NAME.len()) != Some(NAME)
    {
        return Err("A local file header is corrupt.");
    }
    let data = 30 + NAME.len() + usize::from(u16_at(local, 28));
    let fields = local.get(30 + NAME.len()..data).ok_or(INVALID)?;
    // Streaming writers can reserve 64-bit lengths locally even though the
    // finished directory and the actual member fit the 32-bit release limits.
    let local64 = local[18..26] == [0xff; 8];
    if u16_at(local, 28) > 1024
        || (!local64 && (u16_at(local, 4) > 20 || u16_at(directory, 6) > 20))
    {
        return Err(INVALID);
    }
    if local64 {
        if !matches!(u16_at(directory, 6), 0..=20 | 45) {
            return Err(INVALID);
        }
        if flags & 8 != 0
            || u16_at(local, 4) != 45
            || fields.len() != 20
            || fields[..4] != [1, 0, 16, 0]
            || fields[4..12] != (expected as u64).to_le_bytes()
            || fields[12..] != (compressed as u64).to_le_bytes()
        {
            return Err(INVALID);
        }
    } else {
        extra(fields)?;
    }
    let descriptor = local
        .get(data..)
        .and_then(|s| s.get(compressed..))
        .ok_or(INVALID)?;
    if flags & 8 == 0 {
        if !descriptor.is_empty()
            || local[14..18] != directory[16..20]
            || (!local64 && local[18..26] != directory[20..28])
        {
            return Err(INVALID);
        }
    } else {
        let record = if descriptor.len() == 16 {
            descriptor.strip_prefix(b"PK\x07\x08").ok_or(INVALID)?
        } else {
            descriptor
        };
        if record != &directory[16..28]
            || (local[14..26] != [0; 12] && local[14..26] != directory[16..28])
        {
            return Err(INVALID);
        }
    }
    Ok(Member {
        offset: start - local.len() + data,
        compressed,
        deflate: method == 8,
        crc: word(directory, 16) as u32,
    })
}

impl Member {
    pub fn compare(&self, mut input: impl Read, expected: &[u8]) -> Result<(), &'static str> {
        let mut offset = 0;
        let mut same = true;
        let mut buffer = [0; 65536];
        loop {
            let remaining = expected.len() - offset;
            let limit = buffer.len().min(remaining + 1);
            let n = input.read(&mut buffer[..limit]).map_err(|_| INVALID)?;
            if n == 0 {
                break;
            }
            if n > remaining {
                return Err("Debug-symbol archive expanded PDB exceeds PdbPath length.");
            }
            same &= expected[offset..offset + n] == buffer[..n];
            offset += n;
        }
        if offset != expected.len() {
            return Err("Debug-symbol archive expanded PDB length does not match PdbPath.");
        }
        if !same {
            return Err("Debug-symbol archive does not contain the PdbPath bytes.");
        }
        if crc32(expected) != self.crc {
            return Err("Debug-symbol archive PDB CRC32 mismatch.");
        }
        Ok(())
    }
}

// ZIP's IEEE CRC-32 is a format check. Content identity requires every byte above.
fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut value = i as u32;
            let mut k = 0;
            while k < 8 {
                value = (value >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(value & 1)));
                k += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    !bytes
        .iter()
        .fold(u32::MAX, |v, b| (v >> 8) ^ TABLE[((v as u8) ^ b) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_bytes_crc_and_length_are_independent() {
        let expected = b"123456789";
        let mut member = Member {
            offset: 0,
            compressed: 9,
            deflate: false,
            crc: 0xcbf43926,
        };
        assert!(member.compare(&expected[..], expected).is_ok());
        assert_eq!(
            member.compare(&expected[..8], expected),
            Err("Debug-symbol archive expanded PDB length does not match PdbPath.")
        );
        assert_eq!(
            member.compare(&b"1234567890"[..], expected),
            Err("Debug-symbol archive expanded PDB exceeds PdbPath length.")
        );
        assert_eq!(
            member.compare(&b"123456780"[..], expected),
            Err("Debug-symbol archive does not contain the PdbPath bytes.")
        );
        member.crc = 0;
        assert_eq!(
            member.compare(&expected[..], expected),
            Err("Debug-symbol archive PDB CRC32 mismatch.")
        );
    }

    #[test]
    fn directory_and_descriptor_must_agree() {
        for signature in [true, false] {
            let mut bytes = vec![0; 30];
            bytes[..4].copy_from_slice(b"PK\x03\x04");
            bytes[6] = 8;
            bytes[26] = NAME.len() as u8;
            bytes.extend_from_slice(NAME);
            bytes.extend_from_slice(b"123456789");
            if signature {
                bytes.extend_from_slice(b"PK\x07\x08");
            }
            let descriptor = bytes.len();
            let metadata = [0x26, 0x39, 0xf4, 0xcb, 9, 0, 0, 0, 9, 0, 0, 0];
            bytes.extend_from_slice(&metadata);
            let start = bytes.len();
            let mut central = [0; 46];
            central[..4].copy_from_slice(b"PK\x01\x02");
            central[8] = 8;
            central[16..28].copy_from_slice(&metadata);
            central[28] = NAME.len() as u8;
            bytes.extend_from_slice(&central);
            bytes.extend_from_slice(NAME);
            let mut end = [0; 22];
            end[..4].copy_from_slice(b"PK\x05\x06");
            end[8] = 1;
            end[10] = 1;
            end[12] = (bytes.len() - start) as u8;
            end[16] = start as u8;
            bytes.extend_from_slice(&end);
            assert!(parse(&bytes, 9).is_ok());
            bytes[descriptor] ^= 1;
            assert!(parse(&bytes, 9).is_err());
            bytes[descriptor] ^= 1;
            bytes[30] = b'x';
            assert!(parse(&bytes, 9).is_err());
        }
    }
}
