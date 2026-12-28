const MAGIC: &[u8; 32] = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0";
const MAX_STREAM_BYTES: u32 = 64 * 1024 * 1024;
const ABSENT_STREAM: u32 = u32::MAX;

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("admitted MSF field"),
    )
}

pub fn parse(bytes: &[u8]) -> Result<[u8; 20], &'static str> {
    if bytes.len() < 56 {
        return Err("PDB is too small for an MSF 7.00 superblock.");
    }
    if !bytes.starts_with(MAGIC) {
        return Err("PDB must use the MSF 7.00 container format.");
    }

    let block_size = read_u32(bytes, 32);
    if !(512..=65536).contains(&block_size) || !block_size.is_power_of_two() {
        return Err("PDB block size must be a power of two from 512 through 65536.");
    }

    let block_count = read_u32(bytes, 40);
    let directory_size = read_u32(bytes, 44);
    let block_map_index = read_u32(bytes, 52);
    let block_size_bytes = u64::from(block_size);
    if block_count == 0 || u64::from(block_count) * block_size_bytes > bytes.len() as u64 {
        return Err("PDB block count exceeds the file length.");
    }
    if !(4..=MAX_STREAM_BYTES).contains(&directory_size) {
        return Err("PDB stream directory size is invalid or exceeds 64 MiB.");
    }

    let directory_block_count = directory_size.div_ceil(block_size);
    let block_map_start = u64::from(block_map_index) * block_size_bytes;
    let block_map_end = block_map_start + u64::from(directory_block_count) * 4;
    if block_map_index >= block_count || block_map_end > bytes.len() as u64 {
        return Err("PDB stream-directory block map exceeds the file length.");
    }

    let directory_size = directory_size as usize;
    let mut directory = Vec::with_capacity(directory_size);
    for index in (block_map_start as usize..block_map_end as usize).step_by(4) {
        let directory_block = read_u32(bytes, index);
        if directory_block >= block_count {
            return Err("PDB stream-directory block index exceeds the block count.");
        }
        let offset = (u64::from(directory_block) * block_size_bytes) as usize;
        let count = (block_size as usize).min(directory_size - directory.len());
        directory.extend_from_slice(&bytes[offset..offset + count]);
    }

    let stream_count = read_u32(&directory, 0);
    if !(2..=1_048_576).contains(&stream_count) {
        return Err("PDB must contain an Info stream at index 1.");
    }
    let table_end = 4 + stream_count as usize * 4;
    if table_end > directory.len() {
        return Err("PDB stream-size table exceeds the stream directory.");
    }
    let info_size = read_u32(&directory, 8);
    if !(28..=MAX_STREAM_BYTES).contains(&info_size) {
        return Err("PDB Info stream size is invalid.");
    }

    let mut block_cursor = table_end;
    let mut info_indices = &[][..];
    for stream in 0..stream_count as usize {
        let size = read_u32(&directory, 4 + stream * 4);
        let block_list_len = match size {
            ABSENT_STREAM => 0,
            size => size.div_ceil(block_size) as usize * 4,
        };
        let block_list_end = block_cursor + block_list_len;
        if block_list_end > directory.len() {
            return Err("PDB stream block list exceeds the stream directory.");
        }
        if stream == 1 {
            info_indices = &directory[block_cursor..block_list_end];
        }
        block_cursor = block_list_end;
    }

    // The age and GUID fit in the first Info block at every admitted block size.
    // Validate every Info block after all stream block list lengths, as the oracle does.
    for position in (0..info_indices.len()).step_by(4) {
        if read_u32(info_indices, position) >= block_count {
            return Err("PDB Info stream block index exceeds the block count.");
        }
    }
    let first_block = read_u32(info_indices, 0);
    let info_offset = (u64::from(first_block) * block_size_bytes) as usize;
    let mut identity = [0; 20];
    identity[..16].copy_from_slice(&bytes[info_offset + 12..info_offset + 28]);
    identity[16..].copy_from_slice(&bytes[info_offset + 8..info_offset + 12]);
    Ok(identity)
}

#[test]
fn info_identity_checks_later_blocks_and_missing_streams() {
    let mut file = vec![0u8; 512 * 5];
    file[..32].copy_from_slice(MAGIC);
    for (offset, value) in [
        (32, 512u32),
        (40, 5),
        (44, 20),
        (52, 1),
        (512, 2),
        (1024, 2),
        (1028, u32::MAX),
        (1032, 513),
        (1036, 3),
        (1040, 4),
        (1544, u32::MAX),
    ] {
        file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut expected = [0; 20];
    expected[16..].fill(255);
    assert_eq!(parse(&file), Ok(expected));
    file[1040] = 5;
    assert_eq!(
        parse(&file),
        Err("PDB Info stream block index exceeds the block count.")
    );
    file[44] = 16;
    assert_eq!(
        parse(&file),
        Err("PDB stream block list exceeds the stream directory.")
    );
    file[1032..1036].copy_from_slice(&27u32.to_le_bytes());
    assert_eq!(parse(&file), Err("PDB Info stream size is invalid."));
    file[1024] = 1;
    assert_eq!(
        parse(&file),
        Err("PDB must contain an Info stream at index 1.")
    );
}
