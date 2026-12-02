use super::*;

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.000_01, "{a} != {b}");
}

#[test]
fn existing_model_uses_production_levels_and_current_base_gain() {
    let mut state = Spatial {
        listener: [-2.0, 3.0],
        source: [1.0, 5.0],
        angle: 0.41,
        ..Spatial::default()
    };
    let expected = state
        .listener()
        .levels(SoundSource2d::new(state.source, state.range, state.base).unwrap())
        .unwrap();
    assert_eq!(state.measure().unwrap().1, expected);
    state.voice_gain = 0.5;
    for _ in 0..8 {
        near(state.options(false).gain, expected.gain * 0.5);
    }
}

#[test]
fn directional_model_tracks_bearing_and_listener_rotation() {
    let mut state = Spatial {
        pan: PanModel::Direction,
        source: [1.0, 1.0],
        ..Spatial::default()
    };
    let initial = state.measure().unwrap().1;
    state.source = [4.0, 4.0];
    let farther = state.measure().unwrap().1;
    near(farther.pan, initial.pan);
    assert!(farther.gain < initial.gain);
    state.source[0] *= -1.0;
    near(state.measure().unwrap().1.pan, -initial.pan);
    state.angle = std::f64::consts::FRAC_PI_2;
    near(state.measure().unwrap().1.pan, initial.pan);
    state.source = state.listener;
    near(state.measure().unwrap().1.pan, 0.0);
}

#[test]
fn near_transition_is_centered_continuous_and_bounded() {
    let mut state = Spatial {
        pan: PanModel::Near,
        ..Spatial::default()
    };
    for (dx, expected) in [
        (0.0, 0.0),
        (0.000_01, 0.000_01 / 3.0),
        (2.999_999, 1.0),
        (3.000_001, 1.0),
        (-2.0, -2.0 / 3.0),
    ] {
        state.source = [dx, 0.0];
        near(state.measure().unwrap().1.pan, expected);
    }
    for x in -20..20 {
        state.source = [f64::from(x), 2.0];
        let levels = state.measure().unwrap().1;
        assert!((0.0..=1.0).contains(&levels.gain));
        assert!((-1.0..=1.0).contains(&levels.pan));
    }
}

#[test]
fn curves_change_gain_independently_of_panning_models() {
    let mut state = Spatial {
        source: [2.0, 0.0],
        base: 1.0,
        ..Spatial::default()
    };
    for (curve, gain) in [
        (Curve::Linear, 0.75),
        (Curve::Squared, 0.5625),
        (Curve::Smoothstep, 0.84375),
    ] {
        state.curve = curve;
        for (pan, expected) in [
            (PanModel::Range, 0.25),
            (PanModel::Direction, 1.0),
            (PanModel::Near, 2.0 / 3.0),
        ] {
            state.pan = pan;
            let levels = state.measure().unwrap().1;
            near(levels.gain, gain);
            near(levels.pan, expected);
        }
    }
    state.source[0] = f64::INFINITY;
    assert!(state.measure().is_err());
}
