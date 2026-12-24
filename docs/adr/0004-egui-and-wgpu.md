# The app is drawn with egui and wgpu

egui, through eframe, draws the window and panels. wgpu draws the 3D view. eframe can render through wgpu, so both can share one graphics layer. StowBench is mostly a large 3D view with live controls beside it, which suits egui well.

## Considered Options

- **Slint.** A strong design workflow, with a GPL option. A [comparison from December 2026](https://www.pistack.xyz/posts/2026-12-10-rust-gui-frameworks-egui-iced-slint-comparison/) described its accessibility support as still in progress.
- **iced.** It also draws with wgpu. The same comparison noted API changes and unfinished accessibility support.
- **egui and wgpu.** Chosen. Windows screen reader support is on by default in eframe.

## Consequences

- StowBench has its own look, not that of a standard Windows program.
- egui has breaking releases, so its version is fixed and upgraded on purpose.
- The engine must not depend on egui or wgpu. That keeps a future change limited to the app.
