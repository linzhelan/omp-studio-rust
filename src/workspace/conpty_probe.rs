//! portable-pty 0.9 enables PSEUDOCONSOLE_INHERIT_CURSOR on Windows.
//! A freshly opened (empty) Studio screen replies to the initial CSI 6 n
//! on the reader/writer threads, before waiting for a UI poll.
//! Do not interpret escape bytes inside OSC/DCS payloads or answer queries
//! printed later by an arbitrary program. This is the startup handshake,
//! not a general terminal query engine.

#[derive(Clone, Copy)]
enum State {
    Ground,
    Escape,
    Intermediate,
    Csi {
        exact_six: bool,
        has_parameter: bool,
    },
    String {
        osc: bool,
        escaped: bool,
    },
}

pub(super) struct StartupCursorProbe {
    state: State,
    remaining: usize,
    finished: bool,
}

impl Default for StartupCursorProbe {
    fn default() -> Self {
        Self {
            state: State::Ground,
            remaining: 8192,
            finished: false,
        }
    }
}
impl StartupCursorProbe {
    pub(super) fn finished(&self) -> bool {
        self.finished
    }
    /// Recognize only an initial, complete CSI 6 n outside control strings.
    /// The new terminal cursor is (1,1); answer once, across pipe chunks.
    pub(super) fn feed(&mut self, bytes: &[u8]) -> bool {
        for &b in bytes {
            if self.finished || self.remaining == 0 {
                self.finished = true;
                return false;
            }
            self.remaining -= 1;
            self.state = match self.state {
                State::Ground => match b {
                    0x1b => State::Escape,
                    0x00..=0x1f | 0x7f => State::Ground,
                    _ => {
                        self.finished = true;
                        return false;
                    }
                },
                State::Escape => match b {
                    b'[' => State::Csi {
                        exact_six: true,
                        has_parameter: false,
                    },
                    b']' => State::String {
                        osc: true,
                        escaped: false,
                    },
                    b'P' | b'_' | b'^' | b'X' => State::String {
                        osc: false,
                        escaped: false,
                    },
                    0x20..=0x2f => State::Intermediate,
                    0x1b => State::Escape,
                    0x18 | 0x1a => State::Ground,
                    0x00..=0x1f => State::Escape,
                    _ => State::Ground,
                },
                State::Intermediate => match b {
                    0x20..=0x2f => State::Intermediate,
                    0x1b => State::Escape,
                    0x18 | 0x1a => State::Ground,
                    0x00..=0x1f => State::Intermediate,
                    _ => State::Ground,
                },
                State::Csi {
                    exact_six,
                    has_parameter,
                } => match b {
                    b'n' if exact_six && has_parameter => {
                        self.finished = true;
                        return true;
                    }
                    0x40..=0x7e => State::Ground,
                    0x20..=0x3f => State::Csi {
                        exact_six: exact_six && !has_parameter && b == b'6',
                        has_parameter: true,
                    },
                    0x1b => State::Escape,
                    0x18 | 0x1a => State::Ground,
                    0x00..=0x1f => State::Csi {
                        exact_six,
                        has_parameter,
                    },
                    _ => State::Ground,
                },
                State::String { osc, escaped } => match b {
                    b'\\' if escaped => State::Ground,
                    0x07 if osc => State::Ground,
                    0x18 | 0x1a => State::Ground,
                    0x1b => State::String { osc, escaped: true },
                    _ => State::String {
                        osc,
                        escaped: false,
                    },
                },
            };
        }
        if self.remaining == 0 {
            self.finished = true;
        }
        false
    }
}

