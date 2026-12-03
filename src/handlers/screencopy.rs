//! `zwlr-screencopy-unstable-v1` implementation for Wayland screensharing
//! (`xdg-desktop-portal-wlr` / PipeWire) and screenshots (`grim`).

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            gles::{GlesRenderbuffer, GlesRenderer},
            Bind, ExportMem, Offscreen, TextureMapping,
        },
    },
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
            zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
        },
        wayland_server::{
            backend::GlobalId,
            protocol::{wl_buffer::WlBuffer, wl_shm},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        },
    },
    utils::{Buffer as BufferCoord, Physical, Point, Rectangle, Size, Transform},
    wayland::shm::with_buffer_contents_mut,
};
use tracing::{debug, warn};

use crate::{render::collect_output_elements_with_cursor, state::EzwmState};

pub struct ScreencopyManagerData;

pub struct ScreencopyFrameData {
    pub output_name: String,
    pub overlay_cursor: bool,
    pub region: Rectangle<i32, Physical>,
    used: AtomicBool,
    cancelled: Mutex<bool>,
}

pub struct PendingScreencopy {
    pub frame: ZwlrScreencopyFrameV1,
    pub buffer: WlBuffer,
    pub output_name: String,
    pub overlay_cursor: bool,
    pub region: Rectangle<i32, Physical>,
    pub with_damage: bool,
}

pub struct ScreencopyState {
    _global: GlobalId,
    pub pending: Vec<PendingScreencopy>,
}

impl ScreencopyState {
    pub fn new(dh: &DisplayHandle) -> Self {
        let global = dh.create_global::<EzwmState, ZwlrScreencopyManagerV1, _>(
            3,
            ScreencopyManagerData,
        );
        Self {
            _global: global,
            pending: Vec::new(),
        }
    }

    pub fn has_pending_for(&self, output_name: &str) -> bool {
        self.pending
            .iter()
            .any(|p| p.output_name == output_name && p.frame.is_alive())
    }
}

impl GlobalDispatch<ZwlrScreencopyManagerV1, ScreencopyManagerData> for EzwmState {
    fn bind(
        _state: &mut Self,
        _dh: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        _global_data: &ScreencopyManagerData,
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for EzwmState {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => {
                init_screencopy_frame(state, data_init, frame, overlay_cursor != 0, &output, None);
            }
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => {
                init_screencopy_frame(
                    state,
                    data_init,
                    frame,
                    overlay_cursor != 0,
                    &output,
                    Some((x, y, width, height)),
                );
            }
            zwlr_screencopy_manager_v1::Request::Destroy => {}
            _ => {}
        }
    }
}

fn init_screencopy_frame(
    state: &mut EzwmState,
    data_init: &mut DataInit<'_, EzwmState>,
    frame: New<ZwlrScreencopyFrameV1>,
    overlay_cursor: bool,
    wl_output: &smithay::reexports::wayland_server::protocol::wl_output::WlOutput,
    logical_region: Option<(i32, i32, i32, i32)>,
) {
    let Some(output) = Output::from_resource(wl_output) else {
        let f = data_init.init(
            frame,
            ScreencopyFrameData {
                output_name: String::new(),
                overlay_cursor,
                region: Rectangle::default(),
                used: AtomicBool::new(true),
                cancelled: Mutex::new(true),
            },
        );
        f.failed();
        return;
    };

    let out_name = output.name();
    let mode_size = output
        .current_mode()
        .map(|m| m.size)
        .unwrap_or_else(|| Size::from((0, 0)));
    let scale = output.current_scale().fractional_scale();

    let region = match logical_region {
        Some((x, y, w, h)) => {
            let px = (x as f64 * scale).round() as i32;
            let py = (y as f64 * scale).round() as i32;
            let pw = (w as f64 * scale).round() as i32;
            let ph = (h as f64 * scale).round() as i32;
            let req = Rectangle::<i32, Physical>::new(Point::from((px, py)), Size::from((pw, ph)));
            let full = Rectangle::<i32, Physical>::from_size(mode_size);
            req.intersection(full).unwrap_or_default()
        }
        None => Rectangle::<i32, Physical>::from_size(mode_size),
    };

    let f = data_init.init(
        frame,
        ScreencopyFrameData {
            output_name: out_name,
            overlay_cursor,
            region,
            used: AtomicBool::new(false),
            cancelled: Mutex::new(false),
        },
    );

    if region.size.w <= 0 || region.size.h <= 0 {
        f.failed();
        return;
    }

    let w = region.size.w as u32;
    let h = region.size.h as u32;
    let stride = w * 4;

    f.buffer(wl_shm::Format::Xrgb8888, w, h, stride);
    if f.version() >= 3 {
        f.buffer_done();
    }
    state.needs_redraw = true;
}

