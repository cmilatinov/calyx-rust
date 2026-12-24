use super::*;

#[test]
fn a_machine_without_a_gpu_is_told_so() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::empty(),
        ..Default::default()
    });
    let error = headless_render_context(&instance).err().unwrap();
    assert!(error.starts_with("no usable GPU"), "{error}");
}

#[test]
fn the_environment_asks_for_a_headless_host() {
    assert!(requested(Some(OsStr::new("1"))));
    for value in [None, Some(OsStr::new("")), Some(OsStr::new("0"))] {
        assert!(!requested(value), "{value:?}");
    }
}
