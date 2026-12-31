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

// The token at 900 ms covers 800..=1200 after both timing margins.
fn contested(mut edit: impl FnMut(&mut Observation)) -> Timeline {
    let mut timeline = Timeline::default();
    for at in (0..2000).step_by(40) {
        let local = (800..=1200).contains(&at);
        let mut obs = Observation {
            at,
            voice: true,
            complete: true,
            context: 7,
            faces: vec![
                Signal {
                    track: 1,
                    probability: if local { 0.9 } else { 0.67 },
                    identity: Some(Identity {
                        profile: Some(7),
                        name: "Reader".into(),
                        manual: false,
                    }),
                    ambiguous: false,
                },
                Signal {
                    track: 2,
                    probability: if local { 0.47 } else { 0.87 },
                    identity: None,
                    ambiguous: false,
                },
            ],
        };
        edit(&mut obs);
        timeline.insert(obs);
    }
    timeline
}

#[test]
fn a_brief_lead_between_competing_faces_cannot_supply_a_name() {
    let mut counts = synchronization::AttributionStats::default();
    let t = contested(|_| {});
    let r = t.segments_counted(vec![token(900)], &mut counts);
    assert_eq!(
        r[0].speaker,
        common::Speaker::unassigned(common::UnassignedReason::CompetingSignals)
    );
    assert_eq!(
        (counts.competing, counts.visible, counts.total()),
        (1, 0, 1)
    );
    let swapped = contested(|o| o.faces.reverse());
    assert_eq!(swapped.attribute(880, 1120), r[0].speaker);
}

#[test]
fn a_distant_or_different_face_cannot_veto_a_clear_word() {
    for case in 0..7 {
        let t = contested(|o| {
            let local = (800..=1200).contains(&o.at);
            match case {
                0 if local => o.faces[1].probability = 0.12,
                1 if !local => o.faces[1].track = 3,
                2 if !local => o.faces[1].probability = 0.16,
                3 if !local => {
                    o.faces[0].probability = 0.96;
                    o.faces[1].probability = 0.48;
                }
                4 if (520..800).contains(&o.at) || (1201..1480).contains(&o.at) => o.voice = false,
                5 if !local => o.complete = false,
                6 if !local => {
                    o.voice = (720..=1280).contains(&o.at);
                    o.faces[0].probability = 0.30;
                    o.faces[1].probability = 0.98;
                }
                _ => {}
            }
        });
        let result = t.attribute(880, 1120);
        assert_eq!(
            (result.profile, result.track),
            (Some(7), Some(1)),
            "case {case}"
        );
        assert_eq!(result.unassigned_reason, None);
        assert!((result.confidence - 0.9).abs() < 0.001);
    }
}

#[test]
fn overlap_on_either_side_of_a_brief_lead_can_withhold_the_label() {
    for before in [true, false] {
        let t = contested(|o| {
            o.faces[0].probability = 0.9;
            o.faces[1].probability = if (800..=1200).contains(&o.at) {
                0.42
            } else if (o.at < 800) == before {
                0.87
            } else {
                0.10
            };
            if !before {
                o.faces.reverse();
            }
        });
        let mut counts = synchronization::AttributionStats::default();
        let rows = t.segments_counted(vec![token(900)], &mut counts);
        assert_eq!(
            rows[0].speaker,
            common::Speaker::unassigned(common::UnassignedReason::CompetingSignals)
        );
        assert_eq!((counts.competing, counts.total()), (1, 1));
    }
}

#[test]
fn one_sided_check_requires_sustained_overlap_and_a_narrow_combined_lead() {
    for case in 0..6 {
        let t = contested(|o| {
            o.faces[0].probability = 0.90;
            o.faces[1].probability = 0.42;
            if o.at < 800 {
                o.faces[1].probability = 0.87;
                match case {
                    // A change of speaker with no overlap.
                    0 => o.faces[0].probability = 0.60,
                    // Four frames of simultaneous speech.
                    1 => o.voice = o.at >= 640,
                    // A clear lead even with the adjacent evidence.
                    2 => {
                        o.faces[0].probability = 0.99;
                        o.faces[1].probability = 0.71;
                    }
                    // One of the tracks was replaced.
                    3 => o.faces[1].track = 3,
                    // A pause separates the evidence from the word.
                    4 => o.voice = o.at < 560,
                    // Only five of the thirteen samples support both.
                    5 if o.at < 600 => o.faces[0].probability = 0.64,
                    _ => {}
                }
            } else if o.at > 1200 {
                o.faces[1].probability = 0.10;
            }
        });
        let result = t.attribute(880, 1120);
        assert_eq!(
            (result.profile, result.track),
            (Some(7), Some(1)),
            "case {case}"
        );
    }
}

