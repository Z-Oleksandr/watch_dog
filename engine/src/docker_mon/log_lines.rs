/// Reassembles a container's TTY output into whole lines.
///
/// Docker writes one timestamped entry per line, but the Docker client hands
/// TTY output over in whatever chunks the socket delivers, so one chunk can
/// hold several lines or end in the middle of one, even inside a multi-byte
/// character. The front-end shows one entry per message, so lines are joined
/// here before they are forwarded. A line that grows past `max_line_bytes`
/// without a newline is forwarded in pieces, which bounds the buffer. No cut is
/// made in front of a `\n`, or in front of a `\r` that lands exactly on the
/// bound, so a line ending in `\n` or `\r\n` keeps its newline; only a run of
/// several `\r` can still be cut. No cut splits a multi-byte character.
pub struct LineAssembler {
    pending: Vec<u8>,
    max_line_bytes: usize,
}

impl LineAssembler {
    pub fn new(max_line_bytes: usize) -> Self {
        Self {
            pending: Vec::new(),
            max_line_bytes: max_line_bytes.max(1),
        }
    }

    /// Adds a chunk and returns every completed line, with its newline, and
    /// every piece cut at the bound.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &byte in chunk {
            if self.must_cut_before(byte) {
                lines.push(self.take_piece());
            }
            self.pending.push(byte);
            if byte == b'\n' {
                lines.push(self.take_all());
            }
        }
        lines
    }

    /// Returns the unterminated rest of the output once the stream has ended.
    pub fn finish(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            None
        } else {
            Some(self.take_all())
        }
    }

    /// A full buffer is cut before the next byte, except in front of a `\n`, or
    /// of a `\r` landing exactly on the bound that may start a `\r\n`.
    fn must_cut_before(&self, byte: u8) -> bool {
        let full = self.pending.len() >= self.max_line_bytes;
        let crlf_at_bound = byte == b'\r' && self.pending.len() == self.max_line_bytes;
        full && byte != b'\n' && !crlf_at_bound
    }

    fn take_all(&mut self) -> String {
        let line = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        line
    }

    /// Cuts the buffer at the bound, keeping an incomplete trailing UTF-8
    /// sequence for the next piece.
    fn take_piece(&mut self) -> String {
        let carried = incomplete_utf8_tail(&self.pending);
        let cut = if carried == self.pending.len() {
            self.pending.len()
        } else {
            self.pending.len() - carried
        };
        let rest = self.pending.split_off(cut);
        let piece = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending = rest;
        piece
    }
}

/// Length of a multi-byte UTF-8 sequence that `bytes` ends in the middle of,
/// or 0 when it ends on a character boundary.
fn incomplete_utf8_tail(bytes: &[u8]) -> usize {
    let lead = bytes
        .iter()
        .rev()
        .take(4)
        .enumerate()
        .find(|(_, &byte)| byte & 0xC0 != 0x80);
    let Some((from_end, &lead)) = lead else {
        return 0;
    };
    let present = from_end + 1;
    let width = if lead >= 0xF0 {
        4
    } else if lead >= 0xE0 {
        3
    } else if lead >= 0xC0 {
        2
    } else {
        1
    };
    if present < width {
        present
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_with_several_lines_yields_each_line() {
        let mut assembler = LineAssembler::new(1024);

        let lines = assembler.push(b"2026-12-18T10:00:00Z one\r\n2026-12-18T10:00:01Z two\r\n");

        assert_eq!(
            lines,
            [
                "2026-12-18T10:00:00Z one\r\n",
                "2026-12-18T10:00:01Z two\r\n"
            ]
        );
        assert_eq!(assembler.finish(), None);
    }

    #[test]
    fn a_line_split_across_chunks_is_joined() {
        let mut assembler = LineAssembler::new(1024);

        assert!(assembler.push(b"2026-12-18T10:00:00Z hel").is_empty());
        let lines = assembler.push(b"lo\n2026-12-18T10:00:01Z ne");

        assert_eq!(lines, ["2026-12-18T10:00:00Z hello\n"]);
        assert_eq!(
            assembler.finish().as_deref(),
            Some("2026-12-18T10:00:01Z ne")
        );
    }

    #[test]
    fn a_multi_byte_character_split_across_chunks_stays_intact() {
        let mut assembler = LineAssembler::new(1024);
        let line = "température 42 °C\n".as_bytes();
        let split = line
            .iter()
            .position(|&byte| byte == 0xC3)
            .expect("the line contains a two-byte character")
            + 1;

        assert!(assembler.push(&line[..split]).is_empty());
        let lines = assembler.push(&line[split..]);

        assert_eq!(lines, ["température 42 °C\n"]);
    }

    #[test]
    fn a_line_without_newline_is_cut_at_the_bound() {
        let mut assembler = LineAssembler::new(4);

        let lines = assembler.push(b"abcdefghij");

        assert_eq!(lines, ["abcd", "efgh"]);
        assert_eq!(assembler.finish().as_deref(), Some("ij"));
    }

    #[test]
    fn an_empty_chunk_yields_nothing() {
        let mut assembler = LineAssembler::new(1024);

        assert!(assembler.push(b"").is_empty());
        assert_eq!(assembler.finish(), None);
    }

    #[test]
    fn a_zero_bound_still_makes_progress() {
        let mut assembler = LineAssembler::new(0);

        assert_eq!(assembler.push(b"ab"), ["a"]);
        assert_eq!(assembler.finish().as_deref(), Some("b"));
    }

    #[test]
    fn a_line_exactly_at_the_bound_keeps_its_newline() {
        let mut assembler = LineAssembler::new(4);

        let lines = assembler.push(b"abcd\nef\n");

        assert_eq!(lines, ["abcd\n", "ef\n"]);
    }

    #[test]
    fn a_crlf_line_exactly_at_the_bound_keeps_its_newline() {
        let mut assembler = LineAssembler::new(4);

        let lines = assembler.push(b"abcd\r\nefgh\rx\n");

        assert_eq!(lines, ["abcd\r\n", "efgh\r", "x\n"]);
    }

    #[test]
    fn a_cut_inside_a_multi_byte_character_carries_it_to_the_next_piece() {
        let mut assembler = LineAssembler::new(4);

        let lines = assembler.push("abcé\n".as_bytes());

        assert_eq!(lines, ["abc", "é\n"]);
    }
}
