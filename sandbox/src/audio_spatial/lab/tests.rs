use super::*;

#[test]
fn disabled_lab_can_switch_modes_reset_and_release_owned_assets() {
    let mut lab = Lab::new(AudioSystem::disabled().unwrap()).unwrap();
    let original = lab.audio.stats();
    assert_eq!(lab.mode, Mode::Spatial);
    lab.spatial.source = [-2.0, 3.0];
    lab.reset();
    assert_eq!(lab.spatial.source, [2.0, 0.0]);
    lab.select_mode(Mode::Stereo);
    lab.probes.pending = Some(probes::Probe::LeftPcm);
    assert!(lab.probes.dispatch(&mut lab.audio).is_none());
    assert!(lab.probes.pending.is_none());
    lab.probes.pending = Some(probes::Probe::Mono);
    lab.select_mode(Mode::Resources);
    assert!(lab.probes.pending.is_none());
    assert_eq!(lab.audio.stats().live_sounds, original.live_sounds + 2);
    lab.reset();
    assert_eq!(lab.audio.stats().live_sounds, original.live_sounds + 2);
    lab.select_mode(Mode::Physics);
    assert_eq!(lab.audio.stats(), original);
    lab.stage
        .runtime
        .update(Duration::from_millis(17), false, |_| Ok(()))
        .unwrap();
    assert_eq!(lab.stage.runtime.physics().completed_ticks(), 1);
    lab.reset();
    assert_eq!(lab.stage.runtime.physics().completed_ticks(), 0);
}
