//! Keeps one row with the account's name above a full-screen terminal agent.
//!
//! The agent is told that the terminal is one row shorter. While it uses the
//! full screen, its rows are moved down by one, and the terminal scrolls only
//! below the first row. Outside full-screen mode nothing is moved, because that
//! would stop the terminal from keeping its scroll history.

use std::io::Write;

const ESC: u8 = 0x1b;
/// Longer sequences are passed on as they are.
const LONGEST: usize = 256;
/// Turns off what a killed agent may have left on: full screen, mouse and focus
/// reports, pasted text marks, special key codes and a hidden cursor.
const RESET: &[u8] = b"\x1b[r\x1b[<u\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\x1b[?1006l\x1b[?1015l\x1b[?2004l\x1b[?1049l\x1b[?25h";

/// Ctrl+Z, in the three ways that terminals send it. An agent in a terminal of
/// its own can't be suspended: it would wait for a shell that isn't there.
const SUSPEND: [&[u8]; 3] = [b"\x1a", b"\x1b[122;5u", b"\x1b[27;5;122~"];

/// The row itself, without its position.
fn row(text: &str, color: &str, columns: usize) -> String {
    let part = |at: usize| color.get(at..at + 2).and_then(|part| u8::from_str_radix(part, 16).ok());
    let (red, green, blue) = match (part(1), part(3), part(5)) {
        (Some(red), Some(green), Some(blue)) => (red, green, blue),
        _ => (0x1d, 0x24, 0x33),
    };
    let brightness = u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114;
    let ink = if brightness > 150_000 { "38;2;0;0;0" } else { "38;2;255;255;255" };
    let text: String = format!(" {text}").chars().take(columns).collect();
    format!("\x1b[0;1;{ink};48;2;{red};{green};{blue}m{text:columns$}\x1b[0m")
}

#[derive(Default)]
enum State {
    #[default]
    Text,
    /// Inside an escape sequence.
    Escape(Vec<u8>),
    /// Inside a title, link or image. `true` after its closing escape character.
    Data(bool),
}

/// Changes what an agent writes, on its way to the terminal.
pub struct Output {
    text: String,
    color: String,
    rows: u16,
    columns: u16,
    state: State,
    full_screen: bool,
    redraw: bool,
}

impl Output {
    pub fn new(text: String, color: String, rows: u16, columns: u16) -> Self {
        Self { text, color, rows, columns, state: State::Text, full_screen: false, redraw: false }
    }

    pub fn is_full_screen(&self) -> bool {
        self.full_screen
    }

    /// The row as an ordinary first line, for agents that don't use the full screen.
    pub fn first_line(&self) -> Vec<u8> {
        format!("{}\r\n", row(&self.text, &self.color, self.columns.into())).into_bytes()
    }

    pub fn resize(&mut self, rows: u16, columns: u16) {
        (self.rows, self.columns) = (rows, columns);
        self.redraw = true;
    }

