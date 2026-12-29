//! What the code under test writes into the log.

use std::cell::RefCell;
use std::sync::Once;

thread_local! {
    static LINES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            LINES.with_borrow_mut(|lines| {
                if let Some(lines) = lines {
                    lines.push(record.args().to_string());
                }
            });
        }
    }

    fn flush(&self) {}
}

/// Keeps the lines that this thread logs at the info level and above, without
/// their time, level and target, until it is dropped.
pub struct LogCapture(());

impl LogCapture {
    /// Begins without any lines.
    ///
    /// # Panics
    /// If the process has another logger.
    pub fn start() -> Self {
        static INSTALLED: Once = Once::new();
        INSTALLED.call_once(|| {
            log::set_logger(&CapturingLogger).expect("the tests have no other logger");
            log::set_max_level(log::LevelFilter::Info);
        });
        LINES.set(Some(Vec::new()));
        Self(())
    }

    /// Removes and returns the lines so far.
    pub fn take(&self) -> Vec<String> {
        LINES.with_borrow_mut(|lines| lines.replace(Vec::new()).unwrap_or_default())
    }
}

impl Drop for LogCapture {
    fn drop(&mut self) {
        LINES.set(None);
    }
}
