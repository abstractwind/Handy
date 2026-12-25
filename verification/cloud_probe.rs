/// Count lines that remain non-empty after trimming Unicode whitespace.
pub fn count_nonblank_lines(text: &str) -> usize {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .count()
}

#[cfg(test)]
mod tests {
    use super::count_nonblank_lines;

    #[test]
    fn empty_input_has_zero_nonblank_lines() {
        assert_eq!(count_nonblank_lines(""), 0);
    }

    #[test]
    fn mixed_blank_and_nonblank_lf_lines() {
        let input = "alpha\n\n  \nbeta\n\t\ngamma\n";
        assert_eq!(count_nonblank_lines(input), 3);
    }

    #[test]
    fn crlf_unicode_whitespace_and_final_line_without_newline() {
        let input = "alpha\r\n\u{00A0}\r\nbeta";
        assert_eq!(count_nonblank_lines(input), 2);
    }
}
