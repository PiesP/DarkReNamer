// IEEE CRC-32 checks ZIP and PNG framing. File identity uses SHA-256.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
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
