//! Case- and punctuation-insensitive edit distance for the two original TTS prompts.
pub fn score(reference: &str, hypothesis: &str) -> serde_json::Value {
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let target = words(reference);
    let spoken = words(hypothesis);
    let mut distance: Vec<_> = (0..=target.len()).collect();
    for (i, w) in spoken.iter().enumerate() {
        let mut diag = distance[0];
        distance[0] = i + 1;
        for (j, correct) in target.iter().enumerate() {
            let above = distance[j + 1];
            distance[j + 1] = (diag + usize::from(w != correct)).min(above.min(distance[j]) + 1);
            diag = above;
        }
    }
    let errors = distance[target.len()];
    serde_json::json!({"reference":target.len(),"hypothesis":spoken.len(),"edits":errors,
        "error_rate":errors as f64/target.len().max(1) as f64})
}

#[cfg(test)]
mod tests {
    #[test]
    fn unicode_deletions_insertions_and_substitutions() {
        assert_eq!(super::score("Zwei Äpfel.", "zwei äpfel!")["edits"], 0);
        assert_eq!(super::score("test one two three", "test one")["edits"], 2);
        assert_eq!(super::score("test one", "test two three")["edits"], 2);
    }
}
