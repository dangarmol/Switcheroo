//! A small arrow-key menu for the terminal, without dependencies: `stty`
//! switches the terminal to raw mode, and the menu redraws itself with ANSI
//! escape codes.

use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
enum Key {
    Up,
    Down,
    Enter,
    Cancel,
    Other,
}

fn read_byte(input: &mut impl Read) -> Option<u8> {
    let mut byte = [0];
    match input.read(&mut byte) {
        Ok(1) => Some(byte[0]),
        _ => None,
    }
}

/// Reads one key press. End of input counts as cancel.
fn read_key(input: &mut impl Read) -> Key {
    match read_byte(input) {
        None | Some(b'q') | Some(3) | Some(4) => Key::Cancel, // 3: Ctrl-C, 4: Ctrl-D
        Some(b'\r') | Some(b'\n') => Key::Enter,
        Some(b'k') => Key::Up,
        Some(b'j') => Key::Down,
        // Arrow keys: ESC [ A/B, or ESC O A/B in application mode.
        Some(0x1b) => match (read_byte(input), read_byte(input)) {
            (Some(b'[' | b'O'), Some(b'A')) => Key::Up,
            (Some(b'[' | b'O'), Some(b'B')) => Key::Down,
            _ => Key::Other,
        },
        Some(_) => Key::Other,
    }
}

fn draw(output: &mut impl Write, items: &[&str], selected: usize) -> std::io::Result<()> {
    for (index, item) in items.iter().enumerate() {
        let marker = if index == selected { ">" } else { " " };
        // Carriage returns too: in raw mode "\n" does not return the cursor.
        write!(output, "\r\x1b[2K {marker} {item}\r\n")?;
    }
    output.flush()
}

/// Shows `items` under `title` and lets the user pick one with the arrow keys
/// (or j/k) and Enter. Returns `None` if they cancel with q or Ctrl-C.
pub fn choose(
    title: &str,
    items: &[&str],
    input: &mut impl Read,
    output: &mut impl Write,
) -> std::io::Result<Option<usize>> {
    let mut selected = 0;
    write!(output, "{title}\r\n")?;
    draw(output, items, selected)?;
    loop {
        match read_key(input) {
            Key::Up => selected = (selected + items.len() - 1) % items.len(),
            Key::Down => selected = (selected + 1) % items.len(),
            Key::Enter => return Ok(Some(selected)),
            Key::Cancel => return Ok(None),
            Key::Other => continue,
        }
        // Move back up over the items and draw them again.
        write!(output, "\x1b[{}A", items.len())?;
        draw(output, items, selected)?;
    }
}

/// `choose` on the real terminal: stdin in raw mode, the menu on stderr.
pub fn choose_on_terminal(title: &str, items: &[&str]) -> Result<Option<usize>, String> {
    if !std::io::stdin().is_terminal() {
        return Err("the menu needs a terminal".into());
    }
    // Save the terminal settings to restore them afterwards. `output()` would
    // give stty no stdin, so it could not see the terminal: inherit it.
    let saved = Command::new("stty")
        .arg("-g")
        .stdin(Stdio::inherit())
        .output()
        .map_err(|err| format!("running stty: {err}"))?;
    let saved = String::from_utf8_lossy(&saved.stdout).trim().to_string();
    if saved.is_empty() {
        return Err("could not read the terminal settings with stty".into());
    }
    let _ = Command::new("stty").args(["raw", "-echo"]).status();
    let mut stderr = std::io::stderr();
    let _ = write!(stderr, "\x1b[?25l"); // hide the cursor

    let result = choose(title, items, &mut std::io::stdin().lock(), &mut stderr);

    let _ = write!(stderr, "\x1b[?25h");
    let _ = Command::new("stty").arg(&saved).status();
    result.map_err(|err| format!("showing the menu: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: [&str; 3] = ["Alpha", "Beta", "Gamma"];

    fn pick(keys: &[u8]) -> (Option<usize>, String) {
        let mut output = Vec::new();
        let choice = choose("Pick one:", &ITEMS, &mut &keys[..], &mut output).unwrap();
        (choice, String::from_utf8(output).unwrap())
    }

    #[test]
    fn enter_picks_the_first_item_by_default() {
        assert_eq!(pick(b"\r").0, Some(0));
        assert_eq!(pick(b"\n").0, Some(0));
    }

    #[test]
    fn arrow_keys_move_the_selection() {
        assert_eq!(pick(b"\x1b[B\x1b[B\r").0, Some(2));
        assert_eq!(pick(b"\x1b[B\x1b[B\x1b[A\r").0, Some(1));
        assert_eq!(pick(b"\x1bOB\r").0, Some(1));
    }

    #[test]
    fn j_and_k_move_too_and_other_keys_are_ignored() {
        assert_eq!(pick(b"jxjk\r").0, Some(1));
    }

    #[test]
    fn the_selection_wraps_around() {
        assert_eq!(pick(b"\x1b[A\r").0, Some(2));
        assert_eq!(pick(b"jjj\r").0, Some(0));
    }

    #[test]
    fn q_ctrl_c_and_end_of_input_cancel() {
        assert_eq!(pick(b"jq").0, None);
        assert_eq!(pick(b"\x03").0, None);
        assert_eq!(pick(b"j").0, None);
    }

    #[test]
    fn draws_the_title_and_marks_the_selected_item() {
        let (_, output) = pick(b"j\r");
        assert!(output.starts_with("Pick one:"));
        assert!(output.contains(" > Alpha"));
        // After moving down, the menu is redrawn with Beta marked.
        let redraw = output.rsplit("\x1b[3A").next().unwrap();
        assert!(
            redraw.contains(" > Beta") && redraw.contains("   Alpha"),
            "{redraw:?}"
        );
    }
}
