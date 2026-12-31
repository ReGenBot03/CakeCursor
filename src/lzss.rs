//! Minimal zero-dependency lossless LZSS decoder (`CKLZ` format produced at build time by `build.rs`).

pub fn decompress(src: &[u8]) -> Option<Vec<u8>> {
    if src.len() < 8 || &src[0..4] != b"CKLZ" {
        return None;
    }
    let orig_len = u32::from_le_bytes([src[4], src[5], src[6], src[7]]) as usize;
    let mut out = Vec::with_capacity(orig_len);
    let mut pos = 8usize;
    while out.len() < orig_len && pos < src.len() {
        let flags = src[pos];
        pos += 1;
        for bit in 0..8 {
            if out.len() >= orig_len {
                break;
            }
            if (flags & (1u8 << bit)) == 0 {
                if pos >= src.len() {
                    return None;
                }
                out.push(src[pos]);
                pos += 1;
            } else {
                if pos + 1 >= src.len() {
                    return None;
                }
                let b0 = src[pos] as usize;
                let b1 = src[pos + 1] as usize;
                pos += 2;
                let dist = (b0 | ((b1 & 0xF0) << 4)) + 1;
                let len = (b1 & 0x0F) + 3;
                if dist > out.len() {
                    return None;
                }
                for _ in 0..len {
                    if out.len() >= orig_len {
                        break;
                    }
                    let v = out[out.len() - dist];
                    out.push(v);
                }
            }
        }
    }
    if out.len() == orig_len {
        Some(out)
    } else {
        None
    }
}
