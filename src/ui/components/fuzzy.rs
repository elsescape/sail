//! Ranks text against a typed query.

/// Scores how well `text` matches `query`, or returns `None` when it does not. Higher is better.
///
/// Every word of the query has to match somewhere in the text.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let text = text.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .map(|word| score_word(word, &text))
        .sum()
}

fn score_word(word: &str, text: &str) -> Option<i32> {
    let brevity = -i32::try_from(text.len().min(99)).unwrap_or(99);
    if text == word {
        return Some(1000);
    }
    if let Some(at) = text.find(word) {
        let at_word_start = text[..at]
            .chars()
            .next_back()
            .is_none_or(|previous| !previous.is_alphanumeric());
        let base = match (at, at_word_start) {
            (0, _) => 800,
            (_, true) => 600,
            (_, false) => 400,
        };
        return Some(base + brevity);
    }
    let mut rest = text.chars();
    word.chars()
        .all(|wanted| rest.any(|ch| ch == wanted))
        .then_some(100 + brevity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_exact_then_prefix_then_substring_then_subsequence() {
        let scores = [
            score("pods", "pods"),
            score("pods", "pods.metrics"),
            score("pods", "my pods"),
            score("pods", "mypods"),
            score("pods", "poddisruptions"),
        ]
        .map(Option::unwrap);
        assert!(scores.is_sorted_by(|a, b| a > b), "{scores:?}");
    }

    #[test]
    fn every_word_has_to_match() {
        assert!(score("east dev", "dev-us-east-1").is_some());
        assert!(score("east prod", "dev-us-east-1").is_none());
        assert_eq!(score("", "anything"), Some(0));
    }
}
