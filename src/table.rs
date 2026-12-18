//! Aligned, coloured columns for `list --usage`.

use std::io::IsTerminal;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Plain,
    Bold,
    Dim,
    Green,
    Yellow,
    Orange,
    Red,
    Purple,
}

impl Style {
    /// The ANSI code that switches it on.
    fn code(self) -> &'static str {
        match self {
            Style::Plain => "0",
            Style::Bold => "1",
            Style::Dim => "2",
            Style::Green => "32",
            Style::Yellow => "33",
            // From the 256 colours: the basic ones have no orange, and their
            // magenta is pink in many themes.
            Style::Orange => "38;5;208",
            Style::Red => "31",
            Style::Purple => "38;5;54",
        }
    }
}

/// Pieces of text, each with its style.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell(pub Vec<(String, Style)>);

impl Cell {
    pub fn new(text: impl Into<String>, style: Style) -> Cell {
        Cell(vec![(text.into(), style)])
    }

    fn width(&self) -> usize {
        self.0.iter().map(|(text, _)| text.chars().count()).sum()
    }
}

/// Whether stdout takes colours: a terminal, unless `NO_COLOR` is set
/// (<https://no-color.org>).
pub fn colours_wanted() -> bool {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    std::io::stdout().is_terminal() && !no_color
}

/// One line per row, each column as wide as its widest cell.
pub fn render<const N: usize>(rows: &[[Cell; N]], colours: bool) -> String {
    let widths: [usize; N] =
        std::array::from_fn(|i| rows.iter().map(|row| row[i].width()).max().unwrap_or(0));
    let mut out = String::new();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            for (text, style) in &cell.0 {
                if colours && *style != Style::Plain {
                    out.push_str(&format!("\x1b[{}m{text}\x1b[0m", style.code()));
                } else {
                    out.push_str(text);
                }
            }
            if i + 1 < N {
                out.push_str(&" ".repeat(widths[i] - cell.width() + 2));
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> [[Cell; 2]; 2] {
        [
            [Cell::new("█░", Style::Red), Cell::new("a", Style::Plain)],
            [Cell::new("long", Style::Plain), Cell::new("b", Style::Dim)],
        ]
    }

    #[test]
    fn aligns_by_characters_not_bytes() {
        assert_eq!(render(&rows(), false), "█░    a\nlong  b\n");
    }

    #[test]
    fn colours_do_not_change_the_alignment() {
        assert_eq!(
            render(&rows(), true),
            "\x1b[31m█░\x1b[0m    a\nlong  \x1b[2mb\x1b[0m\n"
        );
    }
}
