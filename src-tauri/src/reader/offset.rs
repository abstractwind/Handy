//! UTF-16 (AX CFRange) and UTF-8 (Rust `&str`) offset conversion.
//!
//! Accessibility ranges count UTF-16 code units. Rust slices count UTF-8
//! bytes. Newline-normalized indexes must never be used to cut the original
//! document: map them back first, and stop if the mapping is not unique.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetError {
    OutOfBounds,
    TruncatedSurrogate,
    NotCharBoundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocateError {
    Offset(OffsetError),
    NotFound,
    Ambiguous,
    Mismatch,
}

/// Count UTF-16 code units in `text`.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Convert a UTF-16 offset into a UTF-8 byte offset.
///
/// Returns `None` when the offset is past the end or lands inside a
/// surrogate pair.
pub fn utf16_to_utf8(text: &str, utf16_offset: usize) -> Result<usize, OffsetError> {
    if utf16_offset == 0 {
        return Ok(0);
    }
    let mut utf16 = 0usize;
    for (utf8, ch) in text.char_indices() {
        if utf16 == utf16_offset {
            return Ok(utf8);
        }
        let units = ch.len_utf16();
        if utf16 < utf16_offset && utf16 + units > utf16_offset {
            return Err(OffsetError::TruncatedSurrogate);
        }
        utf16 += units;
    }
    if utf16 == utf16_offset {
        Ok(text.len())
    } else {
        Err(OffsetError::OutOfBounds)
    }
}

/// Convert a UTF-8 byte offset into a UTF-16 offset.
pub fn utf8_to_utf16(text: &str, utf8_offset: usize) -> Result<usize, OffsetError> {
    if utf8_offset == 0 {
        return Ok(0);
    }
    if utf8_offset > text.len() {
        return Err(OffsetError::OutOfBounds);
    }
    if !text.is_char_boundary(utf8_offset) {
        return Err(OffsetError::NotCharBoundary);
    }
    Ok(utf16_len(&text[..utf8_offset]))
}

/// Convert an AX CFRange (UTF-16 location + length) into a UTF-8 byte range.
pub fn ax_range_to_utf8(
    text: &str,
    location: i64,
    length: i64,
) -> Result<(usize, usize), OffsetError> {
    if location < 0 || length < 0 {
        return Err(OffsetError::OutOfBounds);
    }
    let start_utf16 = location as usize;
    let end_utf16 = start_utf16
        .checked_add(length as usize)
        .ok_or(OffsetError::OutOfBounds)?;
    let start = utf16_to_utf8(text, start_utf16)?;
    let end = utf16_to_utf8(text, end_utf16)?;
    if start > end {
        return Err(OffsetError::OutOfBounds);
    }
    Ok((start, end))
}

pub fn slice_utf16(text: &str, location: i64, length: i64) -> Result<&str, OffsetError> {
    let (start, end) = ax_range_to_utf8(text, location, length)?;
    text.get(start..end).ok_or(OffsetError::NotCharBoundary)
}

/// Collapse CR, LF, and CRLF to a single LF. Used only for comparison.
pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn newlines_equivalent(left: &str, right: &str) -> bool {
    left == right || normalize_newlines(left) == normalize_newlines(right)
}

/// Map a normalized (LF-only) index back onto the original document.
///
/// `normalized_index` counts characters in the LF-normalized view. The
/// returned value is a UTF-8 byte offset in `original`. Never slice
/// `original` with `normalized_index` directly.
pub fn map_normalized_index_to_original(
    original: &str,
    normalized_index: usize,
) -> Result<usize, OffsetError> {
    let mut seen = 0usize;
    let mut chars = original.char_indices().peekable();
    while let Some((utf8, ch)) = chars.next() {
        if seen == normalized_index {
            return Ok(utf8);
        }
        if ch == '\r' {
            if chars.peek().is_some_and(|(_, next)| *next == '\n') {
                chars.next();
            }
            seen += 1;
        } else {
            seen += 1;
        }
    }
    if seen == normalized_index {
        Ok(original.len())
    } else {
        Err(OffsetError::OutOfBounds)
    }
}

