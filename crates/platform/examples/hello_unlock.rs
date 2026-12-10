//! Manual check of the biometric key protection on this machine.
//!
//! Run it from a terminal and answer the system prompts yourself:
//!
//! ```text
//! cargo run -p nimbo-platform --example hello_unlock
//! ```
//!
//! It checks availability, protects a random secret, releases it, compares the
//! two and deletes the test credential. It uses the account id
//! `nimbo-selftest` and never touches real accounts. Windows asks twice while
//! protecting (the signature is checked for reproducibility) and once while
//! releasing; macOS asks once while releasing.
//!
//! Pass `cancel-test` to see the cancelled-prompt path: dismiss the prompt
//! when it appears.

use std::process::ExitCode;
use std::time::Instant;

use nimbo_platform::biometric::{self, Availability, Error};

/// Account id used for the check. It is removed at the end.
const TEST_ACCOUNT: &str = "nimbo-selftest";

/// Length of the random secret, matching the App Lock account key.
const SECRET_LEN: usize = 32;

fn main() -> ExitCode {
    let cancel_test = std::env::args().nth(1).as_deref() == Some("cancel-test");

    let availability = biometric::availability();
    println!("availability: {availability:?}");
    if !matches!(availability, Availability::Available { .. }) {
        println!("Nothing more to check on this system.");
        return ExitCode::SUCCESS;
    }

    let mut secret = [0u8; SECRET_LEN];
    rand::fill(&mut secret[..]);

    println!("\nProtecting a random {SECRET_LEN}-byte secret. Verify when prompted...");
    let started = Instant::now();
    let blob = match biometric::protect(TEST_ACCOUNT, &secret, None) {
        Ok(blob) => blob,
        Err(error) => return fail("protect", &error),
    };
    println!(
        "protect: ok in {:.1?}, blob is {} bytes (signatures were reproducible)",
        started.elapsed(),
        blob.len()
    );

    let reason = if cancel_test {
        "Nimbo self-test: dismiss this prompt"
    } else {
        "Nimbo self-test: unlock the test account"
    };
    println!("\nReleasing the secret. Verify when prompted...");
    let started = Instant::now();
    let outcome = biometric::release(TEST_ACCOUNT, &blob, reason, None);
    let code = match outcome {
        Ok(released) if released.as_slice() == secret => {
            println!(
                "release: ok in {:.1?}, the secret matches",
                started.elapsed()
            );
            ExitCode::SUCCESS
        }
        Ok(_) => {
            println!("release: FAILED, the secret does not match");
            ExitCode::FAILURE
        }
        Err(Error::Cancelled) if cancel_test => {
            println!("release: cancelled, as expected");
            ExitCode::SUCCESS
        }
        Err(error) => fail("release", &error),
    };

    println!("\nRemoving the test credential...");
    match biometric::remove(TEST_ACCOUNT) {
        Ok(()) => println!("remove: ok"),
        Err(error) => println!("remove: FAILED ({error})"),
    }

    // The blob must be unusable once the platform material is gone.
    match biometric::release(TEST_ACCOUNT, &blob, reason, None) {
        Err(Error::KeyChanged) => println!("after remove: the blob is rejected, as expected"),
        other => println!(
            "after remove: unexpected result {:?}",
            other.map(|_| "secret")
        ),
    }
    code
}

fn fail(step: &str, error: &Error) -> ExitCode {
    println!("{step}: FAILED ({error})");
    println!("Removing any leftover test credential...");
    let _ = biometric::remove(TEST_ACCOUNT);
    ExitCode::FAILURE
}
