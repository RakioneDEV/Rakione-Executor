// SPDX-License-Identifier: AGPL-3.0-or-later
const MIN_MATCH: usize = 4;
const MF_LIMIT: usize = 12;
const LAST_LITERALS: usize = 5;
const MAX_DISTANCE: usize = 65_535;
const LIMIT_64K: usize = 64 * 1024 + MF_LIMIT - 1;

fn read32(s: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([s[p], s[p + 1], s[p + 2], s[p + 3]])
}

fn hash(s: &[u8], p: usize, small: bool) -> usize {
    let low = read32(s, p);
    if small {
        (low.wrapping_mul(2_654_435_761) >> 19) as usize
    } else {
        let five = u64::from(low) | u64::from(s[p + 4]) << 32;
        ((five << 24).wrapping_mul(889_523_592_379) >> 52) as usize
    }
}

fn push_length(out: &mut Vec<u8>, mut n: usize) {
    while n >= 255 {
        out.push(255);
        n -= 255;
    }
    out.push(n as u8);
}

fn push_sequence(out: &mut Vec<u8>, literals: &[u8], matched: Option<(usize, usize)>) {
    let extra = matched.map_or(0, |(_, len)| len);
    out.push(((literals.len().min(15) << 4) | extra.min(15)) as u8);
    if literals.len() >= 15 {
        push_length(out, literals.len() - 15);
    }
    out.extend_from_slice(literals);
    if let Some((offset, len)) = matched {
        out.extend_from_slice(&(offset as u16).to_le_bytes());
        if len >= 15 {
            push_length(out, len - 15);
        }
    }
}

pub fn compress(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out = Vec::with_capacity(n + n / 255 + 16);
    let mut anchor = 0;
    if n > MF_LIMIT {
        let small = n < LIMIT_64K;
        let mut table = vec![0usize; if small { 1 << 13 } else { 1 << 12 }];
        let last_start = n - MF_LIMIT;
        let match_end = n - LAST_LITERALS;
        let mut ip = 1;
        'block: loop {
            let mut attempts = 1usize << 6;
            let mut next = ip;
            let mut step = 1;
            let mut candidate;
            loop {
                ip = next;
                next += step;
                step = attempts >> 6;
                attempts += 1;
                if next > last_start + 1 {
                    break 'block;
                }
                let slot = hash(src, ip, small);
                candidate = std::mem::replace(&mut table[slot], ip);
                if ip - candidate <= MAX_DISTANCE && read32(src, candidate) == read32(src, ip) {
                    break;
                }
            }
            while ip > anchor && candidate > 0 && src[ip - 1] == src[candidate - 1] {
                ip -= 1;
                candidate -= 1;
            }
            loop {
                let offset = ip - candidate;
                let start = ip + MIN_MATCH;
                let mut end = start;
                while end < match_end && src[end] == src[end - offset] {
                    end += 1;
                }
                push_sequence(&mut out, &src[anchor..ip], Some((offset, end - start)));
                ip = end;
                anchor = end;
                if ip > last_start {
                    break 'block;
                }
                table[hash(src, ip - 2, small)] = ip - 2;
                let slot = hash(src, ip, small);
                candidate = std::mem::replace(&mut table[slot], ip);
                if ip - candidate > MAX_DISTANCE || read32(src, candidate) != read32(src, ip) {
                    break;
                }
            }
            ip += 1;
        }
    }
    push_sequence(&mut out, &src[anchor..], None);
    out
}

pub fn decompress(src: &[u8]) -> Option<Vec<u8>> {
    let max = src.len().saturating_mul(255).saturating_add(64);
    let mut size = src.len().saturating_mul(4).saturating_add(64).min(max);
    loop {
        match lz4_flex::block::decompress(src, size) {
            Ok(out) => return Some(out),
            Err(lz4_flex::block::DecompressError::OutputTooSmall { .. }) if size < max => {
                size = size.saturating_mul(4).min(max);
            }
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_block() {
        let text = b"Hello, world! Hello, world! Goodbye, world!";
        let block = b"\xeaHello, world! \x0e\x00\xf0\x00Goodbye, world!";
        assert_eq!(compress(text), block);
        assert_eq!(decompress(block).as_deref(), Some(&text[..]));
    }

    #[test]
    fn round_trips() {
        for n in [0usize, 1, 12, 13, 14, 300, 65_546, 65_547, 200_000] {
            let data: Vec<u8> = (0..n).map(|i| (i * i / 7 % 251) as u8).collect();
            assert_eq!(decompress(&compress(&data)), Some(data));
        }
    }
}
