//! Six-digit pairing codes: generation, expiry and the limit on failed attempts.

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::error::{Error, ErrorCode, Result};

/// Number of digits in a pairing code.
pub const CODE_DIGITS: usize = 6;
/// Pairing attempts allowed per code, including ones that were not finished.
pub const MAX_ATTEMPTS: u32 = 5;

const CODE_SPACE: u32 = 1_000_000;

/// A pairing code, erased from memory when dropped and hidden from debug output.
#[derive(Clone)]
pub struct PairingCode(Zeroizing<String>);

impl PairingCode {
    /// Draws a uniformly distributed code from the operating system's secure generator.
    pub fn generate() -> Result<Self> {
        // Rejecting the incomplete last range keeps every code equally likely.
        const LIMIT: u32 = u32::MAX - u32::MAX % CODE_SPACE;
        loop {
            let value = getrandom::u32()
                .map_err(|e| Error::from(ErrorCode::Internal).caused_by(e.to_string()))?;
            if value < LIMIT {
                return Ok(Self(Zeroizing::new(format!("{:06}", value % CODE_SPACE))));
            }
        }
    }

    /// Accepts exactly six ASCII digits; spaces around and inside are ignored.
    pub fn parse(input: &str) -> Result<Self> {
        let digits: Zeroizing<String> =
            Zeroizing::new(input.chars().filter(|c| !c.is_whitespace()).collect());
        if digits.len() == CODE_DIGITS && digits.bytes().all(|b| b.is_ascii_digit()) {
            Ok(Self(digits))
        } else {
            Err(Error::new(ErrorCode::InvalidCode, "Enter the six digits shown on the sending computer."))
        }
    }

    /// The digits, for display to the sender and as the key exchange password.
    pub fn digits(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairingCode(hidden)")
    }
}

/// Decides whether a pairing attempt may proceed for the sender's current code.
pub struct PairingGate {
    code: Option<PairingCode>,
    expires_at: Instant,
    attempts: u32,
    /// Counts issued codes, so that an attempt cannot use up a newer code.
    generation: u64,
}

/// A counted attempt at one particular code.
pub struct Attempt {
    pub code: PairingCode,
    generation: u64,
}

impl PairingGate {
    /// A gate that admits nobody until a code is issued.
    pub fn closed() -> Self {
        Self { code: None, expires_at: Instant::now(), attempts: 0, generation: 0 }
    }

    /// Issues a new code, which invalidates the previous one.
    pub fn issue(&mut self, lifetime: Duration, now: Instant) -> Result<PairingCode> {
        let code = PairingCode::generate()?;
        *self = Self { code: Some(code.clone()), expires_at: now + lifetime, attempts: 0, generation: self.generation + 1 };
        Ok(code)
    }

    /// Starts an attempt. It is counted here, before anything is answered, so attempts that
    /// run in parallel or are broken off cannot exceed the limit.
    pub fn begin_attempt(&mut self, now: Instant) -> Result<Attempt> {
        self.check(now)?;
        let code = self.code.clone().ok_or(ErrorCode::Busy)?;
        self.attempts += 1;
        Ok(Attempt { code, generation: self.generation })
    }

    /// Uses up the code after a correct attempt. Fails if another attempt was first or the
    /// code expired or was replaced in the meantime.
    pub fn redeem(&mut self, attempt: &Attempt, now: Instant) -> Result<()> {
        if attempt.generation != self.generation {
            return Err(ErrorCode::CodeExpired.into());
        }
        if now >= self.expires_at && self.code.is_some() {
            return Err(ErrorCode::CodeExpired.into());
        }
        self.code.take().map(drop).ok_or_else(|| ErrorCode::Busy.into())
    }

    /// Reports why the current code can no longer be used, if that is so.
    pub fn check(&self, now: Instant) -> Result<()> {
        if self.code.is_some() && now >= self.expires_at {
            return Err(ErrorCode::CodeExpired.into());
        }
        if self.code.is_some() && self.attempts >= MAX_ATTEMPTS {
            return Err(ErrorCode::TooManyAttempts.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const LIFETIME: Duration = Duration::from_secs(300);

    #[test]
    fn codes_have_six_digits_and_vary() {
        let codes: HashSet<String> =
            (0..500).map(|_| PairingCode::generate().unwrap().digits().to_owned()).collect();
        assert!(codes.iter().all(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit())));
        assert!(codes.len() > 480, "only {} different codes in 500", codes.len());
    }

    #[test]
    fn parsing_accepts_only_six_digits() {
        assert_eq!(PairingCode::parse(" 482 913 ").unwrap().digits(), "482913");
        for bad in ["", "12345", "1234567", "12345a", "١٢٣٤٥٦"] {
            assert_eq!(PairingCode::parse(bad).unwrap_err().code, ErrorCode::InvalidCode);
        }
    }

    #[test]
    fn debug_output_hides_the_code() {
        let code = PairingCode::parse("482913").unwrap();
        assert!(!format!("{code:?}").contains("482913"));
    }

    #[test]
    fn code_expires() {
        let now = Instant::now();
        let mut gate = PairingGate::closed();
        gate.issue(LIFETIME, now).unwrap();
        let attempt = gate.begin_attempt(now + LIFETIME - Duration::from_millis(1)).unwrap();
        assert_eq!(gate.begin_attempt(now + LIFETIME).err().unwrap().code, ErrorCode::CodeExpired);
        assert_eq!(gate.redeem(&attempt, now + LIFETIME).unwrap_err().code, ErrorCode::CodeExpired);
    }

    #[test]
    fn attempts_are_limited_and_reset_by_a_new_code() {
        let now = Instant::now();
        let mut gate = PairingGate::closed();
        gate.issue(LIFETIME, now).unwrap();
        for _ in 0..MAX_ATTEMPTS {
            gate.begin_attempt(now).unwrap();
        }
        assert_eq!(gate.begin_attempt(now).err().unwrap().code, ErrorCode::TooManyAttempts);
        gate.issue(LIFETIME, now).unwrap();
        assert!(gate.begin_attempt(now).is_ok());
    }

    #[test]
    fn a_code_works_once() {
        let now = Instant::now();
        let mut gate = PairingGate::closed();
        gate.issue(LIFETIME, now).unwrap();
        let attempt = gate.begin_attempt(now).unwrap();
        gate.redeem(&attempt, now).unwrap();
        assert_eq!(gate.redeem(&attempt, now).unwrap_err().code, ErrorCode::Busy);
        assert_eq!(gate.begin_attempt(now).err().unwrap().code, ErrorCode::Busy);
    }

    #[test]
    fn a_replaced_code_no_longer_works() {
        let now = Instant::now();
        let mut gate = PairingGate::closed();
        gate.issue(LIFETIME, now).unwrap();
        let old = gate.begin_attempt(now).unwrap();
        gate.issue(LIFETIME, now).unwrap();
        assert_eq!(gate.redeem(&old, now).unwrap_err().code, ErrorCode::CodeExpired);
        let new = gate.begin_attempt(now).unwrap();
        assert!(gate.redeem(&new, now).is_ok());
    }
}
