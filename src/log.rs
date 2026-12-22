//! Lines for whoever runs the server. Writing them never holds up a request.

use std::fmt::Write as _;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// How many lines may wait to be written. Any more are only counted.
const WAITING: usize = 1024;

/// Hands lines to one thread, which alone waits for whoever reads them.
#[derive(Clone)]
pub(crate) struct Log {
    lines: SyncSender<String>,
    count: Arc<Count>,
}

#[derive(Default)]
struct Count {
    /// Handed over, but not written yet.
    waiting: AtomicUsize,
    /// Lines which found no room.
    dropped: AtomicUsize,
}

impl Log {
    pub(crate) fn to_stderr() -> Log {
        Log::new(std::io::stderr(), WAITING)
    }

    pub(crate) fn new(writer: impl Write + Send + 'static, room: usize) -> Log {
        let (lines, waiting) = sync_channel(room);
        let count = Arc::new(Count::default());
        let log = Log {
            lines,
            count: count.clone(),
        };
        // Without the thread every line is dropped, which is better than no
        // server.
        let _ = std::thread::Builder::new()
            .name("log".into())
            .spawn(move || write_lines(writer, &waiting, &count));
        log
    }

    /// Writes one line.
    pub(crate) fn line(&self, about: &str, msg: &str) {
        self.send(line_of(about, msg));
    }

    /// Writes a line for each of `msgs`. They count as one, so there is room
    /// for all of them.
    pub(crate) fn lines(&self, about: &str, msgs: &[String]) {
        if !msgs.is_empty() {
            self.send(msgs.iter().map(|msg| line_of(about, msg)).collect());
        }
    }

    fn send(&self, text: String) {
        self.count.waiting.fetch_add(1, SeqCst);
        if self.lines.try_send(text).is_err() {
            self.count.waiting.fetch_sub(1, SeqCst);
            self.count.dropped.fetch_add(1, SeqCst);
        }
    }

    /// Waits until everything is written, but no longer than `limit`.
    pub(crate) fn finish(&self, limit: Duration) {
        let start = Instant::now();
        while self.count.waiting.load(SeqCst) > 0 && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn write_lines(mut writer: impl Write, waiting: &Receiver<String>, count: &Count) {
    // There is no one to tell if writing fails.
    for text in waiting {
        let _ = writer.write_all(text.as_bytes());
        let dropped = count.dropped.swap(0, SeqCst);
        if dropped > 0 {
            let msg = format!("{dropped} lines are missing here, as there were too many at once");
            let _ = writer.write_all(line_of("log", &msg).as_bytes());
        }
        let _ = writer.flush();
        count.waiting.fetch_sub(1, SeqCst);
    }
}

fn line_of(about: &str, msg: &str) -> String {
    one_line(&format!("{about}: {msg}")) + "\n"
}

/// Escapes what could end the line, or change how a terminal shows it.
fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for c in text.chars() {
        // The others end lines or change the direction of the text.
        let is_odd = matches!(
            c,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        );
        if c.is_control() || is_odd {
            let _ = write!(line, "{}", c.escape_default());
        } else {
            line.push(c);
        }
    }
    line
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io;
    use std::sync::mpsc::Sender;
    use std::sync::{Mutex, mpsc};

    use super::*;

    /// Keeps what is written, for tests to look at.
    #[derive(Clone, Default)]
    pub(crate) struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Kept {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A pipe which nobody reads until the test drops the sender.
    pub(crate) struct Stuck(Receiver<()>, Kept);

    impl Stuck {
        pub(crate) fn new() -> (Stuck, Sender<()>, Kept) {
            let (free, is_free) = mpsc::channel();
            let kept = Kept::default();
            (Stuck(is_free, kept.clone()), free, kept)
        }
    }

    impl Write for Stuck {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            self.1.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn lines_without_room_are_counted() {
        let (stuck, free, kept) = Stuck::new();
        let log = Log::new(stuck, 2);
        for n in 0..10 {
            log.line("/a", &n.to_string());
        }
        let start = Instant::now();
        log.finish(Duration::from_millis(50));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(kept.text(), "");

        drop(free);
        log.finish(Duration::from_secs(20));
        let text = kept.text();
        let written = text.matches("/a: ").count();
        // The thread may have taken the first out of the queue.
        assert!([2, 3].contains(&written), "{text}");
        let missing = format!("log: {} lines are missing here", 10 - written);
        assert_eq!(text.matches(&missing).count(), 1, "{text}");
    }

    #[test]
    fn many_lines_at_once_have_room() {
        let kept = Kept::default();
        let log = Log::new(kept.clone(), 1);
        let msgs: Vec<String> = (0..5000).map(|n| format!("{n}\n")).collect();
        log.lines("warning", &msgs);
        log.finish(Duration::from_secs(20));
        let text = kept.text();
        assert_eq!(text.lines().count(), 5000);
        assert!(text.ends_with("warning: 4999\\n\n"), "{text:.200}");
    }

    #[test]
    fn a_log_line_is_one_line() {
        let odd = "/a\r\nb\u{1b}[31m\0\u{85}\u{2028}\u{202e}\u{200e}\u{200f}\u{61c} caf\u{e9} \\n";
        assert_eq!(
            one_line(odd),
            "/a\\r\\nb\\u{1b}[31m\\u{0}\\u{85}\\u{2028}\\u{202e}\\u{200e}\\u{200f}\\u{61c} \
             caf\u{e9} \\n"
        );
    }
}