#[test]
fn activity_from_two_different_rivals_is_never_pooled() {
    let t = contested(|o| {
        let local = (800..=1200).contains(&o.at);
        let mut third = o.faces[1].clone();
        third.track = 3;
        if !local {
            let right = o.at > 1200;
            o.faces[0].probability = 0.92;
            o.faces[1].probability = if right { 0.04 } else { 0.88 };
            third.probability = if right { 0.88 } else { 0.04 };
        }
        o.faces.push(third);
    });
    let winner = t.attribute(880, 1120);
    assert_eq!(winner.track, Some(1));
    assert_eq!(winner.profile, Some(7));
}

// Weak speech between strong frames from the same uninterrupted track.
fn dip(mut edit: impl FnMut(&mut Observation)) -> Timeline {
    let mut t = Timeline::default();
    for at in (0..2000).step_by(40) {
        let local = (800..=1200).contains(&at);
        let mut o = Observation {
            at,
            voice: true,
            complete: true,
            context: 10,
            faces: vec![Signal {
                track: 1,
                probability: if at == 1000 {
                    0.76
                } else if local {
                    0.59
                } else {
                    0.94
                },
                identity: Some(Identity {
                    profile: Some(7),
                    name: "Test A".into(),
                    manual: false,
                }),
                ambiguous: false,
            }],
        };
        edit(&mut o);
        t.insert(o);
    }
    t
}

fn token(start: u64) -> Word {
    Word {
        start,
        end: start + 200,
        text: "word".into(),
        probability: 1.,
    }
}

#[test]
fn short_dip_uses_surrounding_activity_without_borrowing_an_identity() {
    let t = dip(|_| {});
    let mut counts = synchronization::AttributionStats::default();
    let rows = t.segments_counted(vec![token(900)], &mut counts);
    assert_eq!(rows[0].speaker.profile, Some(7));
    assert!(rows[0].speaker.confidence >= synchronization::SPEAKING);
    assert_eq!(
        (counts.visible, counts.contextual, counts.total()),
        (1, 1, 1)
    );

    let t = dip(|o| {
        if (800..=1200).contains(&o.at) {
            o.faces[0].identity = None;
        }
    });
    let speaker = t.attribute(900, 1100);
    assert_eq!((speaker.track, speaker.profile), (Some(1), None));
    assert!(!speaker.corrected);
}

#[test]
fn a_visible_face_or_a_single_spike_is_insufficient() {
    for case in 0..4 {
        let t = dip(|o| match case {
            0 if (800..=1200).contains(&o.at) => o.faces[0].probability = 0.64,
            1 if (800..=1200).contains(&o.at) && o.at != 1000 => o.faces[0].probability = 0.3,
            2 if o.at != 1000 => o.faces[0].probability = 0.59,
            3 if !(800..=1200).contains(&o.at) => o.faces.clear(),
            _ => {}
        });
        assert_eq!(t.attribute(900, 1100).name, "Unknown", "case {case}");
    }
}

#[test]
fn context_cannot_override_a_rival_bad_view_or_turn_boundary() {
    for case in 0..8 {
        let t = dip(|o| match case {
            0 if o.at == 600 => o.faces[0].ambiguous = true,
            1 if o.at == 600 => o.complete = false,
            2 if o.at == 600 => o.faces[0].track = 2,
            3 if (520..=760).contains(&o.at) => o.voice = false,
            4 if o.at == 600 => o.faces[0].identity.as_mut().unwrap().profile = Some(8),
            5 if o.at == 600 => o.faces.push(Signal {
                track: 2,
                identity: None,
                probability: 0.5,
                ambiguous: false,
            }),
            6 if o.at == 600 => o.faces[0].probability = f32::NAN,
            7 if o.at == 1000 => o.faces.push(Signal {
                track: 2,
                identity: None,
                probability: 0.9,
                ambiguous: false,
            }),
            _ => {}
        });
        assert_eq!(t.attribute(900, 1100).name, "Unknown", "case {case}");
    }
}

