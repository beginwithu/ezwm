pub mod border;
pub mod cursor;

pub use border::{parse_hex_color, WindowBorder};
pub use cursor::CursorManager;

#[cfg(feature = "winit")]
use smithay::backend::renderer::{
    damage::{Error as OutputDamageTrackerError, OutputDamageTracker, RenderOutputResult},
    Color32F,
};
use smithay::{
    backend::renderer::{
        element::{
            memory::MemoryRenderBufferRenderElement,
            solid::SolidColorRenderElement,
            surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
            AsRenderElements, Kind,
        },
        ImportAll, ImportMem, Renderer, Texture,
    },
    desktop::{layer_map_for_output, PopupManager, WindowSurface},
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::wayland_server::Resource,
    render_elements,
    utils::{Logical, Point, Rectangle, Scale},
    wayland::{compositor::with_states, shell::wlr_layer::Layer},
};

use crate::state::EzwmState;

render_elements! {
    pub EzwmRenderElement<R> where R: ImportAll + ImportMem + Renderer;
    Wayland = WaylandSurfaceRenderElement<R>,
    Solid = SolidColorRenderElement,
    Memory = MemoryRenderBufferRenderElement<R>,
}

/// Collects all render elements for `output` in strict Wayland Z-order (front-to-back):
/// Cursor -> Overlay -> Top -> Interleaved Space windows & borders -> Bottom -> Background.
/// When the session is locked (`ext-session-lock-v1`), only the cursor and lock surface render.
pub fn collect_output_elements<R>(
    output: &Output,
    state: &mut EzwmState,
    renderer: &mut R,
) -> Vec<EzwmRenderElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    collect_output_elements_with_cursor(output, state, renderer, true)
}

pub fn collect_output_elements_with_cursor<R>(
    output: &Output,
    state: &mut EzwmState,
    renderer: &mut R,
    include_cursor: bool,
) -> Vec<EzwmRenderElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let scale_f = output.current_scale().fractional_scale();
    let scale = Scale::from(scale_f);
    let output_geo = state.space.output_geometry(output);
    let mut elements: Vec<EzwmRenderElement<R>> = Vec::new();

    // 0. Mouse cursor (topmost, marked Kind::Cursor so DrmCompositor can use hardware cursor plane)
    if include_cursor {
        if let Some(geo) = output_geo {
            append_cursor_elements(state, renderer, geo, scale_f, &mut elements);
        }
    }

    // Privacy guard: when locked via ext-session-lock-v1, never render windows or normal layers.
    if state.session_locked {
        if let Some(lock_surf) = state.lock_surfaces.get(&output.name()) {
            let lock_elems: Vec<WaylandSurfaceRenderElement<R>> =
                render_elements_from_surface_tree(
                    renderer,
                    lock_surf.wl_surface(),
                    Point::from((0, 0)),
                    scale_f,
                    1.0,
                    Kind::Unspecified,
                );
            elements.extend(lock_elems.into_iter().map(EzwmRenderElement::Wayland));
        }
        return elements;
    }

    let layer_map = layer_map_for_output(output);

    // 1. Overlay & Top layer surfaces (launchers, bars, notifications)
    for surface in layer_map
        .layers()
        .rev()
        .filter(|s| matches!(s.layer(), Layer::Overlay | Layer::Top))
    {
        if let Some(geo) = layer_map.layer_geometry(surface) {
            let loc = geo.loc.to_physical_precise_round(scale_f);
            let layer_elems =
                AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                    surface, renderer, loc, scale, 1.0,
                );
            elements.extend(layer_elems.into_iter().map(EzwmRenderElement::Wayland));
        }
    }

    // 2. Wayland window popups above all windows/borders, followed by mapped windows interleaved
    //    with their own borders in strict front-to-back Z-order so neither adjacent windows nor
    //    background borders ever bleed over a popup or foreground window.
    if let Some(geo) = output_geo {
        let output_name = output.name();

        for window in state.space.elements().rev() {
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let Some(bbox) = state.space.element_bbox(window) else {
                continue;
            };
            if !geo.overlaps(bbox) {
                continue;
            }
            let Some(elem_loc) = state.space.element_location(window) else {
                continue;
            };
            for (popup, popup_offset) in PopupManager::popups_for_surface(toplevel.wl_surface()) {
                let popup_loc = (elem_loc + popup_offset - popup.geometry().loc - geo.loc)
                    .to_physical_precise_round(scale_f);
                let popup_elems: Vec<WaylandSurfaceRenderElement<R>> =
                    render_elements_from_surface_tree(
                        renderer,
                        popup.wl_surface(),
                        popup_loc,
                        scale_f,
                        1.0,
                        Kind::Unspecified,
                    );
                elements.extend(popup_elems.into_iter().map(EzwmRenderElement::Wayland));
            }
        }

        let mut border_buf = Vec::with_capacity(4);
        for window in state.space.elements().rev() {
            let Some(bbox) = state.space.element_bbox(window) else {
                continue;
            };
            if !geo.overlaps(bbox) {
                continue;
            }
            let Some(elem_loc) = state.space.element_location(window) else {
                continue;
            };
            let render_loc =
                (elem_loc - window.geometry().loc - geo.loc).to_physical_precise_round(scale_f);
            match window.underlying_surface() {
                WindowSurface::Wayland(toplevel) => {
                    let win_elems: Vec<WaylandSurfaceRenderElement<R>> =
                        render_elements_from_surface_tree(
                            renderer,
                            toplevel.wl_surface(),
                            render_loc,
                            scale_f,
                            1.0,
                            Kind::Unspecified,
                        );
                    elements.extend(win_elems.into_iter().map(EzwmRenderElement::Wayland));
                }
                #[cfg(feature = "xwayland")]
                WindowSurface::X11(x11) => {
                    let win_elems =
                        AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                            x11, renderer, render_loc, scale, 1.0,
                        );
                    elements.extend(win_elems.into_iter().map(EzwmRenderElement::Wayland));
                }
            }

            border_buf.clear();
            state.border_render_elements_for_window(
                &output_name,
                window,
                geo.loc,
                scale,
                &mut border_buf,
            );
            elements.extend(border_buf.drain(..).map(EzwmRenderElement::Solid));
        }
    }

    // 3. Bottom & Background layer surfaces (wallpapers)
    for surface in layer_map
        .layers()
        .rev()
        .filter(|s| matches!(s.layer(), Layer::Bottom | Layer::Background))
    {
        if let Some(geo) = layer_map.layer_geometry(surface) {
            let loc = geo.loc.to_physical_precise_round(scale_f);
            let layer_elems =
                AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                    surface, renderer, loc, scale, 1.0,
                );
            elements.extend(layer_elems.into_iter().map(EzwmRenderElement::Wayland));
        }
    }

    elements
}

