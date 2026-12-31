use super::*;
use mp_schema::{TransitionDef, TransitionKindName};

#[test]
fn scene_load_transition_fades_in_and_reports_finished_once() {
    let mut scene = scene();
    scene.transitions = vec![TransitionDef {
        kind: TransitionKindName::Fade,
        out_seconds: 0.1,
        in_seconds: 0.1,
    }];
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let mut finished = 0;
    for _ in 0..20 {
        app.step();
        match app.take_transition_event() {
            transition::TransitionEvent::Finished => finished += 1,
            transition::TransitionEvent::Swapped => {
                panic!("a load-in transition must not report Swapped")
            }
            transition::TransitionEvent::None => {}
        }
    }
    assert_eq!(finished, 1, "Finished must fire exactly once");
    assert_eq!(
        app.take_transition_event(),
        transition::TransitionEvent::None,
        "taking the event must clear it"
    );
}

#[test]
fn transition_event_stays_latched_until_taken() {
    let mut scene = scene();
    scene.transitions = vec![TransitionDef {
        kind: TransitionKindName::Fade,
        out_seconds: 0.05,
        in_seconds: 0.05,
    }];
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    for _ in 0..30 {
        app.step();
        if app.transition_event != transition::TransitionEvent::None {
            break;
        }
    }
    let event = app.transition_event;
    assert_ne!(event, transition::TransitionEvent::None);
    for _ in 0..3 {
        app.step();
    }
    assert_eq!(app.transition_event, event);
    assert_eq!(app.take_transition_event(), event);
    assert_eq!(
        app.take_transition_event(),
        transition::TransitionEvent::None
    );
}
