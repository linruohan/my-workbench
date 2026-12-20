use super::wav::resample_linear;

#[test]
fn resample_changes_length() {
    let src: Vec<f32> = (0..48_000).map(|i| (i as f32 / 48000.0).sin()).collect();
    let out = resample_linear(&src, 48_000, 16_000);
    assert!((out.len() as i32 - 16_000).abs() < 4);
}
