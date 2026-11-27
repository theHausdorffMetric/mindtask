//! Deferred standard output for the CLI.
//!
//! Every command writes its output through [`say!`] and [`say_raw!`] into a
//! buffer that [`run`](super::run) writes to stdout once the command is done.
//! Two things follow:
//!
//! - A write command saves before anything reaches stdout. A closed pipe
//!   (`mindtask task add … | head -0`) can no longer abort the command between
//!   "Added task 5" and the save, and a save that fails discards the success
//!   message instead of printing it above the error.
//! - A reader that closes the pipe early (`mindtask report | head -20`) ends
//!   the command quietly with exit 0 instead of a panic with exit 101.
//!
//! The buffer holds one command's output; at 50,000 tasks that is a few MB.
//! This is the 0.14.1 stopgap; the 0.15.0 plan replaces it with printers that
//! take a writer.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::io::{self, Write as _};

thread_local! {
    static BUFFER: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Append formatted text to the buffer. Used by the macros.
pub fn push(args: std::fmt::Arguments<'_>) {
    BUFFER.with(|b| {
        // Writing into a String cannot fail.
        let _ = b.borrow_mut().write_fmt(args);
    });
}

/// Drop everything buffered so far: the command's output described work that
/// did not persist.
pub fn discard() {
    BUFFER.with(|b| b.borrow_mut().clear());
}

/// Write the buffer to stdout and empty it. A closed pipe is not an error: the
/// reader has all it wanted.
pub fn flush() -> io::Result<()> {
    let text = BUFFER.with(|b| std::mem::take(&mut *b.borrow_mut()));
    if text.is_empty() {
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

/// `println!` into the deferred output buffer.
macro_rules! say {
    () => {
        $crate::cli::out::push(format_args!("\n"))
    };
    ($($arg:tt)*) => {{
        $crate::cli::out::push(format_args!($($arg)*));
        $crate::cli::out::push(format_args!("\n"));
    }};
}

/// `print!` into the deferred output buffer.
macro_rules! say_raw {
    ($($arg:tt)*) => {
        $crate::cli::out::push(format_args!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take() -> String {
        BUFFER.with(|b| std::mem::take(&mut *b.borrow_mut()))
    }

    #[test]
    fn say_appends_lines_and_say_raw_appends_text() {
        discard();
        say!("a {}", 1);
        say!();
        say_raw!("b");
        say_raw!("{}\n", 'c');
        assert_eq!(take(), "a 1\n\nbc\n");
    }

    #[test]
    fn discard_drops_buffered_output() {
        say!("lost");
        discard();
        assert_eq!(take(), "");
    }
}
