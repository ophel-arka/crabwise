use crabwise_core::{
    Algorithm, AlignmentOptions, Document, Operation, Options, Pairing, Rules, Stage, Stop,
    TextError, View, diff_in,
    merge::{MergeOptions, RenderOptions},
};
use std::time::Duration;

fn doc(s: &str) -> Document {
    Document::decode(s.as_bytes().to_vec()).unwrap()
}

fn interrupt(stage: Stage) -> Operation {
    let op = Operation::default();
    let token = op.cancellation();
    op.with_progress(move |current| {
        if stage == current {
            token.cancel();
        }
    })
}

#[test]
fn no_partial_comparison_survives_cancellation() {
    let (a, b) = (doc("a\nb\nc\n"), doc("A\nd\nC\n"));
    let rules = Rules::new(Options::default()).unwrap();
    for (algorithm, stage) in [
        (Algorithm::Myers, Stage::Myers),
        (Algorithm::Patience, Stage::Anchors),
        (Algorithm::Standard, Stage::Preparing),
        (Algorithm::Standard, Stage::Anchors),
        (Algorithm::Standard, Stage::Matrix),
        (Algorithm::Position, Stage::Classifying),
    ] {
        let options = AlignmentOptions {
            algorithm,
            ..Default::default()
        };
        let op = interrupt(stage);
        let err = rules
            .compare_in(&a, &b, View::default(), options, &op)
            .unwrap_err();
        assert_eq!(err, Stop::Cancelled.to_string(), "{algorithm:?} {stage:?}");
        assert_eq!(op.check(), Err(Stop::Cancelled));
    }
    let op = Operation::default().with_timeout(Duration::ZERO).unwrap();
    assert_eq!(
        diff_in(&a, &a, Pairing::ByPosition, &op),
        Err(Stop::TimedOut)
    );
    assert!(matches!(
        Document::decode_in(vec![], &op),
        Err(TextError::Stopped(Stop::TimedOut))
    ));
    assert!(Operation::default().check().is_ok());
}

#[test]
fn one_budget_covers_multiple_loads_alignment_and_rendering() {
    let op = Operation::new(24, u64::MAX);
    Document::decode_in(b"hi\n".to_vec(), &op).unwrap();
    assert!(matches!(
        Document::decode_in(vec![b'x'; 20], &op),
        Err(TextError::Stopped(Stop::Memory))
    ));
    let (a, b) = (doc("A\nshared\nB\n"), doc("C\nshared\nD\n"));
    assert_eq!(
        diff_in(&a, &b, Pairing::Separate, &Operation::new(usize::MAX, 1)),
        Err(Stop::MyersWork)
    );
    assert_eq!(
        diff_in(&a, &b, Pairing::Separate, &Operation::new(128, u64::MAX)),
        Err(Stop::Memory)
    );
    let rules = Rules::new(Options::default()).unwrap();
    assert!(
        rules
            .merge_in(
                &a,
                &b,
                &a,
                MergeOptions::default(),
                &interrupt(Stage::Merging)
            )
            .is_err()
    );
    let m = rules.merge(&a, &b, &a, MergeOptions::default()).unwrap();
    assert_eq!(
        m.render_in(RenderOptions::default(), &interrupt(Stage::Rendering))
            .unwrap_err(),
        Stop::Cancelled.to_string()
    );
    assert_eq!(
        m.render_in(RenderOptions::default(), &Operation::new(1, u64::MAX))
            .unwrap_err(),
        Stop::Memory.to_string()
    );
    assert_eq!(m.render(RenderOptions::default()).unwrap(), b.to_bytes());
}

#[test]
fn cancellation_from_another_thread_and_across_an_inline_diff() {
    let op = Operation::default();
    let token = op.cancellation();
    std::thread::spawn(move || token.cancel()).join().unwrap();
    assert_eq!(op.check(), Err(Stop::Cancelled));
    let rules = Rules::new(Options::default()).unwrap();
    let (a, b) = (doc("aBc"), doc("XBY"));
    let result = rules.compare_in(
        &a,
        &b,
        View {
            inline: true,
            ..Default::default()
        },
        AlignmentOptions {
            algorithm: Algorithm::Position,
            ..Default::default()
        },
        &interrupt(Stage::Myers),
    );
    assert_eq!(result.unwrap_err(), Stop::Cancelled.to_string());
}