    /// Leaves the terminal usable if the agent ended without cleaning up.
    pub fn finish(&self) -> &'static [u8] {
        if self.full_screen { RESET } else { b"" }
    }

    pub fn write(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len() + 64);
        for &byte in input {
            match &mut self.state {
                State::Text => {
                    // Never in the middle of a character of several bytes.
                    if self.redraw && byte < 0x80 {
                        self.draw(&mut out);
                    }
                    if byte == ESC {
                        self.state = State::Escape(vec![ESC]);
                    } else {
                        out.push(byte);
                    }
                }
                State::Escape(sequence) => {
                    sequence.push(byte);
                    let first = sequence[1];
                    let done = match first {
                        b'[' => sequence.len() > 2 && (0x40..=0x7e).contains(&byte),
                        // Two-byte sequences may have characters such as ( in between.
                        _ => !(0x20..=0x2f).contains(&byte),
                    };
                    if matches!(first, b']' | b'P' | b'_' | b'^' | b'X') {
                        out.append(sequence);
                        self.state = State::Data(false);
                    } else if done || sequence.len() > LONGEST {
                        let sequence = std::mem::take(sequence);
                        self.state = State::Text;
                        self.sequence(&sequence, &mut out);
                    }
                }
                State::Data(escaped) => {
                    out.push(byte);
                    if byte == 0x07 || (*escaped && byte == b'\\') {
                        self.state = State::Text;
                    } else {
                        *escaped = byte == ESC;
                    }
                }
            }
        }
        out
    }

    fn sequence(&mut self, sequence: &[u8], out: &mut Vec<u8>) {
        if sequence == b"\x1bc" {
            self.full_screen = false;
        }
        let Some((parameters, end)) = control(sequence) else {
            out.extend(sequence);
            return;
        };
        if let Some(modes) = parameters.strip_prefix('?')
            && matches!(end, b'h' | b'l')
            && modes.split(';').any(|mode| matches!(mode, "47" | "1047" | "1049"))
        {
            self.full_screen = end == b'h';
            if self.full_screen {
                out.extend(sequence);
                self.limit(out);
                out.extend(b"\x1b[2;1H");
                self.draw(out);
            } else {
                out.extend(b"\x1b[r");
                out.extend(sequence);
            }
            return;
        }
        if !self.full_screen {
            out.extend(sequence);
            return;
        }
        let number = |index: usize, default: u16| {
            let value = parameters.split(';').nth(index).and_then(|value| value.parse().ok());
            value.filter(|value| *value > 0).unwrap_or(default)
        };
        let last = self.rows.saturating_sub(1);
        match end {
            _ if !parameters.chars().all(|c| c.is_ascii_digit() || c == ';') => out.extend(sequence),
            b'H' | b'f' => {
                let _ = write!(out, "\x1b[{};{}H", number(0, 1).min(last) + 1, number(1, 1));
            }
            b'd' => {
                let _ = write!(out, "\x1b[{}d", number(0, 1).min(last) + 1);
            }
            b'r' => {
                let (top, bottom) = (number(0, 1).min(last), number(1, last).min(last));
                let _ = write!(out, "\x1b[{};{}r\x1b[2;1H", top + 1, bottom + 1);
            }
            b'J' => {
                out.extend(sequence);
                if !matches!(parameters, "" | "0") {
                    self.draw(out);
                }
            }
            _ => out.extend(sequence),
        }
    }

    /// Keeps scrolling below the first row. This also moves the cursor.
    fn limit(&self, out: &mut Vec<u8>) {
        let _ = write!(out, "\x1b[2;{}r", self.rows);
    }

    fn draw(&mut self, out: &mut Vec<u8>) {
        if !self.full_screen {
            self.redraw = false;
            return;
        }
        out.extend(b"\x1b7");
        if std::mem::take(&mut self.redraw) {
            self.limit(out);
        }
        out.extend(b"\x1b[1;1H");
        out.extend(row(&self.text, &self.color, self.columns.into()).as_bytes());
        out.extend(b"\x1b8");
    }
}

/// Splits `ESC [ parameters end`.
fn control(sequence: &[u8]) -> Option<(&str, u8)> {
    let (end, rest) = sequence.strip_prefix(b"\x1b[")?.split_last()?;
    Some((std::str::from_utf8(rest).ok()?, *end))
}

/// Changes what the terminal sends back, such as the row of a mouse click.
#[derive(Default)]
pub struct Input {
    /// The start of a report that was split between two reads.
    held: Vec<u8>,
}

impl Input {
    pub fn write(&mut self, input: &[u8], full_screen: bool) -> Vec<u8> {
        let mut bytes = std::mem::take(&mut self.held);
        bytes.extend(input);
        for key in SUSPEND {
            while let Some(at) = bytes.windows(key.len()).position(|part| part == key) {
                bytes.drain(at..at + key.len());
            }
        }
        if !full_screen {
            return bytes;
        }
        let mut out = Vec::with_capacity(bytes.len());
        let mut rest = &bytes[..];
        while let Some(start) = rest.windows(2).position(|pair| pair == b"\x1b[") {
            out.extend(&rest[..start]);
            rest = &rest[start..];
            // The old mouse report: three bytes after the letter M.
            if rest.starts_with(b"\x1b[M") {
                let Some(report) = rest.get(..6) else { break };
                if report[5] > 33 {
                    out.extend(&report[..5]);
                    out.push(report[5] - 1);
                }
                rest = &rest[6..];
                continue;
            }
            let Some(end) = rest[2..].iter().position(|byte| (0x40..=0x7e).contains(byte)) else {
                break;
            };
            let (sequence, after) = rest.split_at(end + 3);
            report(sequence, &mut out);
            rest = after;
        }
        // Only a report is held back. A lone Escape key must arrive at once.
        if rest.starts_with(b"\x1b[") && (3..32).contains(&rest.len()) {
            self.held = rest.to_vec();
        } else {
            out.extend(rest);
        }
        out
    }
}

