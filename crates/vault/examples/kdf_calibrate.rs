//! Times Argon2id on this machine for a grid of parameters.
//!
//! Run in release mode: `cargo run -p nimbo-vault --release --example kdf_calibrate`.
//! Pick `KdfParams::DEFAULT` so that one derivation takes about 0.3 to 0.5 s on
//! the slowest hardware you want to support.

use nimbo_vault::KdfParams;

const MEMORY_MIB: [u32; 4] = [64, 128, 256, 512];
const ITERATIONS: [u32; 3] = [2, 3, 4];
const RUNS: u32 = 3;

fn main() -> Result<(), nimbo_vault::VaultError> {
    println!("{:>8} {:>6} {:>10}", "MiB", "passes", "median ms");
    for memory in MEMORY_MIB {
        for iterations in ITERATIONS {
            let params = KdfParams::new(memory * 1024, iterations, 1)?;
            let mut times = (0..RUNS)
                .map(|_| params.measure())
                .collect::<Result<Vec<_>, _>>()?;
            times.sort();
            let median = times[times.len() / 2];
            println!(
                "{memory:>8} {iterations:>6} {:>10.0}",
                median.as_secs_f64() * 1e3
            );
        }
    }
    Ok(())
}
