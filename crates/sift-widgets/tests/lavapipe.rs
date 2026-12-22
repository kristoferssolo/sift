//! Proves that the wgpu build iced renders with finds the software Vulkan
//! adapter in the Linux test container (`ci/Containerfile`).

use iced::wgpu::{Backends, DeviceType, Instance};

#[test]
#[ignore = "needs lavapipe; ci/smoke.sh runs it in the test container"]
fn wgpu_sees_lavapipe() {
    let adapters: Vec<_> = Instance::default()
        .enumerate_adapters(Backends::VULKAN)
        .iter()
        .map(iced::wgpu::Adapter::get_info)
        .collect();

    assert!(
        adapters
            .iter()
            .any(|info| info.device_type == DeviceType::Cpu && info.name.contains("llvmpipe")),
        "no lavapipe adapter in {adapters:?}"
    );
}
