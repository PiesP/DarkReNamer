#[derive(Debug)]
pub struct Pe {
    pub console: bool,
    pub sections: Vec<Section>,
    pub identity: [u8; 20],
}

#[derive(Debug)]
pub struct Section {
    pub name: String,
    pub virtual_bytes: u32,
    pub raw_bytes: u32,
}

pub fn parse(bytes: &[u8], identity_only: bool) -> Result<Pe, String> {
    if bytes.len() < 64 || !bytes.starts_with(b"MZ") {
        return Err("Executable must begin with an MZ header.".into());
    }
    let pe_offset = u32_at(bytes, 0x3c) as usize;
    let (coff, after_coff) = bytes
        .get(pe_offset..)
        .and_then(<[_]>::split_first_chunk::<24>)
        .ok_or("The PE header is outside the executable.")?;
    if !coff.starts_with(b"PE\0\0") {
        return Err("Executable does not contain a valid PE signature.".into());
    }
    if u16_at(coff, 4) != 0x8664 {
        return Err("Executable machine must be x86_64 (0x8664).".into());
    }
    let section_count = usize::from(u16_at(coff, 6));
    if !(1..=96).contains(&section_count) {
        return Err("PE section count must be from 1 through 96.".into());
    }
    let optional_size = usize::from(u16_at(coff, 20));
    if optional_size < 112 {
        return Err("PE optional header is too small for the fixed PE32+ fields.".into());
    }
    let (optional, after_optional) = after_coff
        .split_at_checked(optional_size)
        .ok_or("The PE optional header is outside the executable.")?;
    if u16_at(optional, 0) != 0x20b {
        return Err("Executable optional header must be PE32+ (0x20b).".into());
    }
    let subsystem = u16_at(optional, 68);
    if subsystem != 2 && !(identity_only && subsystem == 3) {
        return Err("Executable subsystem must be Windows GUI (2).".into());
    }

    let table = after_optional
        .get(..section_count * 40)
        .ok_or("The PE section table is outside the executable.")?
        .as_chunks::<40>()
        .0;
    let mut sections: Vec<Section> = Vec::with_capacity(section_count);
    for record in table {
        let name = section_name(&record[..8])?;
        if sections.iter().any(|section| section.name == name) {
            return Err(format!(
                "PE section names must be unique; duplicate: {name}"
            ));
        }
        let virtual_bytes = u32_at(record, 8);
        let raw_bytes = u32_at(record, 16);
        let raw_offset = u32_at(record, 20);
        if raw_bytes != 0 && file_range(bytes, raw_offset, raw_bytes).is_none() {
            return Err(format!(
                "PE section {name} raw data is outside the executable."
            ));
        }
        sections.push(Section {
            name: name.into(),
            virtual_bytes,
            raw_bytes,
        });
    }
    let text = sections
        .iter()
        .find(|section| section.name == ".text")
        .ok_or("Executable must contain exactly one .text section; observed 0.")?;
    if text.raw_bytes == 0 {
        return Err("Executable .text section must contain raw data.".into());
    }

    if u32_at(optional, 108) < 7 || optional.len() < 168 {
        return Err("Executable must contain a PE debug data-directory entry.".into());
    }
    let directory_rva = u32_at(optional, 160);
    let directory_size = u32_at(optional, 164);
    if directory_rva == 0 || directory_size < 28 || !directory_size.is_multiple_of(28) {
        return Err("PE debug directory must contain complete entries.".into());
    }
    let directory = table
        .iter()
        .zip(&sections)
        .find_map(|(record, section)| {
            let delta = directory_rva.checked_sub(u32_at(record, 12))?;
            // Raw coverage also implies coverage by max(virtual size, raw size).
            if section.raw_bytes.checked_sub(delta)? < directory_size {
                return None;
            }
            let offset = u32_at(record, 20).checked_add(delta)?;
            file_range(bytes, offset, directory_size)
        })
        .ok_or("PE debug directory is not backed by executable section data.")?;

    Ok(Pe {
        console: subsystem == 3,
        sections,
        identity: codeview_identity(bytes, directory)?,
    })
}

fn section_name(bytes: &[u8]) -> Result<&str, &'static str> {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    let name = &bytes[..end];
    if name.is_empty() {
        return Err("A PE section name is empty.");
    }
    if !name.iter().all(|byte| (0x21..=0x7e).contains(byte)) {
        return Err("A PE section name contains unsupported bytes.");
    }
    Ok(str::from_utf8(name).expect("validated ASCII section name"))
}

fn codeview_identity(bytes: &[u8], directory: &[u8]) -> Result<[u8; 20], String> {
    let mut count = 0;
    let mut identity = [0; 20];
    for entry in directory.as_chunks::<28>().0 {
        if u32_at(entry, 12) != 2 {
            continue;
        }
        let size = u32_at(entry, 16);
        let offset = u32_at(entry, 24);
        let data = file_range(bytes, offset, size)
            .filter(|record| record.len() >= 24)
            .ok_or("PE CodeView record is outside the executable.")?;
        if !data.starts_with(b"RSDS") {
            return Err("PE CodeView record must use the RSDS format.".into());
        }
        // Count every identity and validate later records before reporting multiplicity.
        if count == 0 {
            identity.copy_from_slice(&data[4..24]);
        }
        count += 1;
    }
    if count != 1 {
        return Err(format!(
            "Executable must contain exactly one RSDS CodeView identity; observed {count}."
        ));
    }
    Ok(identity)
}

fn file_range(bytes: &[u8], offset: u32, size: u32) -> Option<&[u8]> {
    if offset == 0 {
        return None;
    }
    bytes.get(offset as usize..)?.get(..size as usize)
}

// Callers read fixed fields only after admitting a header or record of known size.
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().expect("PE u16 field"))
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("PE u32 field"))
}

