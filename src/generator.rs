//! Password generation independent of the encrypted store.
use std::io;

pub const MAX_LENGTH: usize = 1024;
pub struct Options {
    pub length: usize,
    pub enabled: [bool; 3],
    pub sets: [String; 5],
    pub include: String,
    pub exclude: String,
}
impl Default for Options {
    fn default() -> Self {
        Self { length: 20, enabled: [true, false, false], sets: [
            "abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ", "0123456789",
            "!@#$%^&*-_=+;:,.?/|~`'\"\\", "()[]{}<>",
        ].map(str::to_owned), include: String::new(), exclude: String::new() }
    }
}
fn index(n: usize) -> io::Result<usize> {
    // Rejection sampling avoids modulo bias.
    let n = n as u64;
    let threshold = n.wrapping_neg() % n;
    loop {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).map_err(|_| io::Error::other("System randomness unavailable"))?;
        let x = u64::from_le_bytes(bytes);
        if x >= threshold { return Ok((x % n) as usize); }
    }
}
impl Options {
    pub fn generate(&self) -> io::Result<String> {
        let invalid = || io::Error::other("Invalid length or character selection");
        let clean = |s: &str| -> Vec<char> {
            let mut chars: Vec<_> = s.chars().filter(|c| !matches!(*c, '\0' | '\r' | '\n') && !self.exclude.contains(*c)).collect();
            chars.sort_unstable(); chars.dedup(); chars
        };
        let mut required = Vec::new();
        for (i, set) in self.sets.iter().enumerate() {
            if self.enabled[if i < 3 { 0 } else { i - 2 }] {
                let chars = clean(set);
                if chars.is_empty() { return Err(invalid()); }
                required.push(chars);
            }
        }
        let mut pool: Vec<char> = required.iter().flatten().copied().chain(clean(&self.include)).collect();
        pool.sort_unstable(); pool.dedup();
        if pool.is_empty() || self.length == 0 || self.length > MAX_LENGTH || self.length < required.len() { return Err(invalid()); }
        let mut result = Vec::with_capacity(self.length);
        for set in required { result.push(set[index(set.len())?]); }
        while result.len() < self.length { result.push(pool[index(pool.len())?]); }
        for i in (1..result.len()).rev() { result.swap(i, index(i+1)?); }
        Ok(result.into_iter().collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_exclusions() {
        let mut o = Options::default(); o.exclude = "aA0!".into();
        for _ in 0..32 {
            let s = o.generate().unwrap();
            assert_eq!(s.chars().count(), 20);
            assert!(s.chars().any(|c| c.is_ascii_lowercase()));
            assert!(s.chars().any(|c| c.is_ascii_uppercase()));
            assert!(s.chars().any(|c| c.is_ascii_digit()));
            assert!(s.chars().all(|c| c.is_ascii_alphanumeric()));
            assert!(!s.chars().any(|c| o.exclude.contains(c) || o.sets[4].contains(c)));
        }
    }
    #[test]
    fn optional_groups() {
        let mut o = Options::default();
        for group in [1, 2] {
            o.enabled = [false; 3];
            o.enabled[group] = true;
            assert!(o.generate().unwrap().chars().all(|c| o.sets[group+2].contains(c)));
        }
    }
    #[test]
    fn unicode_and_invalid() {
        let mut o = Options::default(); o.enabled = [false;3]; o.include = "ą🦀ą".into(); o.exclude = "ą".into();
        assert_eq!(o.generate().unwrap(), "🦀".repeat(20));
        o.exclude.push('🦀'); assert!(o.generate().is_err());
        o.enabled = [true,true,false]; o.length = 2; assert!(o.generate().is_err());
    }
}
