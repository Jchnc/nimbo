//! Password key derivation with Argon2id.

use std::time::{Duration, Instant};

use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::error::{Result, VaultError};
use crate::key::{KEY_LEN, random_bytes};

/// Length in bytes of the random salt.
pub(crate) const SALT_LEN: usize = 16;

/// Upper bounds applied to parameters read from disk, so a tampered vault file
/// cannot make the application allocate gigabytes or spin for minutes.
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_ITERATIONS: u32 = 16;
const MAX_PARALLELISM: u32 = 16;

/// Argon2id cost parameters, stored in the vault file so they can change later.
///
/// The defaults are 256 MiB, 3 passes and 1 lane. The OWASP minimum for
/// Argon2id is 19 MiB with 2 passes; the memory was raised until a derivation
/// took about 0.4 s on a current 16-thread desktop CPU (`kdf_calibrate`
/// example), the time budget of an unlock. Slower machines take longer;
/// [`KdfParams::measure`] times it on the running machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory cost in KiB.
    pub memory_kib: u32,
    /// Number of passes over the memory.
    pub iterations: u32,
    /// Degree of parallelism (lanes).
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl KdfParams {
    /// Parameters used when the App Lock is enabled.
    pub const DEFAULT: Self = Self {
        memory_kib: 256 * 1024,
        iterations: 3,
        parallelism: 1,
    };

    /// Builds parameters, checking them against what Argon2 and the vault accept.
    ///
    /// # Errors
    /// [`VaultError::InvalidParams`] when a value is out of range.
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Result<Self> {
        let params = Self {
            memory_kib,
            iterations,
            parallelism,
        };
        params.validate()?;
        Ok(params)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.memory_kib > MAX_MEMORY_KIB
            || self.iterations > MAX_ITERATIONS
            || self.parallelism > MAX_PARALLELISM
        {
            return Err(VaultError::InvalidParams(format!(
                "at most {MAX_MEMORY_KIB} KiB, {MAX_ITERATIONS} passes and {MAX_PARALLELISM} lanes"
            )));
        }
        self.to_argon2().map(drop)
    }

    fn to_argon2(self) -> Result<Argon2<'static>> {
        let params = Params::new(
            self.memory_kib,
            self.iterations,
            self.parallelism,
            Some(KEY_LEN),
        )
        .map_err(|error| VaultError::InvalidParams(error.to_string()))?;
        Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
    }

    /// Times one derivation with these parameters.
    ///
    /// Blocking and memory hungry; call it from a worker thread. Use it to
    /// decide whether the defaults should change on slow hardware.
    pub fn measure(&self) -> Result<Duration> {
        let started = Instant::now();
        derive(self, &[0; SALT_LEN], "benchmark")?;
        Ok(started.elapsed())
    }
}

/// Generates a fresh random salt.
pub(crate) fn random_salt() -> Result<[u8; SALT_LEN]> {
    let mut salt = [0u8; SALT_LEN];
    random_bytes(&mut salt)?;
    Ok(salt)
}

/// Derives the 32-byte password key.
///
/// This blocks for the whole derivation (hundreds of milliseconds and the
/// configured memory); never call it on an async executor thread.
pub(crate) fn derive(
    params: &KdfParams,
    salt: &[u8],
    password: &str,
) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    params
        .to_argon2()?
        .hash_password_into(password.as_bytes(), salt, out.as_mut_slice())
        .map_err(|error| VaultError::Kdf(error.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_parameters_are_valid() {
        KdfParams::DEFAULT.validate().unwrap();
    }

    #[test]
    fn out_of_range_parameters_are_rejected() {
        assert!(KdfParams::new(2 * 1024 * 1024, 3, 1).is_err());
        assert!(KdfParams::new(64, 99, 1).is_err());
        assert!(KdfParams::new(4, 1, 1).is_err(), "below Argon2's minimum");
        assert!(KdfParams::new(64, 0, 1).is_err());
    }

    #[test]
    fn derivation_is_deterministic_and_salted() {
        let params = KdfParams::new(64, 1, 1).unwrap();
        let a = derive(&params, &[1; SALT_LEN], "pw").unwrap();
        assert_eq!(*a, *derive(&params, &[1; SALT_LEN], "pw").unwrap());
        assert_ne!(*a, *derive(&params, &[2; SALT_LEN], "pw").unwrap());
        assert_ne!(*a, *derive(&params, &[1; SALT_LEN], "pW").unwrap());
    }

    /// Reference run so parameter drift is noticed. Slow in debug builds.
    #[test]
    #[ignore = "reports the cost of the default parameters"]
    fn default_parameters_cost() {
        let time = KdfParams::DEFAULT.measure().unwrap();
        eprintln!("Argon2id {:?}: {time:?}", KdfParams::DEFAULT);
    }
}