fn newline_variants(selected: &str) -> Vec<String> {
    let lf = normalize_newlines(selected);
    let crlf = lf.replace('\n', "\r\n");
    let cr = lf.replace('\n', "\r");
    let mut variants = vec![selected.to_string(), lf, crlf, cr];
    variants.sort();
    variants.dedup();
    variants
}

fn find_all(haystack: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    haystack
        .match_indices(needle)
        .map(|(index, _)| index)
        .collect()
}

/// Locate `selected` inside `document`.
///
/// Prefer the AX-derived UTF-8 range when that slice matches, including
/// known newline equivalence. Otherwise accept a unique occurrence.
/// Repeated text, missing text, or a mismatched hint all stop.
pub fn locate_selection(
    document: &str,
    selected: &str,
    hint_utf8: Option<(usize, usize)>,
) -> Result<(usize, usize), LocateError> {
    if selected.is_empty() {
        return Err(LocateError::NotFound);
    }

    if let Some((start, end)) = hint_utf8 {
        if start > end || end > document.len() {
            return Err(LocateError::Offset(OffsetError::OutOfBounds));
        }
        if !document.is_char_boundary(start) || !document.is_char_boundary(end) {
            return Err(LocateError::Offset(OffsetError::NotCharBoundary));
        }
        let slice = &document[start..end];
        if slice == selected || newlines_equivalent(slice, selected) {
            return Ok((start, end));
        }
    }

    let mut hits: Vec<(usize, usize)> = Vec::new();
    for variant in newline_variants(selected) {
        for start in find_all(document, &variant) {
            hits.push((start, start + variant.len()));
        }
    }
    hits.sort();
    hits.dedup();

    match hits.as_slice() {
        [] => {
            if hint_utf8.is_some() {
                Err(LocateError::Mismatch)
            } else {
                Err(LocateError::NotFound)
            }
        }
        [only] => Ok(*only),
        _ => Err(LocateError::Ambiguous),
    }
}

/// Replace `range` in `document` and keep the surrounding text.
pub fn replace_utf8_range(
    document: &str,
    start: usize,
    end: usize,
    replacement: &str,
) -> Result<String, OffsetError> {
    if start > end || end > document.len() {
        return Err(OffsetError::OutOfBounds);
    }
    if !document.is_char_boundary(start) || !document.is_char_boundary(end) {
        return Err(OffsetError::NotCharBoundary);
    }
    let mut out = String::with_capacity(document.len() - (end - start) + replacement.len());
    out.push_str(&document[..start]);
    out.push_str(replacement);
    out.push_str(&document[end..]);
    Ok(out)
}

