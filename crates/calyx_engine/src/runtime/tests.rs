use super::{device_descriptor, physical_size, shared_device_descriptor, FrameCounter};

#[test]
fn physical_size_scales_by_pixels_per_point() {
    assert_eq!(physical_size(egui::vec2(640.0, 360.0), 1.5), (960, 540));
}

#[test]
fn frame_counter_reports_frames_of_the_last_whole_second() {
    let mut counter = FrameCounter::default();

    assert!(!counter.record_frame(0.2));
    assert!(!counter.record_frame(0.6));
    assert_eq!(counter.fps(), 0);
    assert!(counter.record_frame(1.0));
    assert_eq!(counter.fps(), 3);
    assert!(!counter.record_frame(0.1));
    assert_eq!(counter.fps(), 3);
}

#[test]
fn device_descriptor_adds_depth_clamping_and_timestamps_where_the_adapter_has_them() {
    use egui_wgpu::wgpu::Features;
    let adapter = crate::test_support::test_adapter();
    let requested = device_descriptor(adapter).required_features;
    assert!(requested.contains(shared_device_descriptor().required_features));
    for feature in [
        Features::DEPTH_CLIP_CONTROL,
        Features::TIMESTAMP_QUERY,
        Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        Features::TIMESTAMP_QUERY_INSIDE_PASSES,
    ] {
        assert_eq!(
            requested.contains(feature),
            adapter.features().contains(feature),
            "{feature:?}"
        );
    }
}

#[test]
fn device_descriptor_requests_shared_features_and_portable_limits() {
    let descriptor = shared_device_descriptor();

    assert!(descriptor
        .required_features
        .contains(egui_wgpu::wgpu::Features::POLYGON_MODE_LINE));
    // Older NVIDIA GPUs, such as the GTX 970, allow 15 on Vulkan, and
    // requesting more fails device creation.
    assert!(
        descriptor
            .required_limits
            .max_uniform_buffers_per_shader_stage
            <= 15
    );
}