fn report(sequence: &[u8], out: &mut Vec<u8>) {
    let up = |row: &str| row.parse::<u16>().ok().map(|row| row.saturating_sub(1));
    let changed = control(sequence).and_then(|(parameters, end)| {
        let parts: Vec<&str> = parameters.split(';').collect();
        match (end, &parts[..]) {
            // A click on the row itself isn't for the agent.
            (b'M' | b'm', [button, column, row]) => Some(match up(row)? {
                0 => String::new(),
                row => format!("\x1b[{button};{column};{row}{}", end as char),
            }),
            // The cursor is never on the first row, where this is a function key.
            (b'R', [row, column]) if *row != "1" => {
                Some(format!("\x1b[{}{};{column}R", if row.starts_with('?') { "?" } else { "" }, {
                    up(row.trim_start_matches('?'))?
                }))
            }
            // The size of the terminal.
            (b't', [kind @ ("8" | "48"), rows, size @ ..]) => {
                Some(format!("\x1b[{kind};{};{}t", up(rows)?, size.join(";")))
            }
            _ => None,
        }
    });
    match changed {
        Some(changed) => out.extend(changed.as_bytes()),
        None => out.extend(sequence),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output() -> Output {
        Output::new("Work - Claude Code".into(), "#2563eb".into(), 30, 40)
    }

    fn full_screen() -> Output {
        let mut output = output();
        output.write(b"\x1b[?1049h");
        output
    }

    fn text(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn leaves_everything_alone_outside_full_screen() {
        let plain = "a\x1b[H\x1b[2J\x1b[1;5r\x1b]0;title\x07é\x1b(B\x1b[?25l";
        assert_eq!(text(output().write(plain.as_bytes())), plain);
    }

    #[test]
    fn entering_full_screen_reserves_and_draws_the_row() {
        let shown = text(output().write(b"\x1b[?1049h"));
        assert!(shown.starts_with("\x1b[?1049h\x1b[2;30r\x1b[2;1H\x1b7\x1b[1;1H"), "{shown:?}");
        assert!(shown.contains(" Work - Claude Code   "));
        assert!(shown.ends_with("\x1b8"));
        assert_eq!(text(full_screen().write(b"\x1b[?1049l")), "\x1b[r\x1b[?1049l");
    }

    #[test]
    fn moves_the_agents_rows_down() {
        for (input, expected) in [
            ("\x1b[H", "\x1b[2;1H"),
            ("\x1b[5;7H", "\x1b[6;7H"),
            ("\x1b[;7f", "\x1b[2;7H"),
            // An agent that uses a very large number means the last row.
            ("\x1b[999;1H", "\x1b[30;1H"),
            ("\x1b[3d", "\x1b[4d"),
            ("\x1b[r", "\x1b[2;30r\x1b[2;1H"),
            ("\x1b[3;9r", "\x1b[4;10r\x1b[2;1H"),
            ("\x1b[2A\x1b[K\x1b[>1u\x1b[J", "\x1b[2A\x1b[K\x1b[>1u\x1b[J"),
            ("\x1b]8;;https://x.com/\x1b\\é", "\x1b]8;;https://x.com/\x1b\\é"),
        ] {
            assert_eq!(text(full_screen().write(input.as_bytes())), expected);
            // The same, one byte at a time.
            let mut slow = full_screen();
            let pieces: Vec<u8> = input.bytes().flat_map(|byte| slow.write(&[byte])).collect();
            assert_eq!(text(pieces), expected);
        }
    }

    #[test]
    fn draws_the_row_again_after_clearing_and_resizing() {
        let mut output = full_screen();
        assert!(text(output.write(b"\x1b[2J")).contains("Work"));
        output.resize(50, 10);
        // Waits for the end of the character.
        assert_eq!(output.write(&"é".as_bytes()[1..]), "é".as_bytes()[1..]);
        let shown = text(output.write(b"x"));
        assert!(shown.starts_with("\x1b7\x1b[2;50r\x1b[1;1H"), "{shown:?}");
        assert!(shown.contains("m Work - Cl\x1b") && shown.ends_with("\x1b8x"), "{shown:?}");
        assert_eq!(output.write(b"x"), b"x");
    }

    #[test]
    fn cleans_up_only_after_an_agent_that_did_not() {
        assert_eq!(output().finish(), b"");
        assert!(full_screen().finish().starts_with(b"\x1b[r"));
    }

    #[test]
    fn moves_reports_from_the_terminal_up() {
        for (input, expected) in [
            ("\x1b[<0;5;9M\x1b[<0;5;9m", "\x1b[<0;5;8M\x1b[<0;5;8m"),
            ("\x1b[<0;5;1Mx", "x"),
            ("\x1b[M !#", "\x1b[M !\""),
            ("\x1b[9;4R", "\x1b[8;4R"),
            ("\x1b[1;2R", "\x1b[1;2R"),
            ("\x1b[8;30;80t", "\x1b[8;29;80t"),
            ("a\x1b[A\x1b[13;2u\x1b", "a\x1b[A\x1b[13;2u\x1b"),
            ("\x1b[", "\x1b["),
        ] {
            assert_eq!(text(Input::default().write(input.as_bytes(), true)), expected);
            assert_eq!(text(Input::default().write(input.as_bytes(), false)), input);
        }
        let suspend = b"a\x1ab\x1b[122;5u\x1b[27;5;122~\x1b[122u";
        assert_eq!(Input::default().write(suspend, false), b"ab\x1b[122u");
        let mut split = Input::default();
        assert_eq!(split.write(b"\x1b[<0;5", true), b"");
        assert_eq!(text(split.write(b";9M", true)), "\x1b[<0;5;8M");
    }
}
