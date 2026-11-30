//! Text written with BBCode, as plain text.
//!
//! Reviews on Steam are written with square-bracket marks: `[h1]`, `[b]`, `[list]`
//! with `[*]` items, `[url=...]`, `[spoiler]`, `[quote]`, `[table]`. Shown as they
//! come they are noise. Here the marks go and what they meant stays as far as plain
//! text can say it: a heading is a line of its own, a list item a bullet, a link
//! its words, a table one row to a line. What is hidden as a spoiler stays hidden.
//!
//! Only marks that are BBCode are taken out. Square brackets a person simply
//! wrote (`[sic]`, `[EU server]`) are theirs and stay.

/// The marks that are taken out without a trace: they only change how text looks.
const LOOKS: [&str; 12] = ["b", "i", "u", "s", "strike", "code", "noparse", "c", "center", "color", "size", "font"];

/// Marks that put what they hold on lines of its own.
const BLOCKS: [&str; 10] = ["h1", "h2", "h3", "list", "olist", "quote", "table", "tr", "p", "hr"];

/// What stands where a spoiler was.
const HIDDEN: &str = "(spoiler hidden)"; // (not shown)

/// What a mark is called: `h1` for `[h1]` and `[/h1]`, `url` for `[url=https://…]`.
fn name_of(mark: &str) -> String {
    mark.trim_start_matches('/').split(['=', ' ']).next().unwrap_or("").to_lowercase()
}

/// BBCode as plain text. Text without any is returned as it is, but for its ends.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // Inside a spoiler nothing is kept; inside an image mark, the address is dropped.
    let mut hidden = 0usize;
    let mut skipping_image = false;
    let mut link: Option<String> = None;
    let mut link_start = 0usize;
    while let Some(open) = rest.find('[') {
        let before = &rest[..open];
        if hidden == 0 && !skipping_image {
            out.push_str(before);
        }
        let after = &rest[open + 1..];
        let Some(close) = after.find(']').filter(|at| *at <= 300 && !after[..*at].contains('[')) else {
            if hidden == 0 && !skipping_image {
                out.push('[');
            }
            rest = after;
            continue;
        };
        let mark = &after[..close];
        let closing = mark.starts_with('/');
        let name = name_of(mark);
        rest = &after[close + 1..];
        match name.as_str() {
            "spoiler" => {
                if closing {
                    hidden = hidden.saturating_sub(1);
                } else {
                    if hidden == 0 {
                        // (not shown) as one of the store's own texts: it stands inside
                        // a review's words, which are in whatever language they were written.
                        out.push_str(HIDDEN);
                    }
                    hidden += 1;
                }
            }
            _ if hidden > 0 => {}
            "img" => skipping_image = !closing,
            // An item starts a line of its own; where it already stands at the
            // start of one, no empty line is put before it.
            "*" => {
                let at_line_start = out.trim_end_matches(' ').ends_with('\n') || out.is_empty();
                out.push_str(if at_line_start { "•  " } else { "\n•  " });
            }
            "td" | "th" => {
                if closing {
                    out.push_str("  ");
                }
            }
            "url" => {
                if closing {
                    // A link with no words of its own was only its address: kept.
                    // One with words keeps the words.
                    if let Some(address) = link.take() {
                        if out[link_start.min(out.len())..].trim().is_empty() {
                            out.push_str(&address);
                        }
                    }
                } else {
                    link =
                        Some(mark.split_once('=').map(|(_, address)| address.trim().to_string()).unwrap_or_default());
                    link_start = out.len();
                }
            }
            known if LOOKS.contains(&known) => {}
            // A heading stands apart from what follows it, by an empty line.
            "h1" | "h2" | "h3" => out.push_str("\n\n"),
            known if BLOCKS.contains(&known) => out.push('\n'),
            // Not a mark this knows: the person's own brackets, put back.
            _ => {
                out.push('[');
                out.push_str(mark);
                out.push(']');
            }
        }
    }
    if hidden == 0 && !skipping_image {
        out.push_str(rest);
    }
    // Lines tidied: no trailing spaces, and never more than one empty line together.
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines().map(str::trim_end) {
        let line = line.trim_start_matches(' ');
        if line.is_empty() && lines.last().is_none_or(|last| last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_written_with_marks_reads_as_plain_text() {
        let review = "[h1]Great farm game[/h1]\n[b]Pros:[/b]\n[list]\n[*]Calm [i]music[/i]\n[*]Lots to do\n[/list]\nSee [url=https://example.com/guide]my guide[/url] or [url]https://example.com[/url].\n[quote=someone]It never ends[/quote]\nThe ending: [spoiler]you win [b]everything[/b][/spoiler]. [hr]\n[img]https://example.com/a.png[/img]Done.";
        assert_eq!(
            plain(review),
            "Great farm game\n\nPros:\n\n•  Calm music\n•  Lots to do\n\nSee my guide or https://example.com.\n\nIt never ends\n\nThe ending: (spoiler hidden).\n\nDone."
        );
    }

    #[test]
    fn a_table_is_a_row_to_a_line_and_a_persons_own_brackets_stay() {
        let table = "[table][tr][th]Mode[/th][th]Hours[/th][/tr][tr][td]Story[/td][td]40[/td][/tr][/table]";
        assert_eq!(plain(table), "Mode  Hours\n\nStory  40");
        assert_eq!(plain("Plays fine [sic] on the [EU server] :]"), "Plays fine [sic] on the [EU server] :]");
        assert_eq!(plain("An unclosed [b mark and a lone ["), "An unclosed [b mark and a lone [");
        assert_eq!(plain("  plain words  "), "plain words");
        assert_eq!(plain(""), "");
    }
}
