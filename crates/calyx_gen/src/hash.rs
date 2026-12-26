//! SHA-256, as lowercase hexadecimal text.

use std::fs::File;
use std::path::Path;

use sha2::{Digest, Sha256};

pub fn of_bytes(bytes: &[u8]) -> String {
    text(Sha256::digest(bytes).as_slice())
}

pub fn of_file(path: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    File::open(path)
        .and_then(|mut file| std::io::copy(&mut file, &mut hasher))
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(text(hasher.finalize().as_slice()))
}

fn text(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