#[test]
fn explicit_label_preserves_word_times_and_has_no_biometric_link() {
    let words = vec![token(100), token(330), token(2300)];
    let mut counts = synchronization::AttributionStats::default();
    let rows = Timeline::labeled_segments(words.clone(), "Narrator", &mut counts);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].start, rows[0].end), (100, 530));
    assert!(rows.iter().all(|r| r.speaker.name == "Narrator"
        && r.speaker.corrected
        && r.speaker.profile.is_none()
        && r.speaker.track.is_none()));
    assert!(rows.into_iter().flat_map(|r| r.words).eq(words));
    assert_eq!(
        (
            counts.total(),
            counts.manual,
            counts.visible,
            counts.unknown()
        ),
        (3, 3, 0, 0)
    );
    let automatic = Timeline::default().segments_counted(vec![token(3000)], &mut counts);
    assert!(!automatic[0].speaker.corrected);
    assert_eq!((counts.total(), counts.manual, counts.unknown()), (4, 3, 1));
}

#[test]
fn unknown_words_keep_their_reasons_without_changing_line_breaks() {
    use common::UnassignedReason::*;
    let mut t = Timeline::default();
    scene(&mut t, 1000, 1, &[0.9, 0.87]);
    scene(&mut t, 2000, 1, &[0.41]);
    scene(&mut t, 3000, 1, &[0.96]);
    assert_eq!(
        t.attribute(200, 400).unassigned_reason,
        Some(InsufficientEvidence)
    );
    assert_eq!(
        t.attribute(1200, 1400).unassigned_reason,
        Some(CompetingSignals)
    );
    assert_eq!(
        t.attribute(2200, 2400).unassigned_reason,
        Some(WeakActivity)
    );
    assert_eq!(t.attribute(3200, 3400).unassigned_reason, None);
    let mut counts = synchronization::AttributionStats::default();
    let words = vec![token(400), token(1300), token(2200), token(2500)];
    let rows = t.segments_counted(words.clone(), &mut counts);
    assert_eq!((counts.missing, counts.competing, counts.weak), (1, 1, 2));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].words, words);
    assert_eq!(rows[0].speaker.unassigned_reason, Some(Mixed));
    assert_eq!(rows[0].speaker.name, "Unknown");
    assert_eq!(
        (rows[0].speaker.profile, rows[0].speaker.track),
        (None, None)
    );
}

#[test]
fn audio_only_explains_the_missing_view_unless_explicitly_named() {
    let words = vec![token(200), token(440), token(4000)];
    let mut counts = synchronization::AttributionStats::default();
    let rows = Timeline::audio_only_segments(words.clone(), &mut counts);
    assert_eq!(
        (counts.total(), counts.unknown(), counts.missing),
        (3, 3, 3)
    );
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r.speaker == common::Speaker::unassigned(common::UnassignedReason::AudioOnly))
    );
    let labeled = Timeline::labeled_segments(words, "Narrator", &mut counts);
    assert_eq!((counts.total(), counts.manual), (6, 3));
    assert!(
        labeled
            .iter()
            .all(|r| r.speaker.unassigned_reason.is_none())
    );
    for (a, b) in rows.iter().zip(&labeled) {
        assert_eq!((&a.words, a.start, a.end), (&b.words, b.start, b.end));
    }
}

#[test]
fn assignment_counts_partition_words_without_counting_a_recovery_twice() {
    let mut t = Timeline::default();
    scene(&mut t, 1000, 1, &[0.9, 0.87]);
    scene(&mut t, 2000, 1, &[]);
    scene(&mut t, 3000, 1, &[0.57]);
    scene(&mut t, 4000, 1, &[0.92]);
    let mut counts = synchronization::AttributionStats::default();
    let rows = t.segments_counted((0..5).map(|i| token(i * 1000 + 400)).collect(), &mut counts);
    assert_eq!(counts.total(), 5);
    assert_eq!(counts.contextual, 0);
    assert_eq!((counts.missing, counts.competing, counts.weak), (1, 1, 1));
    assert_eq!(
        (counts.unknown(), counts.visible, counts.off_camera),
        (3, 1, 1)
    );
    assert_eq!(rows.iter().map(|r| r.words.len()).sum::<usize>(), 5);
}