#[cfg(test)]
mod tests {
    use super::parse;

    const COFF: usize = 0x80;
    const OPTIONAL: usize = COFF + 24;
    const TABLE: usize = OPTIONAL + 168;
    const DEBUG: usize = 0x200;
    const DATA: usize = 0x280;
    const IDENTITY: [u8; 20] = [
        0xc7, 0xdd, 0x7e, 0x4f, 0x33, 0xcf, 0xe9, 0xb9, 0x4c, 0x4c, 0x44, 0x20, 0x50, 0x44, 0x42,
        0x2e, 1, 0, 0, 0,
    ];

    fn set16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn set32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn codeview(bytes: &mut [u8], entry: usize, offset: usize) {
        set32(bytes, entry + 12, 2);
        set32(bytes, entry + 16, 24);
        set32(bytes, entry + 24, offset.try_into().unwrap());
    }

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0; 0x300];
        bytes[..2].copy_from_slice(b"MZ");
        set32(&mut bytes, 0x3c, 0x80);
        bytes[COFF..COFF + 4].copy_from_slice(b"PE\0\0");
        set16(&mut bytes, COFF + 4, 0x8664);
        set16(&mut bytes, COFF + 6, 2);
        set16(&mut bytes, COFF + 20, 168);
        set16(&mut bytes, OPTIONAL, 0x20b);
        set16(&mut bytes, OPTIONAL + 68, 2);
        set32(&mut bytes, OPTIONAL + 108, 7);
        set32(&mut bytes, OPTIONAL + 160, 0x1000);
        set32(&mut bytes, OPTIONAL + 164, 28);
        bytes[TABLE..TABLE + 5].copy_from_slice(b".text");
        set32(&mut bytes, TABLE + 8, 0x40);
        set32(&mut bytes, TABLE + 12, 0x1000);
        set32(&mut bytes, TABLE + 16, 0x100);
        set32(&mut bytes, TABLE + 20, 0x200);
        bytes[TABLE + 40..TABLE + 45].copy_from_slice(b".TEXT");
        set32(&mut bytes, TABLE + 48, 0x2000);
        set32(&mut bytes, TABLE + 52, 0x2000);
        set32(&mut bytes, TABLE + 60, u32::MAX);
        codeview(&mut bytes, DEBUG, DATA);
        bytes[DATA..DATA + 4].copy_from_slice(b"RSDS");
        bytes[DATA + 4..DATA + 24].copy_from_slice(&IDENTITY);
        bytes
    }

    #[test]
    fn preserves_section_order_and_raw_identity_in_both_modes() {
        let mut bytes = fixture();
        let pe = parse(&bytes, false).unwrap();
        assert!(!pe.console);
        assert_eq!(pe.identity, IDENTITY);
        let sections: Vec<_> = pe
            .sections
            .iter()
            .map(|section| {
                (
                    section.name.as_str(),
                    section.virtual_bytes,
                    section.raw_bytes,
                )
            })
            .collect();
        assert_eq!(sections, [(".text", 0x40, 0x100), (".TEXT", 0x2000, 0)]);
        set16(&mut bytes, OPTIONAL + 68, 3);
        assert!(parse(&bytes, true).unwrap().console);
        assert_eq!(
            parse(&bytes, false).unwrap_err(),
            "Executable subsystem must be Windows GUI (2)."
        );
    }

    #[test]
    fn maps_a_raw_backed_directory_past_the_virtual_size_near_maximum_rva() {
        let mut bytes = fixture();
        set32(&mut bytes, TABLE + 8, 0);
        set32(&mut bytes, TABLE + 12, u32::MAX);
        set32(&mut bytes, OPTIONAL + 160, u32::MAX);
        assert_eq!(parse(&bytes, false).unwrap().identity, IDENTITY);

        set32(&mut bytes, TABLE + 8, 0x100);
        set32(&mut bytes, TABLE + 16, 27);
        assert_eq!(
            parse(&bytes, false).unwrap_err(),
            "PE debug directory is not backed by executable section data."
        );
    }

    #[test]
    fn validates_later_codeview_records_before_reporting_multiplicity() {
        let mut bytes = fixture();
        set32(&mut bytes, OPTIONAL + 164, 3 * 28);
        codeview(&mut bytes, DEBUG + 28, DATA);
        assert_eq!(
            parse(&bytes, true).unwrap_err(),
            "Executable must contain exactly one RSDS CodeView identity; observed 2."
        );
        codeview(&mut bytes, DEBUG + 56, 0x260);
        assert_eq!(
            parse(&bytes, true).unwrap_err(),
            "PE CodeView record must use the RSDS format."
        );
        codeview(&mut bytes, DEBUG + 56, 0x300);
        assert_eq!(
            parse(&bytes, true).unwrap_err(),
            "PE CodeView record is outside the executable."
        );
    }

    #[test]
    fn counts_many_codeview_entries_sharing_the_same_data() {
        const COUNT: u32 = 100_000;
        let directory_size = COUNT * 28;
        let mut bytes = fixture();
        let identity = bytes[DATA..DATA + 24].to_vec();
        let record_offset = DEBUG + directory_size as usize;
        bytes.resize(record_offset + 24, 0);
        set32(&mut bytes, OPTIONAL + 164, directory_size);
        set32(&mut bytes, TABLE + 16, directory_size);
        for entry in bytes[DEBUG..record_offset].as_chunks_mut::<28>().0 {
            codeview(entry, 0, record_offset);
        }
        bytes[record_offset..].copy_from_slice(&identity);
        assert_eq!(
            parse(&bytes, true).unwrap_err(),
            "Executable must contain exactly one RSDS CodeView identity; observed 100000."
        );
    }
}