/// After a replacement whose length may differ, compute the new UTF-8 range
/// of the inserted candidate and the surrounding prefix/suffix.
#[cfg(test)]
pub fn range_after_replace(start: usize, replacement: &str) -> (usize, usize) {
    (start, start + replacement.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_and_fullwidth_punctuation_convert_both_ways() {
        let text = "前缀「你好」，后缀";
        let selected = "你好";
        let utf16_start = utf8_to_utf16(text, text.find(selected).unwrap()).unwrap();
        let utf16_len_sel = utf16_len(selected);
        let (start, end) =
            ax_range_to_utf8(text, utf16_start as i64, utf16_len_sel as i64).unwrap();
        assert_eq!(&text[start..end], selected);
        assert_eq!(utf8_to_utf16(text, start).unwrap(), utf16_start);
        assert_ne!(
            utf16_start, start,
            "UTF-16 offset must not be used as a UTF-8 byte index"
        );
    }

    #[test]
    fn treating_utf16_as_utf8_bytes_is_rejected_by_conversion() {
        let text = "你好world";
        // AX would report location=2, length=5 for "world".
        let (start, end) = ax_range_to_utf8(text, 2, 5).unwrap();
        assert_eq!(&text[start..end], "world");
        assert!(text.get(2..7).is_none() || &text[2..7] != "world");
    }

    #[test]
    fn surrogate_pair_emoji_round_trip_and_truncated_pair_stops() {
        let text = "A😀B中文";
        let emoji_utf16 = utf8_to_utf16(text, 1).unwrap();
        assert_eq!(emoji_utf16, 1);
        let (start, end) = ax_range_to_utf8(text, 1, 2).unwrap();
        assert_eq!(&text[start..end], "😀");
        assert_eq!(
            utf16_to_utf8(text, 2),
            Err(OffsetError::TruncatedSurrogate),
            "offset inside the surrogate pair must stop"
        );
        assert_eq!(
            ax_range_to_utf8(text, 2, 1),
            Err(OffsetError::TruncatedSurrogate)
        );
    }

    #[test]
    fn repeated_text_uses_the_ax_range_and_refuses_an_ambiguous_search() {
        let document = "repeat here and repeat there";
        let first = locate_selection(document, "repeat", Some((0, 6))).unwrap();
        let second = locate_selection(document, "repeat", Some((16, 22))).unwrap();
        assert_eq!(first, (0, 6));
        assert_eq!(second, (16, 22));
        assert_eq!(
            locate_selection(document, "repeat", None),
            Err(LocateError::Ambiguous)
        );
    }

    #[test]
    fn candidate_length_change_keeps_prefix_and_suffix() {
        let document = "Keep [旧稿] tail 😀";
        let selected = "旧稿";
        let start = document.find(selected).unwrap();
        let end = start + selected.len();
        let next = replace_utf8_range(document, start, end, "全新的替换稿").unwrap();
        assert_eq!(next, "Keep [全新的替换稿] tail 😀");
        let _ = utf16_len(document);
        let _ = utf8_to_utf16(document, start);
        let (new_start, new_end) = range_after_replace(start, "全新的替换稿");
        assert_eq!(&next[new_start..new_end], "全新的替换稿");
        assert!(next.starts_with("Keep ["));
        assert!(next.ends_with("] tail 😀"));
    }

    #[test]
    fn crlf_hint_maps_to_original_positions_not_normalized_indexes() {
        let document = "foo\r\nbar";
        let selected_lf = "foo\nbar";
        let located = locate_selection(document, selected_lf, Some((0, document.len()))).unwrap();
        assert_eq!(located, (0, document.len()));
        assert_eq!(&document[located.0..located.1], document);

        // Normalized index 4 is the start of "bar" in the LF view, but byte 4
        // of the original CRLF document sits on '\n', not 'b'.
        assert_eq!(&document[4..7], "\nba");
        let mapped = map_normalized_index_to_original(document, 4).unwrap();
        assert_eq!(&document[mapped..], "bar");
        assert_ne!(mapped, 4);
    }

    #[test]
    fn lf_document_accepts_crlf_selected_text_when_unique() {
        let document = "alpha\nbeta";
        let located = locate_selection(document, "alpha\r\nbeta", None).unwrap();
        assert_eq!(&document[located.0..located.1], document);
    }

    #[test]
    fn out_of_bounds_range_stops() {
        let text = "abc";
        assert_eq!(ax_range_to_utf8(text, 0, 4), Err(OffsetError::OutOfBounds));
        assert_eq!(ax_range_to_utf8(text, 9, 1), Err(OffsetError::OutOfBounds));
        assert_eq!(utf16_to_utf8(text, 99), Err(OffsetError::OutOfBounds));
    }

    #[test]
    fn fullwidth_comma_before_selection_does_not_shift_the_slice() {
        let text = "标题，正文内容。";
        let selected = "正文内容";
        let start_utf8 = text.find(selected).unwrap();
        let utf16 = utf8_to_utf16(text, start_utf8).unwrap();
        let (start, end) =
            ax_range_to_utf8(text, utf16 as i64, utf16_len(selected) as i64).unwrap();
        assert_eq!(&text[start..end], selected);
        assert_eq!(&text[..start], "标题，");
    }
}