impl Dispatch<ZwlrScreencopyFrameV1, ScreencopyFrameData> for EzwmState {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        data: &ScreencopyFrameData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_screencopy_frame_v1::Request::Copy { buffer } => {
                enqueue_copy(state, resource, data, buffer, false);
            }
            zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => {
                enqueue_copy(state, resource, data, buffer, true);
            }
            zwlr_screencopy_frame_v1::Request::Destroy => {
                if let Ok(mut c) = data.cancelled.lock() {
                    *c = true;
                }
                state
                    .screencopy
                    .pending
                    .retain(|p| p.frame.id() != resource.id());
            }
            _ => {}
        }
    }
}

fn enqueue_copy(
    state: &mut EzwmState,
    resource: &ZwlrScreencopyFrameV1,
    data: &ScreencopyFrameData,
    buffer: WlBuffer,
    with_damage: bool,
) {
    if data.used.swap(true, Ordering::SeqCst) {
        resource.post_error(
            zwlr_screencopy_frame_v1::Error::AlreadyUsed,
            "screencopy frame already used",
        );
        return;
    }

    state.screencopy.pending.push(PendingScreencopy {
        frame: resource.clone(),
        buffer,
        output_name: data.output_name.clone(),
        overlay_cursor: data.overlay_cursor,
        region: data.region,
        with_damage,
    });
    state.needs_redraw = true;
}

/// Fulfills all pending `zwlr-screencopy-unstable-v1` capture requests for `output`
/// using an offscreen `GlesRenderbuffer` + `ExportMem::copy_framebuffer`.
pub fn process_screencopy_for_output(
    output: &Output,
    state: &mut EzwmState,
    renderer: &mut GlesRenderer,
) {
    let output_name = output.name();
    if !state.screencopy.has_pending_for(&output_name) {
        return;
    }

    let mut matching = Vec::new();
    let mut remaining = Vec::new();
    for req in state.screencopy.pending.drain(..) {
        if !req.frame.is_alive() {
            continue;
        }
        if req.output_name == output_name {
            matching.push(req);
        } else {
            remaining.push(req);
        }
    }
    state.screencopy.pending = remaining;

    if matching.is_empty() {
        return;
    }

    let Some(mode) = output.current_mode() else {
        for req in matching {
            req.frame.failed();
        }
        return;
    };

    let out_size = mode.size;
    if out_size.w <= 0 || out_size.h <= 0 {
        for req in matching {
            req.frame.failed();
        }
        return;
    }

    let scale_f = output.current_scale().fractional_scale();
    let clear_color = state.config.background_color;

    for req in matching {
        let res = capture_single_frame(output, state, renderer, out_size, scale_f, clear_color, &req);
        if let Err(err) = res {
            warn!(output = %output_name, ?err, "screencopy frame capture failed");
            req.frame.failed();
        }
    }
}

