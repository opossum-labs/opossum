use log::{Level, LevelFilter, Log, Metadata, Record};
use std::{cell::RefCell, sync::Once};
use tokio::sync::mpsc;

// A thread-local variable to hold the sender while logging to an HTTP stream.
thread_local! {
    pub (crate) static SENDER: RefCell<Option<mpsc::Sender<String>>> = const {RefCell::new(None)};
}

// The warnings logged on this thread while `capture_warnings` runs.
thread_local! {
    static WARNINGS: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Runs `f` and collects the warnings and errors logged on this thread meanwhile, so that a
/// request can hand them to the GUI, which sees only what a response carries. A capture inside
/// another keeps its warnings to itself.
///
/// # Returns
///
/// What `f` returned, and the messages of the warnings and errors, in the order they were logged.
pub fn capture_warnings<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
    let outer = WARNINGS.with(|cell| cell.replace(Some(Vec::new())));
    let value = f();
    let warnings = WARNINGS
        .with(|cell| cell.replace(outer))
        .unwrap_or_default();
    (value, warnings)
}

// Our custom logger struct.
pub struct SseLogger;

// Implementation of the `log::Log` trait.
impl Log for SseLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        // Log all messages of level INFO or higher.
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            if record.level() <= Level::Warn {
                WARNINGS.with(|cell| {
                    if let Some(warnings) = cell.borrow_mut().as_mut() {
                        warnings.push(record.args().to_string());
                    }
                });
            }
            let log_type = record.level().as_str();
            let log_message = format!("{}##{}", log_type, record.args());

            // Try to send the log message through the thread-local sender.
            let sent = SENDER.with(|cell| {
                if let Some(sender) = cell.borrow().as_ref() {
                    // Use `blocking_send` because we are in a sync context (the logger).
                    // This is safe because the whole operation runs in a blocking thread.
                    return sender.blocking_send(log_message.clone()).is_ok();
                }
                false
            });

            // If it wasn't sent (no sender configured for this thread),
            // just print it to the console as a fallback.
            if !sent {
                println!("{log_message}");
            }
        }
    }
    fn flush(&self) {}
}

// Global static instance of our logger.
static LOGGER: SseLogger = SseLogger;
static INIT: Once = Once::new();

/// Initialize the global logger.
///
/// # Panics
///
/// Panics if the logger could not be initialized.
pub fn init_logger() {
    INIT.call_once(|| {
        log::set_logger(&LOGGER)
            .map(|()| log::set_max_level(LevelFilter::Info))
            .expect("Failed to set logger");
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    use log::{Level, Metadata, Record};
    use tokio::sync::mpsc;

    /// A capture collects the warnings and errors logged meanwhile, not the infos; a capture inside
    /// it keeps its own, and nothing is collected after it.
    #[test]
    fn capture_warnings_collects_what_is_logged_meanwhile() {
        init_logger();
        let (inner, outer) = capture_warnings(|| {
            log::info!("info");
            log::warn!("outer warning");
            let ((), inner) = capture_warnings(|| log::error!("inner error"));
            log::warn!("second outer warning");
            inner
        });
        assert_eq!(outer, vec!["outer warning", "second outer warning"]);
        assert_eq!(inner, vec!["inner error"]);
        log::warn!("not captured");
        assert!(WARNINGS.with(|cell| cell.borrow().is_none()));
    }

    #[test]
    fn test_init_logger_idempotent() {
        // init_logger uses Once internally and can safely be called multiple times
        init_logger();
        init_logger();
    }

    #[test]
    fn test_sse_logger_enabled_levels() {
        let logger = SseLogger;

        let info_meta = Metadata::builder()
            .level(Level::Info)
            .target("test")
            .build();
        let warn_meta = Metadata::builder()
            .level(Level::Warn)
            .target("test")
            .build();
        let error_meta = Metadata::builder()
            .level(Level::Error)
            .target("test")
            .build();
        let debug_meta = Metadata::builder()
            .level(Level::Debug)
            .target("test")
            .build();
        let trace_meta = Metadata::builder()
            .level(Level::Trace)
            .target("test")
            .build();

        assert!(logger.enabled(&info_meta));
        assert!(logger.enabled(&warn_meta));
        assert!(logger.enabled(&error_meta));
        assert!(!logger.enabled(&debug_meta));
        assert!(!logger.enabled(&trace_meta));
    }

    #[test]
    fn test_sse_logger_dispatch_with_channel_and_fallback() {
        let logger = SseLogger;
        init_logger();

        let (tx, mut rx) = mpsc::channel(5);

        // 1. Test dispatch when thread-local SENDER is configured
        SENDER.with(|cell| {
            *cell.borrow_mut() = Some(tx);
        });

        let record = Record::builder()
            .level(Level::Info)
            .args(format_args!("Simulation running"))
            .target("test")
            .build();
        logger.log(&record);

        let message = rx.try_recv().expect("log record should be sent to channel");
        assert_eq!(message, "INFO##Simulation running");

        // 2. Test fallback path when SENDER is cleared
        SENDER.with(|cell| {
            *cell.borrow_mut() = None;
        });

        logger.log(&record);
        logger.flush();
    }
}
