use chrono::Local;
use env_filter::Filter;
use log::{Metadata, Record, SetLoggerError};
use std::collections::{HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use typed_builder::TypedBuilder;

const LOG_HISTORY_LIMIT: usize = 1000;
static LOG_HISTORY: OnceLock<Mutex<LogHistory>> = OnceLock::new();

static WARNED_KEYS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// Logs a warning the first time `key` is seen, so per-frame problems do not flood the log.
pub fn warn_once(key: impl Into<String>, message: impl FnOnce() -> String) {
    let warned = WARNED_KEYS.get_or_init(Default::default);
    let first = warned
        .lock()
        .map(|mut keys| keys.insert(key.into()))
        .unwrap_or(false);
    if first {
        log::warn!("{}", message());
    }
}

/// Whether [`warn_once`] has warned under `key`.
#[cfg(any(test, feature = "test-support"))]
pub fn has_warned(key: &str) -> bool {
    WARNED_KEYS
        .get()
        .and_then(|warned| warned.lock().ok().map(|keys| keys.contains(key)))
        .unwrap_or(false)
}

/// One log entry retained for editor console display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: log::Level,
    pub target: String,
    pub message: String,
}

impl LogEntry {
    /// An error of now, for a log file that the logger does not write.
    pub fn error(target: &str, message: &str) -> Self {
        Self {
            timestamp: log_timestamp(),
            level: log::Level::Error,
            target: target.to_owned(),
            message: message.to_owned(),
        }
    }

    fn from_record(record: &Record) -> Self {
        Self {
            timestamp: log_timestamp(),
            level: record.level(),
            target: record.target().to_string(),
            message: record.args().to_string(),
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{} {:<5} {} - {}",
            self.timestamp, self.level, self.target, self.message
        )
    }
}

/// The last [`LOG_HISTORY_LIMIT`] entries of the process.
#[derive(Default)]
struct LogHistory {
    entries: VecDeque<LogEntry>,
    /// How many entries came before the first of them.
    dropped: u64,
}

impl LogHistory {
    fn push(&mut self, entry: LogEntry) {
        if self.entries.len() >= LOG_HISTORY_LIMIT {
            self.entries.pop_front();
            self.dropped += 1;
        }
        self.entries.push_back(entry);
    }

    fn from(&self, number: u64) -> Vec<(u64, LogEntry)> {
        let skipped = number.saturating_sub(self.dropped) as usize;
        let entries = self.entries.iter().enumerate().skip(skipped);
        entries
            .map(|(index, entry)| (self.dropped + index as u64, entry.clone()))
            .collect()
    }
}

/// The retained log entries from the entry `number` on, each with its number. The first
/// entry of the process has the number 0, so a reader that asks for the entries after the
/// last it has gets only the new ones.
pub fn log_entries_from(number: u64) -> Vec<(u64, LogEntry)> {
    LOG_HISTORY
        .get_or_init(Default::default)
        .lock()
        .map(|history| history.from(number))
        .unwrap_or_default()
}

fn push_log_entry(entry: LogEntry) {
    if let Ok(mut history) = LOG_HISTORY.get_or_init(Default::default).lock() {
        history.push(entry);
    }
}

/// Initializes the global logger using a concrete logger implementation.
pub struct Log<T: LoggerImplementation> {
    logger: T,
    file: Option<PathBuf>,
}