fn capture_single_frame(
    output: &Output,
    state: &mut EzwmState,
    renderer: &mut GlesRenderer,
    out_size: Size<i32, Physical>,
    scale_f: f64,
    clear_color: smithay::backend::renderer::Color32F,
    req: &PendingScreencopy,
) -> Result<(), String> {
    let elements = collect_output_elements_with_cursor(output, state, renderer, req.overlay_cursor);

    let buf_size = Size::<i32, BufferCoord>::from((out_size.w, out_size.h));
    let mut rbo: GlesRenderbuffer = renderer
        .create_buffer(Fourcc::Abgr8888, buf_size)
        .map_err(|e| format!("create offscreen renderbuffer: {e:?}"))?;

    let mut fb = renderer
        .bind(&mut rbo)
        .map_err(|e| format!("bind offscreen renderbuffer: {e:?}"))?;

    let mut tracker = OutputDamageTracker::new(out_size, scale_f, Transform::Normal);
    tracker
        .render_output(renderer, &mut fb, 0, &elements, clear_color)
        .map_err(|e| format!("render offscreen frame: {e:?}"))?;

    let region_buf = Rectangle::<i32, BufferCoord>::new(
        Point::from((req.region.loc.x, req.region.loc.y)),
        Size::from((req.region.size.w, req.region.size.h)),
    );

    let mapping = renderer
        .copy_framebuffer(&fb, region_buf, Fourcc::Abgr8888)
        .map_err(|e| format!("copy_framebuffer: {e:?}"))?;
    let is_flipped = mapping.flipped();
    let pixels = renderer
        .map_texture(&mapping)
        .map_err(|e| format!("map_texture: {e:?}"))?;

    let w = req.region.size.w as usize;
    let h = req.region.size.h as usize;
    let expected_src_len = w * h * 4;
    if pixels.len() < expected_src_len {
        return Err(format!(
            "mapped texture too small: {} < {}",
            pixels.len(),
            expected_src_len
        ));
    }

    let copy_res = with_buffer_contents_mut(&req.buffer, |ptr, pool_len, spec| -> Result<(), String> {
        let valid_fmt = matches!(
            spec.format,
            wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888 | wl_shm::Format::Xbgr8888 | wl_shm::Format::Abgr8888
        );
        if !valid_fmt {
            return Err(format!("unsupported shm format {:?}", spec.format));
        }
        if spec.width as usize != w || spec.height as usize != h {
            return Err(format!(
                "buffer dimension mismatch: got {}x{}, expected {}x{}",
                spec.width, spec.height, w, h
            ));
        }
        let stride = spec.stride as usize;
        let offset = spec.offset as usize;
        if stride < w * 4 || offset.saturating_add(stride.saturating_mul(h)) > pool_len {
            return Err("shm buffer out of pool bounds".to_string());
        }

        let swap_rb = matches!(spec.format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888);
        let force_opaque = matches!(spec.format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Xbgr8888);

        for dst_y in 0..h {
            let src_y = if is_flipped { h - 1 - dst_y } else { dst_y };
            let src_row = &pixels[src_y * w * 4..(src_y + 1) * w * 4];
            let dst_row_ptr = unsafe { ptr.add(offset + dst_y * stride) };

            if swap_rb {
                for x in 0..w {
                    let i = x * 4;
                    let r = src_row[i];
                    let g = src_row[i + 1];
                    let b = src_row[i + 2];
                    let a = if force_opaque { 0xFF } else { src_row[i + 3] };
                    unsafe {
                        *dst_row_ptr.add(i) = b;
                        *dst_row_ptr.add(i + 1) = g;
                        *dst_row_ptr.add(i + 2) = r;
                        *dst_row_ptr.add(i + 3) = a;
                    }
                }
            } else {
                unsafe {
                    std::ptr::copy_nonoverlapping(src_row.as_ptr(), dst_row_ptr, w * 4);
                }
            }
        }
        Ok(())
    });

    match copy_res {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => {
            req.frame.post_error(
                zwlr_screencopy_frame_v1::Error::InvalidBuffer,
                msg.clone(),
            );
            return Err(msg);
        }
        Err(err) => {
            return Err(format!("shm buffer access error: {err:?}"));
        }
    }

    if req.with_damage && req.frame.version() >= 2 {
        req.frame.damage(0, 0, w as u32, h as u32);
    }
    req.frame.flags(zwlr_screencopy_frame_v1::Flags::empty());

    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    req.frame.ready(
        (secs >> 32) as u32,
        (secs & 0xFFFF_FFFF) as u32,
        dur.subsec_nanos(),
    );
    debug!(output = %output.name(), w, h, "delivered screencopy frame");
    Ok(())
}
