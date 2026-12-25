//! The editor and the project assembly it loads lock the same GPU device. The
//! locks keep their sleeping threads in a queue that is a `static` of
//! `parking_lot_core`, so both sides have to share one copy of that crate. With
//! a copy each, a thread that sleeps in one queue is not woken when the other
//! side unlocks. On Linux they still have a copy each, as
//! `docs/design/project/project-assembly.md` says.

#![cfg(windows)]
#![recursion_limit = "256"]

#[path = "support/sandbox_assembly.rs"]
mod sandbox_assembly;

use calyx_engine::plugin::{self, PluginMain};
use calyx_engine::render::postprocess::PostProcessPassRegistration;
use calyx_engine::test_support::{test_render_context, TestAssets};
use egui_wgpu::wgpu;
use libloading::Library;
use sandbox_assembly::sandbox_assembly;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

const HOST_THREADS: usize = 7;
/// How long the threads compete for the device.
const WORK: Duration = Duration::from_secs(5);
/// How long the last piece of work of a thread may take.
const LAST_WORK: Duration = Duration::from_secs(30);

/// Takes the device's locks as an upload does.
fn copy_a_buffer(device: &wgpu::Device, queue: &wgpu::Queue) {
    let [source, target] =
        [wgpu::BufferUsages::COPY_SRC, wgpu::BufferUsages::COPY_DST].map(|usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 256,
                usage,
                mapped_at_creation: false,
            })
        });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&source, 0, &target, 0, 256);
    queue.submit([encoder.finish()]);
    device.poll(wgpu::Maintain::Poll);
}

#[test]
fn threads_of_both_sides_use_the_device_at_the_same_time() {
    let library = unsafe { Library::new(sandbox_assembly()) }.expect("the sandbox assembly loads");
    let plugin_main: PluginMain = unsafe { *library.get::<PluginMain>(b"plugin_main\0").unwrap() };
    let assets = TestAssets::game();
    let registries = assets.registries();
    registries.reload_types(|types| {
        plugin::register_plugin(types, |types| plugin_main(types));
    });
    let factory = registries.types().post_process_passes()[0];
    let context = test_render_context();

    let stop = Arc::new(AtomicBool::new(false));
    let (ended, wait_ended) = mpsc::channel();
    let spawn = |name: String, work: Box<dyn Fn() + Send>| {
        let (stop, ended) = (stop.clone(), ended.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                work();
            }
            // The work may hold code of the assembly, which unloads at the end.
            drop(work);
            ended.send(name).unwrap();
        });
    };
    spawn(
        "the assembly's thread".to_owned(),
        Box::new(move || drop(factory(&registries).expect("the pass builds"))),
    );
    for thread in 0..HOST_THREADS {
        let context = context.clone();
        spawn(
            format!("host thread {thread}"),
            Box::new(move || copy_a_buffer(context.device(), context.queue())),
        );
    }
    thread::sleep(WORK);
    stop.store(true, Ordering::Relaxed);

    let mut done = Vec::new();
    while done.len() <= HOST_THREADS {
        match wait_ended.recv_timeout(LAST_WORK) {
            Ok(name) => done.push(name),
            Err(_) => {
                // A thread that sleeps forever may be in the assembly's code.
                std::mem::forget(library);
                panic!("some threads sleep forever; only these ended: {done:?}");
            }
        }
    }
}
