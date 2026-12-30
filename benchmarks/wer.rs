//! Case- and punctuation-insensitive edit distance for the speech benchmarks.
#[derive(Clone, Copy, Default)]
struct Cost {
    substitutions: usize,
    deletions: usize,
    insertions: usize,
}
impl Cost {
    fn total(&self) -> usize {
        self.substitutions + self.deletions + self.insertions
    }
}

pub fn score(reference: &str, hypothesis: &str) -> serde_json::Value {
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let target = words(reference);
    let spoken = words(hypothesis);
    let mut distance: Vec<_> = (0..=target.len())
        .map(|deletions| Cost {
            deletions,
            ..Cost::default()
        })
        .collect();
    for (i, w) in spoken.iter().enumerate() {
        let mut diag = distance[0];
        distance[0].insertions = i + 1;
        for (j, correct) in target.iter().enumerate() {
            let above = distance[j + 1];
            let mut insertion = above;
            insertion.insertions += 1;
            let mut deletion = distance[j];
            deletion.deletions += 1;
            diag.substitutions += usize::from(w != correct);
            // Diagonal first for ties, then insertion, then deletion.
            distance[j + 1] = [diag, insertion, deletion]
                .into_iter()
                .min_by_key(Cost::total)
                .unwrap();
            diag = above;
        }
    }
    let cost = distance[target.len()];
    let errors = cost.total();
    serde_json::json!({"reference":target.len(),"hypothesis":spoken.len(),"edits":errors,
        "insertions":cost.insertions,"deletions":cost.deletions,"substitutions":cost.substitutions,
        "error_rate":errors as f64/target.len().max(1) as f64})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_deletions_insertions_and_substitutions() {
        assert_eq!(score("Zwei Äpfel.", "zwei äpfel!")["edits"], 0);
        let short = score("test one two three", "test one");
        assert_eq!(short["edits"], 2);
        assert_eq!(short["deletions"], 2);
        let long = score("test one", "test two three");
        assert_eq!(long["edits"], 2);
        assert_eq!(long["substitutions"], 1);
        assert_eq!(long["insertions"], 1);
        assert_eq!(score("", "oops")["insertions"], 1);
        assert_eq!(score("oops", "")["deletions"], 1);
    }
    #[test]
    fn parts_of_an_alignment_account_for_both_sides() {
        let samples = [
            "",
            "hi",
            "hi there",
            "well hello",
            "I am here",
            "am I here now?",
        ];
        for left in samples {
            for right in samples {
                let s = score(left, right);
                let n = |k: &str| s[k].as_u64().unwrap();
                assert_eq!(
                    n("reference") + n("insertions"),
                    n("hypothesis") + n("deletions")
                );
                assert_eq!(
                    n("edits"),
                    n("insertions") + n("substitutions") + n("deletions")
                );
                assert_eq!(s["edits"], score(right, left)["edits"]);
            }
        }
    }
}
