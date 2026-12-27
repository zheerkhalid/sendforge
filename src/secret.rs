//! Keys, codes and how they are compared.

use sha2::{Digest, Sha256};

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // Without randomness from Windows no key is safe, so nothing may go on.
    getrandom::fill(&mut b).expect("Windows gave no random numbers");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The key in the QR code: 120 bits in letters that keep the picture small.
pub fn pair_key() -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    random::<24>()
        .iter()
        .map(|b| LETTERS[(b & 31) as usize] as char)
        .collect()
}

/// Three digits to type by hand. So few are only safe because `Hub::pair`
/// switches them off after a handful of wrong tries.
pub fn code() -> String {
    loop {
        // Values above the last full thousand would make some codes likelier.
        let n = u32::from_le_bytes(random());
        if n < 4_294_967_000 {
            return format!("{:03}", n % 1000);
        }
    }
}

/// What a phone's browser keeps after pairing.
pub fn session() -> String {
    hex(&random::<32>())
}

/// A name for a shared file or a transfer that nobody can guess.
pub fn id() -> String {
    hex(&random::<12>())
}

pub fn hash(s: &str) -> String {
    hex(&Sha256::digest(s.as_bytes()))
}

/// Compares without telling through its duration how much was right.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    a.iter().zip(b.iter()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_right_shape_and_differ() {
        let k = pair_key();
        assert!(k.len() == 24 && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        assert_ne!(k, pair_key());
        for _ in 0..200 {
            let c = code();
            assert!(c.len() == 3 && c.bytes().all(|b| b.is_ascii_digit()));
        }
        assert_eq!((session().len(), id().len()), (64, 24));
    }

    #[test]
    fn comparing() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "abcd") && !same("", "a"));
        assert_eq!(
            hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
