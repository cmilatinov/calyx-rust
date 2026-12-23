use super::ValidationScope;
use egui_wgpu::wgpu;

const INVALID: &str = "fn main() { let x: u32 = 1.0; }";
const VALID: &str = "@compute @workgroup_size(1) fn main() {}";

fn create_module(device: &wgpu::Device, source: &'static str) {
    let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scope_probe"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
}

/// A scope dropped without `pop` is popped by its guard, taking its
/// error with it, so the scope pushed before it is the one popped next.
/// Its outer scope is pushed outside the guard, so it runs on a device of
/// its own that no other test's scopes can reach.
#[test]
fn a_dropped_validation_scope_pops_itself() {
    let adapter = crate::test_support::test_adapter();
    let (device, _queue) = pollster::block_on(adapter.request_device(&Default::default(), None))
        .expect("a second test device");
    let device = &device;
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    {
        let _scope = ValidationScope::push(device);
        create_module(device, INVALID);
    }
    assert!(pollster::block_on(device.pop_error_scope()).is_none());
}

/// Scopes opened on two threads at once each see only their own errors.
#[test]
fn validation_scopes_on_two_threads_keep_their_own_errors() {
    let render_context = crate::test_support::test_render_context();
    let device = render_context.device();
    std::thread::scope(|threads| {
        let invalid = threads.spawn(|| {
            (0..200).all(|_| {
                let scope = ValidationScope::push(device);
                create_module(device, INVALID);
                scope.pop().is_some()
            })
        });
        let valid = threads.spawn(|| {
            (0..200).all(|_| {
                let scope = ValidationScope::push(device);
                create_module(device, VALID);
                scope.pop().is_none()
            })
        });
        assert!(
            invalid.join().unwrap(),
            "an invalid module's error was lost"
        );
        assert!(valid.join().unwrap(), "a valid module got another's error");
    });
}