fn append_cursor_elements<R>(
    state: &mut EzwmState,
    renderer: &mut R,
    output_geo: Rectangle<i32, Logical>,
    scale_f: f64,
    out: &mut Vec<EzwmRenderElement<R>>,
) where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let ptr = state.pointer_location;
    if !output_geo.to_f64().contains(ptr) {
        return;
    }

    let rel_x = ptr.x - output_geo.loc.x as f64;
    let rel_y = ptr.y - output_geo.loc.y as f64;

    let icon_fallback = match &state.cursor_status {
        CursorImageStatus::Hidden => return,
        CursorImageStatus::Named(icon) => *icon,
        CursorImageStatus::Surface(surface) => {
            if surface.is_alive() {
                let hotspot = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|d| d.lock().unwrap().hotspot)
                        .unwrap_or_default()
                });
                let loc = Point::<f64, Logical>::from((
                    rel_x - hotspot.x as f64,
                    rel_y - hotspot.y as f64,
                ))
                .to_physical_precise_round(scale_f);
                let surf_elems: Vec<WaylandSurfaceRenderElement<R>> =
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        loc,
                        scale_f,
                        1.0,
                        Kind::Cursor,
                    );
                if !surf_elems.is_empty() {
                    out.extend(surf_elems.into_iter().map(EzwmRenderElement::Wayland));
                    return;
                }
            }
            CursorIcon::Default
        }
    };

    let int_scale = scale_f.ceil().max(1.0) as i32;
    let loaded = state.cursor_manager.get_cursor(icon_fallback, int_scale);
    let loc = Point::<f64, Logical>::from((
        rel_x - loaded.hotspot.x as f64,
        rel_y - loaded.hotspot.y as f64,
    ))
    .to_physical(scale_f);

    if let Ok(elem) = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        loc,
        &loaded.buffer,
        None,
        None,
        None,
        Kind::Cursor,
    ) {
        out.push(EzwmRenderElement::Memory(elem));
    }
}

#[cfg(feature = "winit")]
pub fn render_output_frame<'d, R>(
    output: &Output,
    state: &mut EzwmState,
    renderer: &mut R,
    framebuffer: &mut R::Framebuffer<'_>,
    age: usize,
    damage_tracker: &'d mut OutputDamageTracker,
    clear_color: Color32F,
) -> Result<RenderOutputResult<'d>, OutputDamageTrackerError<R::Error>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let elements = collect_output_elements(output, state, renderer);
    damage_tracker.render_output(renderer, framebuffer, age, &elements, clear_color)
}
