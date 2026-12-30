//! Deterministic evidence-level tests. Model-level checks live in the AV fixture harness.
use common::Word;
use synchronization::{Identity, Observation, Signal, Timeline};
fn scene(t: &mut Timeline, start: u64, seconds: u64, scores: &[f32]) {
    for at in (start..start + seconds * 1000).step_by(40) {
        t.insert(Observation {
            at,
            voice: true,
            complete: true,
            context: 5,
            faces: scores
                .iter()
                .enumerate()
                .map(|(i, p)| Signal {
                    track: i as u64 + 1,
                    probability: *p,
                    ambiguous: false,
                    identity: if i == 0 {
                        Some(Identity {
                            profile: Some(7),
                            name: "Anna".into(),
                            manual: false,
                        })
                    } else {
                        None
                    },
                })
                .collect(),
        });
    }
}
#[test]
fn one_visible_previously_enrolled_speaker() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 2, &[0.97]);
    let s = t.attribute(300, 1450);
    assert_eq!((s.name.as_str(), s.profile), ("Anna", Some(7)));
}
#[test]
fn two_alternating_speakers_and_word_navigation() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 1, &[0.94, 0.06]);
    scene(&mut t, 1000, 1, &[0.1, 0.93]);
    let words = [(250, "Eins"), (550, "zwei"), (1230, "Three.")]
        .into_iter()
        .map(|(start, w)| Word {
            start,
            end: start + 200,
            text: w.into(),
            probability: 1.,
        })
        .collect();
    let result = t.segments(words);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].text, "Eins zwei");
    assert_eq!(
        (result[1].speaker.name.as_str(), result[1].start),
        ("Person 2", 1230)
    );
}
#[test]
fn three_or_more_and_unnamed_participant() {
    let mut t = Timeline::default();
    scene(&mut t, 11000, 4, &[0.03, 0.2, 0.96, 0.01]);
    let s = t.attribute(11310, 13910);
    assert_eq!(s.track, Some(3));
    assert_eq!(s.profile, None);
}
#[test]
fn off_camera_requires_complete_observations() {
    let mut t = Timeline::default();
    assert_eq!(t.attribute(0, 1000).name, "Unknown");
    scene(&mut t, 0, 1, &[]);
    assert_eq!(t.attribute(200, 850).name, "Off-camera");
    scene(&mut t, 1000, 1, &[0.03, 0.12]);
    assert_eq!(t.attribute(1200, 1850).name, "Off-camera");
}
#[test]
fn simultaneous_speech_keeps_both_tracks_but_never_invents_a_single_name() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 2, &[0.91, 0.92]);
    assert_eq!(t.latest().unwrap().active().count(), 2);
    assert_eq!(t.attribute(10, 1800).name, "Unknown");
}
#[test]
fn poor_lighting_missing_and_ambiguous_evidence_is_unknown() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 1, &[0.52, 0.35]);
    assert_eq!(t.attribute(100, 700).name, "Unknown");
    for at in (1000..2000).step_by(40) {
        t.insert(Observation {
            at,
            voice: true,
            ..Default::default()
        });
    }
    assert_eq!(t.attribute(1200, 1900).name, "Unknown");
}
#[test]
fn context_priority_resolves_out_of_order_windows() {
    let mut t = Timeline::default();
    scene(&mut t, 2000, 2, &[0.95]);
    scene(&mut t, 0, 2, &[0.1, 0.90]);
    for at in (2000..4000).step_by(40) {
        t.insert(Observation {
            at,
            voice: true,
            complete: true,
            context: 1,
            faces: vec![],
        });
    }
    assert_eq!(t.attribute(2200, 3200).name, "Anna");
    assert_eq!(t.attribute(500, 1100).name, "Person 2");
}
#[test]
fn two_hour_synthetic_timeline_is_bounded() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 7200, &[0.9, 0.11, 0.08]);
    assert!(t.len() <= 4501);
    assert_eq!(t.attribute(7_198_000, 7_199_000).name, "Anna");
    assert_eq!(t.attribute(100, 300).name, "Unknown");
}

#[test]
fn manually_labeled_tracks_do_not_create_profile_ids_and_conflicting_labels_are_rejected() {
    let mut timeline = Timeline::default();
    for at in (0..2000).step_by(40) {
        let name = if at < 1000 {
            "Panelist A"
        } else {
            "Panelist B"
        };
        timeline.insert(Observation {
            at,
            voice: true,
            complete: true,
            context: 7,
            faces: vec![Signal {
                track: 4,
                identity: Some(Identity {
                    profile: None,
                    manual: true,
                    name: name.into(),
                }),
                probability: 0.92,
                ambiguous: false,
            }],
        });
    }
    let speaker = timeline.attribute(130, 790);
    assert_eq!(speaker.name, "Panelist A");
    assert_eq!(speaker.profile, None);
    assert!(speaker.corrected);
    assert_eq!(timeline.attribute(650, 1500).name, "Unknown");
}

#[test]
fn a_marginal_lead_over_an_uncertain_face_cannot_name_a_speaker() {
    let mut t = Timeline::default();
    scene(&mut t, 0, 1, &[0.78, 0.52]);
    let speaker = t.attribute(300, 700);
    assert_eq!(speaker.name, "Unknown");
    assert_eq!(speaker.profile, None);
    assert_eq!(speaker.track, None);
    scene(&mut t, 1000, 1, &[0.95, 0.45]);
    assert_eq!(t.attribute(1300, 1700).profile, Some(7));
    scene(&mut t, 2000, 1, &[0.52, 0.78]);
    assert_eq!(t.attribute(2300, 2700).track, None);
}
