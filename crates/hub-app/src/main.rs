//! Application du Hub.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;

mod account;
mod app;
#[cfg(target_os = "linux")]
mod desktop_icon;
mod icons;
mod jobs;
mod library;
mod markdown;
mod matiere;
mod overlay;
mod pdf;
mod prefs;
mod render;
mod settings;
mod sidebar;
mod templates;
mod theme;
mod titlebar;
mod transition;
mod update;
mod verre;
mod widgets;

const NAME: &str = "Git Medulla";
/// Icône de la fenêtre ; `logo.png` et `logo.ico` sont tirés de `assets/logo.svg`.
const LOGO: &[u8] = include_bytes!("../assets/logo.png");

fn main() -> eframe::Result<()> {
    update::remember();
    hub_core::paths::adopt_former();
    #[cfg(target_os = "linux")]
    desktop_icon::refresh(LOGO);
    let renderer = renderer();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(NAME)
            .with_app_id("git-medulla")
            .with_icon(eframe::icon_data::from_png_bytes(LOGO).unwrap_or_default())
            .with_inner_size([1280.0, 800.0])
            // 1024 × 640 pixels avec un affichage à 150 %.
            .with_min_inner_size([683.0, 427.0])
            .with_transparent(true)
            // Cadre du système rétabli par `titlebar::apply_system_frame` si l'option est activée.
            .with_decorations(false),
        renderer,
        // Linux : X11 (XWayland sous Wayland), plus fiable pour déplacer la fenêtre.
        // `UEHUB_WAYLAND=1` laisse le choix à winit.
        #[cfg(target_os = "linux")]
        event_loop_builder: (std::env::var_os("UEHUB_WAYLAND").is_none() && std::env::var_os("DISPLAY").is_some()).then(|| {
            Box::new(|b: &mut winit::event_loop::EventLoopBuilder<eframe::UserEvent>| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                b.with_x11();
            }) as eframe::EventLoopBuilderHook
        }),
        ..Default::default()
    };
    let ended = eframe::run_native(
        NAME,
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc.egui_ctx)))
        }),
    );
    update::finish();
    ended
}

/// Windows : DirectX 12 avec DirectComposition, seule chaîne qui gère la vraie transparence ;
/// repli sur OpenGL.
#[cfg(windows)]
fn renderer() -> eframe::Renderer {
    use eframe::wgpu;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    // L'énumération est immédiate sur ordinateur : une seule interrogation suffit.
    let mut list = std::pin::pin!(instance.enumerate_adapters(wgpu::Backends::DX12));
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let dx12 = matches!(list.as_mut().poll(&mut cx), std::task::Poll::Ready(l) if !l.is_empty());
    if !dx12 {
        return eframe::Renderer::Glow;
    }
    for (key, value) in [("WGPU_BACKEND", "dx12"), ("WGPU_DX12_PRESENTATION_SYSTEM", "Visual")] {
        if std::env::var_os(key).is_none() {
            // SAFETY : appelé au démarrage, avant tout autre fil d'exécution.
            unsafe { std::env::set_var(key, value) };
        }
    }
    eframe::Renderer::Wgpu
}

#[cfg(not(windows))]
fn renderer() -> eframe::Renderer {
    eframe::Renderer::Wgpu
}