/// Give the cursor handshake priority over queued keyboard/paste input. The
/// writer waits at most one second before allowing a silent application to
/// receive ordinary input. If ConPTY requests the cursor later, the pending
/// control channel is still serviced independently of normal input traffic.
pub(super) fn write_input(
    mut writer: impl std::io::Write,
    input: std::sync::mpsc::Receiver<Vec<u8>>,
    probe: std::sync::mpsc::Receiver<bool>,
) {
    use std::{
        sync::mpsc::{RecvTimeoutError, TryRecvError},
        time::Duration,
    };
    let mut awaiting = true;
    match probe.recv_timeout(Duration::from_secs(1)) {
        Ok(needed) => {
            awaiting = false;
            if needed
                && writer
                    .write_all(b"\x1b[1;1R")
                    .and_then(|_| writer.flush())
                    .is_err()
            {
                return;
            }
        }
        Err(RecvTimeoutError::Disconnected) => awaiting = false,
        Err(RecvTimeoutError::Timeout) => {}
    }
    loop {
        let bytes = if awaiting {
            match input.recv_timeout(Duration::from_millis(25)) {
                Ok(bytes) => Some(bytes),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    // The view can close before the initial query arrives.
                    if let Ok(true) = probe.recv_timeout(Duration::from_secs(2)) {
                        let _ = writer.write_all(b"\x1b[1;1R").and_then(|_| writer.flush());
                    }
                    return;
                }
            }
        } else {
            match input.recv() {
                Ok(bytes) => Some(bytes),
                Err(_) => return,
            }
        };
        if awaiting {
            match probe.try_recv() {
                Ok(needed) => {
                    awaiting = false;
                    if needed
                        && writer
                            .write_all(b"\x1b[1;1R")
                            .and_then(|_| writer.flush())
                            .is_err()
                    {
                        return;
                    }
                }
                Err(TryRecvError::Disconnected) => awaiting = false,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(bytes) = bytes {
            if writer
                .write_all(&bytes)
                .and_then(|_| writer.flush())
                .is_err()
            {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{StartupCursorProbe, write_input};
    #[test]
    fn startup_report_precedes_user_input() {
        let (probe_tx, probe) = std::sync::mpsc::sync_channel(1);
        let (input_tx, input) = std::sync::mpsc::sync_channel(1);
        input_tx.send(b"hello".to_vec()).unwrap();
        probe_tx.send(true).unwrap();
        drop(input_tx);
        drop(probe_tx);
        let mut output = Vec::new();
        write_input(&mut output, input, probe);
        assert_eq!(output, b"\x1b[1;1Rhello");
        let (probe_tx, probe) = std::sync::mpsc::sync_channel(1);
        let (input_tx, input) = std::sync::mpsc::sync_channel(1);
        input_tx.send(b"ordinary".to_vec()).unwrap();
        probe_tx.send(false).unwrap();
        drop(input_tx);
        drop(probe_tx);
        let mut output = Vec::new();
        write_input(&mut output, input, probe);
        assert_eq!(output, b"ordinary");
    }

    #[test]
    fn recognizes_split_startup_cursor_request_once() {
        let mut probe = StartupCursorProbe::default();
        assert!(!probe.feed(b"\x1b[?25l\x1b["));
        assert!(!probe.feed(b"6"));
        assert!(probe.feed(b"n"));
        assert!(probe.finished());
        assert!(!probe.feed(b"\x1b[6n"));
    }

    #[test]
    fn ignores_terminal_strings_nonmatching_csi_and_visible_output() {
        let mut probe = StartupCursorProbe::default();
        assert!(!probe.feed(b"\x1b]0;ignored \x1b[6n\x07\x1bPignore\x1b[6n\x1b\\"));
        assert!(!probe.feed(b"\x1b[5n\x1b[?6n"));
        assert!(probe.feed(b"\x1b[6n"));
        let mut visible = StartupCursorProbe::default();
        assert!(!visible.feed(b"normal shell output\x1b[6n"));
        assert!(visible.finished());
        let mut long = StartupCursorProbe::default();
        assert!(!long.feed(&[0u8; 8192]));
        assert!(long.finished());
        assert!(!long.feed(b"\x1b[6n"));
    }
}
