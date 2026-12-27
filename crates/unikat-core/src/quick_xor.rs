//! QuickXorHash, the checksum OneDrive has for every file.
//!
//! Microsoft describes it at
//! <https://learn.microsoft.com/onedrive/developer/code-snippets/quickxorhash>:
//! each byte is XORed into a ring of 160 bits, 11 bits further than the byte
//! before, and at last the length into the end of the ring. It is not
//! cryptographic: files made for it can share a checksum.

/// After this many bytes, a byte lands on the same bits again.
const PERIOD: usize = 160;

/// Sums up a file piece by piece.
#[derive(Debug, Clone)]
pub struct QuickXor {
    /// The XOR of all bytes that land on the same bits. They are only put
    /// into the ring at the end, which is a lot faster than one by one.
    columns: [u8; PERIOD],
    length: u64,
}

impl Default for QuickXor {
    fn default() -> Self {
        Self { columns: [0; PERIOD], length: 0 }
    }
}

impl QuickXor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, content: &[u8]) {
        let start = (self.length % PERIOD as u64) as usize;
        let (head, rest) = content.split_at(content.len().min((PERIOD - start) % PERIOD));
        xor(&mut self.columns[start..], head);
        for block in rest.chunks(PERIOD) {
            xor(&mut self.columns, block);
        }
        self.length = self.length.wrapping_add(content.len() as u64);
    }

    pub fn finish(self) -> [u8; 20] {
        let mut ring = [0; 20];
        for (i, byte) in self.columns.into_iter().enumerate() {
            let bit = i * 11 % 160;
            let [low, high] = (u16::from(byte) << (bit % 8)).to_le_bytes();
            ring[bit / 8] ^= low;
            ring[(bit / 8 + 1) % 20] ^= high;
        }
        xor(&mut ring[12..], &self.length.to_le_bytes());
        ring
    }
}

fn xor(to: &mut [u8], from: &[u8]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to ^= from;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(content: &[u8]) -> [u8; 20] {
        let mut sum = QuickXor::new();
        sum.update(content);
        sum.finish()
    }

    /// Microsoft's description word for word, one bit at a time.
    fn as_described(content: &[u8]) -> [u8; 20] {
        let mut ring = [false; 160];
        for (i, byte) in content.iter().enumerate() {
            for bit in 0..8 {
                ring[(i * 11 + bit) % 160] ^= byte >> bit & 1 == 1;
            }
        }
        for bit in 0..64 {
            ring[96 + bit] ^= content.len() as u64 >> bit & 1 == 1;
        }
        std::array::from_fn(|i| (0..8).map(|bit| u8::from(ring[i * 8 + bit]) << bit).sum())
    }

    fn sample(length: usize) -> Vec<u8> {
        (0..length).map(|i| (i * i / 7 + i * 31) as u8).collect()
    }

    #[test]
    fn matches_values_worked_out_by_hand() {
        assert_eq!(sum(b""), [0; 20]);
        let mut one = [0; 20];
        (one[0], one[12]) = (0x4a, 1);
        assert_eq!(sum(&[0x4a]), one);
        // The second byte starts at bit 11: 0xb4 << 3 is 0x05a0.
        let mut two = [0; 20];
        (two[0], two[1], two[2], two[12]) = (0xb5, 0xa0, 0x05, 2);
        assert_eq!(sum(&[0xb5, 0xb4]), two);
    }

    /// Values of another implementation, the Python package `quickxorhash`
    /// 1.0.5, as hexadecimal numbers.
    #[test]
    fn matches_another_implementation() {
        let fox = b"The quick brown fox jumps over the lazy dog";
        for (content, expected) in [
            (fox.to_vec(), "6cc4a56f2b26c492fa4bbe57c1f31c4193a972be"),
            (fox.repeat(100), "35f841000a422d1348c3084eb33fcdc6be4dc3f9"),
            (sample(65_537), "1da661bb6d1b689c48edbe29485404983cbdbac2"),
        ] {
            let hex: String = sum(&content).iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(hex, expected, "{} bytes", content.len());
        }
    }

    #[test]
    fn matches_the_description_at_every_length() {
        for length in (0..=330).chain([1599, 1600, 1601, 65_537]) {
            let content = sample(length);
            assert_eq!(sum(&content), as_described(&content), "{length} bytes");
        }
    }

    #[test]
    fn the_pieces_do_not_matter() {
        let content = sample(1000);
        for size in [1, 7, 159, 160, 161, 999] {
            let mut pieces = QuickXor::new();
            content.chunks(size).for_each(|piece| pieces.update(piece));
            pieces.update(&[]);
            assert_eq!(pieces.finish(), sum(&content), "pieces of {size}");
        }
    }
}