impl<T: LoggerImplementation> Log<T> {
    /// Builds and installs the process-wide logger.
    pub fn new(logger: T) -> Self {
        let config = FilterConfig::from_env(&logger.default_filter());
        let filter = config.filter;
        let max_level = filter.filter();
        let log_file_path = logger.log_file_path();
        let mut file_path = None;
        let installed = match logger.log_file(&log_file_path) {
            Ok(file) => {
                let installed =
                    install_logger(MultiSinkLogger::new(filter, file), max_level).is_ok();
                if installed {
                    log::info!(
                        "Logging initialized; max_level={max_level}, file={}",
                        log_file_path.display()
                    );
                    file_path = Some(log_file_path);
                }
                installed
            }
            Err(error) => {
                let stdout_logger = StdoutLogger::new(filter);
                let installed = install_logger(stdout_logger, max_level).is_ok();
                if installed {
                    log::error!("Failed to create file log sink: {error}");
                }
                installed
            }
        };
        if installed {
            for (variable, spec) in &config.applied {
                log::info!("Log filter from {variable}: {spec}");
            }
            for (variable, spec) in &config.rejected {
                log::warn!("Ignoring {variable}={spec}: it is not a valid log filter");
            }
        }
        Self {
            logger,
            file: file_path,
        }
    }

    /// The file it logs to, unless there is none.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Returns the logger configuration used for initialization.
    pub fn logger(&self) -> &T {
        &self.logger
    }
}

/// Supplies log output destinations for [`Log`].
pub trait LoggerImplementation {
    /// Returns the filter directives the environment's are layered over.
    fn default_filter(&self) -> String {
        DEFAULT_FILTER_SPEC.to_string()
    }
    /// Returns the directory where log files should be created.
    fn log_dir(&self) -> io::Result<PathBuf>;
    /// Returns the full file path used by the file sink.
    fn log_file_path(&self) -> PathBuf;
    /// Returns the log file to write to.
    fn log_file(&self, path: &Path) -> io::Result<File>;
}

/// Default filesystem-backed logger configuration.
#[derive(TypedBuilder)]
pub struct DefaultLogger {
    #[builder]
    app_vendor: &'static str,
    #[builder]
    app_name: &'static str,
    /// The directory the `logs` folder is in, or the working directory when
    /// `None`.
    #[builder(default)]
    directory: Option<PathBuf>,
    /// The filter directives the environment's are layered over.
    #[builder(default = DEFAULT_FILTER_SPEC.to_string())]
    default_filter: String,
}

impl LoggerImplementation for DefaultLogger {
    fn default_filter(&self) -> String {
        self.default_filter.clone()
    }

    fn log_dir(&self) -> io::Result<PathBuf> {
        let directory = match &self.directory {
            Some(directory) => directory.clone(),
            None => std::env::current_dir()?,
        };
        let dir = directory.join("logs");
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn log_file_path(&self) -> PathBuf {
        let app_name = self.app_name.to_ascii_lowercase();
        let app_vendor = self.app_vendor.to_ascii_lowercase();
        let file_name = format!("{app_vendor}_{app_name}_{}.log", file_timestamp());
        self.log_dir()
            .unwrap_or_else(|_| PathBuf::from("logs"))
            .join(file_name)
    }

    fn log_file(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new().create(true).append(true).open(path)
    }
}

struct MultiSinkLogger {
    filter: Filter,
    file: Mutex<File>,
}

impl MultiSinkLogger {
    fn new(filter: Filter, file: File) -> Self {
        Self {
            filter,
            file: Mutex::new(file),
        }
    }
}

impl log::Log for MultiSinkLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.filter.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if !self.filter.matches(record) {
            return;
        }
        push_log_entry(LogEntry::from_record(record));
        let stdout_line = format_stdout_record(record);
        let _ = io::stdout().lock().write_all(stdout_line.as_bytes());
        if let Ok(mut file) = self.file.lock() {
            let line = format_file_record(record);
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        let _ = io::stdout().lock().flush();
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

struct StdoutLogger {
    filter: Filter,
}

impl StdoutLogger {
    fn new(filter: Filter) -> Self {
        Self { filter }
    }
}

impl log::Log for StdoutLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.filter.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if self.filter.matches(record) {
            push_log_entry(LogEntry::from_record(record));
            let _ = io::stdout()
                .lock()
                .write_all(format_stdout_record(record).as_bytes());
        }
    }

    fn flush(&self) {
        let _ = io::stdout().lock().flush();
    }
}

/// Logs every later panic as an error with its backtrace, on top of what the process already
/// does with one, since the default hook only writes to stderr.
pub fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        log::error!("{info}\n{backtrace}");
        previous(info);
    }));
}

