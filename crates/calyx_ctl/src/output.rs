//! What `calyx_ctl` prints. `println!` and `eprintln!` panic when the reader
//! at the other end of a pipe has stopped, as `head` does after its last line.

use std::fmt::Display;
use std::io::{ErrorKind, Write};

/// Prints `text` to stdout and returns the exit code: `0`, also when the reader
/// has stopped reading, or `2` when stdout cannot be written for another
/// reason.
pub fn print_output(text: &str) -> i32 {
    match writeln!(std::io::stdout(), "{text}") {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => {
            print_message(format_args!("cannot write the output: {error}"));
            2
        }
        _ => 0,
    }
}

/// Prints `message` to stderr. A message that cannot be written is dropped,
/// since there is nowhere left to say so.
pub fn print_message(message: impl Display) {
    let _ = writeln!(std::io::stderr(), "{message}");
}