fn install_logger(
    logger: impl log::Log + 'static,
    max_level: log::LevelFilter,
) -> Result<(), SetLoggerError> {
    log::set_boxed_logger(Box::new(logger)).map(|_| {
        log::set_max_level(max_level);
    })
}

/// The environment variables read for log filter directives, lowest
/// precedence first. Each one is layered over the process's defaults and
/// the variables before it, as described on [`FilterConfig::build`].
const FILTER_ENV: [&str; 2] = ["RUST_LOG", "CALYX_LOG"];

/// The directives a Calyx process starts from unless its
/// [`LoggerImplementation::default_filter`] gives others.
const DEFAULT_FILTER_SPEC: &str =
    "calyx_core=info,calyx_scene=info,calyx_render=info,calyx_engine=info,\
     calyx_editor=info,sandbox=info";

/// The log filter a process installs, with the environment directives that
/// shaped it, logged once the logger is installed.
struct FilterConfig {
    filter: Filter,
    /// Variables whose directives were layered in, with their values.
    applied: Vec<(&'static str, String)>,
    /// Variables whose values did not parse and were ignored.
    rejected: Vec<(&'static str, String)>,
}

impl FilterConfig {
    fn from_env(defaults: &str) -> Self {
        let specs = FILTER_ENV.map(|variable| (variable, std::env::var(variable).ok()));
        Self::build(defaults, &specs)
    }

    /// Layers each `(variable, spec)` over the `defaults` directives in order,
    /// so a later layer takes precedence over an earlier one.
    ///
    /// A directive naming a target (`calyx_engine=debug`) replaces the
    /// earlier directive for the same target and keeps the others, so a
    /// layer only changes the targets it names. A bare level (`off`, `warn`)
    /// sets the level of targets that no directive names, such as
    /// `wgpu_core`, and leaves the Calyx targets of the defaults at theirs:
    /// a machine-wide `RUST_LOG=off,...` set for other tools does not hide
    /// engine records. Name a Calyx target to change its level
    /// (`CALYX_LOG=calyx_engine=off`). An empty or unset variable adds
    /// nothing, and one that does not parse is ignored as a whole.
    fn build(defaults: &str, specs: &[(&'static str, Option<String>)]) -> Self {
        let mut builder = env_filter::Builder::new();
        builder.parse(defaults);
        let mut applied = Vec::new();
        let mut rejected = Vec::new();
        for (variable, spec) in specs {
            let Some(spec) = spec.as_deref().map(str::trim) else {
                continue;
            };
            if spec.is_empty() {
                continue;
            }
            // `try_parse` changes nothing when the spec does not parse.
            if builder.try_parse(spec).is_ok() {
                applied.push((*variable, spec.to_string()));
            } else {
                rejected.push((*variable, spec.to_string()));
            }
        }
        Self {
            filter: builder.build(),
            applied,
            rejected,
        }
    }
}

fn format_stdout_record(record: &Record) -> String {
    let level = format!("{:<5}", record.level());
    format!(
        "{} {}{}{} {} - {}\n",
        log_timestamp(),
        level_color(record.level()),
        level,
        "\x1b[0m",
        record.target(),
        record.args()
    )
}

fn format_file_record(record: &Record) -> String {
    format!(
        "{} {:<5} {} - {}\n",
        log_timestamp(),
        record.level(),
        record.target(),
        record.args()
    )
}

fn level_color(level: log::Level) -> &'static str {
    match level {
        log::Level::Error => "\x1b[1;31m",
        log::Level::Warn => "\x1b[33m",
        log::Level::Info => "\x1b[32m",
        log::Level::Debug => "\x1b[34m",
        log::Level::Trace => "\x1b[90m",
    }
}

fn log_timestamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

fn file_timestamp() -> String {
    Local::now().format("%Y%m%d_%H%M%S%.3f").to_string()
}

#[cfg(test)]
mod tests;
