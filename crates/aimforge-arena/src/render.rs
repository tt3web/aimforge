//! GDI renderer: 32-bit top-down DIB back buffer, sky/ground gradients, the
//! projected range grid, humanoid targets drawn from the exact same view
//! matrix that is published to memory, the centre reticle and a small HUD.
//! Each frame ends with one `BitBlt` to the window DC.

use core::ffi::c_void;

use crate::memory as mem;
use crate::scene as sc;
use crate::winapi as w;

type Color = (u8, u8, u8);

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const SKY_TOP: Color = (6, 10, 16);
const SKY_HORIZON: Color = (26, 50, 60);
const GROUND_FAR: Color = (12, 20, 26);
const GROUND_NEAR: Color = (19, 32, 40);
const HORIZON: Color = (56, 98, 112);
const GRID: Color = (25, 46, 58);
const GRID_MAJOR: Color = (36, 66, 80);
const MARKER: Color = (44, 80, 94);
const TORSO: Color = (224, 88, 60);
const LIMB: Color = (160, 60, 43);
const HEAD: Color = (255, 198, 107);
const OUTLINE: Color = (18, 12, 10);
const VISOR: Color = (16, 24, 32);
const SHADOW: Color = (5, 9, 13);
const HEALTH_BG: Color = (16, 26, 32);
const HEALTH_FG: Color = (61, 220, 151);
const RETICLE: Color = (234, 255, 245);
const ACCENT: Color = (61, 220, 151);
const TEXT: Color = (222, 233, 238);
const TEXT_DIM: Color = (128, 152, 163);

const SKY_BANDS: usize = 24;
const GROUND_BANDS: usize = 10;
const MAX_POINTS: usize = 64;

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let part = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8
    };
    (part(a.0, b.0), part(a.1, b.1), part(a.2, b.2))
}

/// Saturating screen-coordinate conversion (GDI stays far from overflow).
fn to_i32(value: f32) -> i32 {
    value.round().clamp(-30000.0, 30000.0) as i32
}

pub struct Renderer {
    hwnd: w::Hwnd,
    window_dc: w::Hdc,
    mem_dc: w::Hdc,
    back_bmp: w::Hbitmap,
    old_bmp: w::Hgdiobj,
    pixels: *mut u8,
    width: i32,
    height: i32,
    scale: f32,
    focal: f32,
    sky: [w::Hbrush; SKY_BANDS],
    ground: [w::Hbrush; GROUND_BANDS],
    horizon_brush: w::Hbrush,
    marker_brush: w::Hbrush,
    torso_brush: w::Hbrush,
    limb_brush: w::Hbrush,
    head_brush: w::Hbrush,
    shadow_brush: w::Hbrush,
    visor_brush: w::Hbrush,
    health_bg_brush: w::Hbrush,
    health_fg_brush: w::Hbrush,
    reticle_brush: w::Hbrush,
    accent_brush: w::Hbrush,
    grid_pen: w::Hpen,
    grid_major_pen: w::Hpen,
    outline_pen: w::Hpen,
    reticle_pen: w::Hpen,
    null_pen: w::Hgdiobj,
    null_brush: w::Hgdiobj,
    title_font: w::Hfont,
    label_font: w::Hfont,
    mono_font: w::Hfont,
    mono_small_font: w::Hfont,
}

fn brush(color: Color) -> Result<w::Hbrush, String> {
    // SAFETY: plain GDI call; a null return is reported as an error.
    let handle = unsafe { w::CreateSolidBrush(rgb(color.0, color.1, color.2)) };
    if handle.is_null() {
        Err("CreateSolidBrush failed".to_string())
    } else {
        Ok(handle)
    }
}

fn pen(width: i32, color: Color) -> Result<w::Hpen, String> {
    // SAFETY: plain GDI call; a null return is reported as an error.
    let handle = unsafe { w::CreatePen(w::PS_SOLID, width.max(1), rgb(color.0, color.1, color.2)) };
    if handle.is_null() {
        Err("CreatePen failed".to_string())
    } else {
        Ok(handle)
    }
}

fn font(face: &str, weight: i32, px: i32) -> Result<w::Hfont, String> {
    let face_wide = w::wide(face);
    // SAFETY: `face_wide` is a NUL-terminated UTF-16 string that outlives the call.
    let handle = unsafe {
        w::CreateFontW(
            -px.max(8),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            w::DEFAULT_CHARSET,
            w::OUT_DEFAULT_PRECIS,
            w::CLIP_DEFAULT_PRECIS,
            w::CLEARTYPE_QUALITY,
            w::DEFAULT_PITCH | w::FF_DONTCARE,
            face_wide.as_ptr(),
        )
    };
    if handle.is_null() {
        Err(format!("CreateFontW({face}) failed"))
    } else {
        Ok(handle)
    }
}

impl Renderer {
    pub fn new(hwnd: w::Hwnd, width: i32, height: i32) -> Result<Renderer, String> {
        if width <= 0 || height <= 0 {
            return Err(format!("invalid back buffer size {width}x{height}"));
        }
        let scale = height as f32 / 1080.0;
        let focal = sc::focal_px(height as f32);

        // SAFETY: `hwnd` is a live window; a null DC is an error.
        let window_dc = unsafe { w::GetDC(hwnd) };
        if window_dc.is_null() {
            return Err("GetDC(hwnd) returned null".to_string());
        }
        // SAFETY: `window_dc` is a valid DC.
        let mem_dc = unsafe { w::CreateCompatibleDC(window_dc) };
        if mem_dc.is_null() {
            // SAFETY: releases the DC obtained above.
            unsafe { w::ReleaseDC(hwnd, window_dc) };
            return Err("CreateCompatibleDC failed".to_string());
        }

        let info = w::BitmapInfo {
            header: w::BitmapInfoHeader {
                size: std::mem::size_of::<w::BitmapInfoHeader>() as u32,
                width,
                height: -height, // top-down rows
                planes: 1,
                bit_count: 32,
                compression: w::BI_RGB,
                ..Default::default()
            },
            colors: [0],
        };
        let mut pixels: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` describes a 32 bpp top-down DIB; `pixels` receives its bits.
        let back_bmp = unsafe {
            w::CreateDIBSection(
                window_dc,
                &info,
                w::DIB_RGB_COLORS,
                &mut pixels,
                std::ptr::null_mut(),
                0,
            )
        };
        if back_bmp.is_null() || pixels.is_null() {
            // SAFETY: cleans up the DCs created above.
            unsafe {
                w::DeleteDC(mem_dc);
                w::ReleaseDC(hwnd, window_dc);
            }
            return Err(format!(
                "CreateDIBSection({width}x{height}) failed: win32 error {}",
                w::last_error()
            ));
        }
        // SAFETY: `mem_dc` is valid and `back_bmp` is a fresh bitmap.
        let old_bmp = unsafe { w::SelectObject(mem_dc, back_bmp) };

        let mut sky = [std::ptr::null_mut(); SKY_BANDS];
        for (index, slot) in sky.iter_mut().enumerate() {
            let t = (index as f32 + 0.5) / SKY_BANDS as f32;
            *slot = brush(mix(SKY_TOP, SKY_HORIZON, t.powf(1.6)))?;
        }
        let mut ground = [std::ptr::null_mut(); GROUND_BANDS];
        for (index, slot) in ground.iter_mut().enumerate() {
            let t = (index as f32 + 0.5) / GROUND_BANDS as f32;
            *slot = brush(mix(GROUND_FAR, GROUND_NEAR, t))?;
        }

        let null_pen = {
            // SAFETY: GetStockObject with NULL_PEN always succeeds.
            unsafe { w::GetStockObject(w::NULL_PEN) }
        };
        let null_brush = {
            // SAFETY: GetStockObject with NULL_BRUSH always succeeds.
            unsafe { w::GetStockObject(w::NULL_BRUSH) }
        };
        let outline_width = (2.5 * scale).round().max(2.0) as i32;
        let reticle_width = (2.0 * scale).round().max(1.0) as i32;
        let grid_width = (1.0 * scale).round().max(1.0) as i32;

        let renderer = Renderer {
            hwnd,
            window_dc,
            mem_dc,
            back_bmp,
            old_bmp,
            pixels: pixels as *mut u8,
            width,
            height,
            scale,
            focal,
            sky,
            ground,
            horizon_brush: brush(HORIZON)?,
            marker_brush: brush(MARKER)?,
            torso_brush: brush(TORSO)?,
            limb_brush: brush(LIMB)?,
            head_brush: brush(HEAD)?,
            shadow_brush: brush(SHADOW)?,
            visor_brush: brush(VISOR)?,
            health_bg_brush: brush(HEALTH_BG)?,
            health_fg_brush: brush(HEALTH_FG)?,
            reticle_brush: brush(RETICLE)?,
            accent_brush: brush(ACCENT)?,
            grid_pen: pen(grid_width, GRID)?,
            grid_major_pen: pen(grid_width + 1, GRID_MAJOR)?,
            outline_pen: pen(outline_width, OUTLINE)?,
            reticle_pen: pen(reticle_width, RETICLE)?,
            null_pen,
            null_brush,
            title_font: font("Segoe UI", w::FW_BOLD, (34.0 * scale).round() as i32)?,
            label_font: font("Segoe UI", w::FW_SEMIBOLD, (15.0 * scale).round() as i32)?,
            mono_font: font("Consolas", w::FW_NORMAL, (17.0 * scale).round() as i32)?,
            mono_small_font: font("Consolas", w::FW_NORMAL, (14.0 * scale).round() as i32)?,
        };
        Ok(renderer)
    }

    /// Renders one frame from `world` and blits it to the window.
    pub fn draw(&self, world: &sc::World, fps: f32) {
        let dc = self.mem_dc;
        let (width, height) = (self.width, self.height);
        let s = self.scale;
        let focal = self.focal;
        let view = &world.view;

        // 1. Sky gradient over the whole buffer.
        for index in 0..SKY_BANDS {
            let y0 = height * index as i32 / SKY_BANDS as i32;
            let y1 = height * (index + 1) as i32 / SKY_BANDS as i32;
            self.fill_rect(dc, &self.sky[index], 0, y0, width, y1);
        }

        // 2. Ground below the (pitch-dependent) horizon.
        let horizon_f = height as f32 * 0.5 + world.pitch.tan() * focal;
        let horizon = horizon_f.clamp(-4.0, height as f32 + 4.0) as i32;
        if horizon < height {
            let top = horizon.max(0);
            let span = height - top;
            for index in 0..GROUND_BANDS {
                let y0 = top + span * index as i32 / GROUND_BANDS as i32;
                let y1 = top + span * (index + 1) as i32 / GROUND_BANDS as i32;
                self.fill_rect(dc, &self.ground[index], 0, y0, width, y1);
            }
        }
        if (-2..=height + 2).contains(&horizon) {
            self.fill_rect(dc, &self.horizon_brush, 0, horizon - 1, width, horizon + 2);
        }

        // 3. Range grid and back-wall markers (same projection as the engine).
        self.draw_grid(dc, view);

        // 4. Targets, far to near; the two behind the camera are skipped by
        //    `entity_drawable` (depth test), so they are never drawn.
        let depth_of = |index: usize| -> f32 {
            let p = world.positions[index];
            view[12] * p[0] + view[13] * p[1] + view[14] * p[2] + view[15]
        };
        let mut order: [usize; mem::ENTITY_COUNT] = std::array::from_fn(|index| index);
        order.sort_by(|&a, &b| depth_of(b).total_cmp(&depth_of(a)));
        for &index in &order {
            let origin = world.positions[index];
            if sc::entity_drawable(view, origin, width as f32, height as f32) {
                self.draw_enemy(dc, view, origin);
            }
        }

        // 5. Reticle at the exact screen centre.
        self.draw_reticle(dc);

        // 6. HUD.
        self.draw_hud(dc, world, fps, s);

        // 7. Present.
        // SAFETY: both DCs are valid and the back buffer is `width` x `height`.
        unsafe {
            w::BitBlt(self.window_dc, 0, 0, width, height, dc, 0, 0, w::SRCCOPY);
        }
    }

    /// Writes the last rendered back buffer as a bottom-up 32 bpp BMP.
    pub fn capture_bmp(&self, path: &str) -> Result<(), String> {
        let (width, height) = (self.width as usize, self.height as usize);
        if self.pixels.is_null() {
            return Err("back buffer has no pixel memory".to_string());
        }
        let row = width * 4;
        let data_size = row * height;
        let file_size = 54 + data_size;
        let mut out: Vec<u8> = Vec::with_capacity(file_size);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(file_size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(width as i32).to_le_bytes());
        out.extend_from_slice(&(height as i32).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(data_size as u32).to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&2835i32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        // SAFETY: the DIB section is `width * height * 4` bytes and lives as
        // long as the renderer; rows are top-down BGRA.
        let raw = unsafe { std::slice::from_raw_parts(self.pixels, data_size) };
        for y in (0..height).rev() {
            out.extend_from_slice(&raw[y * row..(y + 1) * row]);
        }
        std::fs::write(path, out).map_err(|error| format!("write {path}: {error}"))
    }

    /* ----------------------------- primitives ----------------------------- */

    fn fill_rect(&self, dc: w::Hdc, brush: &w::Hbrush, left: i32, top: i32, right: i32, bottom: i32) {
        if right <= left || bottom <= top {
            return;
        }
        let rect = w::Rect { left, top, right, bottom };
        // SAFETY: `rect` is valid; `brush` is an owned GDI brush.
        unsafe {
            w::FillRect(dc, &rect, *brush);
        }
    }

    fn fill_rect_f(&self, dc: w::Hdc, brush: &w::Hbrush, left: f32, top: f32, right: f32, bottom: f32) {
        self.fill_rect(dc, brush, to_i32(left), to_i32(top), to_i32(right), to_i32(bottom));
    }

    /// Fills a screen-space ellipse with `brush` and no outline.
    fn fill_ellipse(&self, dc: w::Hdc, brush: &w::Hbrush, left: f32, top: f32, right: f32, bottom: f32) {
        // SAFETY: DC and GDI objects are valid; coordinates are clamped.
        unsafe {
            let old_brush = w::SelectObject(dc, *brush);
            let old_pen = w::SelectObject(dc, self.null_pen);
            w::Ellipse(dc, to_i32(left), to_i32(top), to_i32(right), to_i32(bottom));
            w::SelectObject(dc, old_pen);
            w::SelectObject(dc, old_brush);
        }
    }

    /// Fills a screen-space ellipse with `brush` and the enemy outline pen.
    fn fill_ellipse_outlined(&self, dc: w::Hdc, brush: &w::Hbrush, left: f32, top: f32, right: f32, bottom: f32) {
        // SAFETY: DC and GDI objects are valid; coordinates are clamped.
        unsafe {
            let old_brush = w::SelectObject(dc, *brush);
            let old_pen = w::SelectObject(dc, self.outline_pen);
            w::Ellipse(dc, to_i32(left), to_i32(top), to_i32(right), to_i32(bottom));
            w::SelectObject(dc, old_pen);
            w::SelectObject(dc, old_brush);
        }
    }

    fn fill_round_rect(&self, dc: w::Hdc, brush: &w::Hbrush, left: f32, top: f32, right: f32, bottom: f32, radius: f32) {
        let r = radius.max(1.0);
        // SAFETY: DC and GDI objects are valid; coordinates are clamped.
        unsafe {
            let old_brush = w::SelectObject(dc, *brush);
            let old_pen = w::SelectObject(dc, self.null_pen);
            w::RoundRect(
                dc,
                to_i32(left),
                to_i32(top),
                to_i32(right),
                to_i32(bottom),
                to_i32(r * 2.0),
                to_i32(r * 2.0),
            );
            w::SelectObject(dc, old_pen);
            w::SelectObject(dc, old_brush);
        }
    }

    /// Fills a world-space polygon (3..=8 points) with `brush` and `pen`.
    /// Returns false when any vertex is behind the camera or wildly off screen.
    fn fill_world_poly(
        &self,
        dc: w::Hdc,
        view: &[f32; 16],
        points: &[[f32; 3]],
        brush: w::Hbrush,
        pen: w::Hgdiobj,
    ) -> bool {
        if points.len() > 8 || points.len() < 3 {
            return false;
        }
        let mut pts = [w::Point::default(); 8];
        for (index, point) in points.iter().enumerate() {
            match sc::project(view, *point, self.width as f32, self.height as f32) {
                Some((sx, sy, depth))
                    if depth > sc::NEAR_DRAW && sx.abs() < 19_000.0 && sy.abs() < 19_000.0 =>
                {
                    pts[index] = w::Point { x: to_i32(sx), y: to_i32(sy) };
                }
                _ => return false,
            }
        }
        // SAFETY: DC and GDI objects are valid; `pts[..len]` holds screen points.
        unsafe {
            let old_brush = w::SelectObject(dc, brush);
            let old_pen = w::SelectObject(dc, pen);
            w::Polygon(dc, pts.as_ptr(), points.len() as i32);
            w::SelectObject(dc, old_pen);
            w::SelectObject(dc, old_brush);
        }
        true
    }

    /// Draws a world-space polyline, breaking it where points leave the near
    /// plane or the coordinate cap.
    fn polyline(&self, dc: w::Hdc, view: &[f32; 16], points: &[[f32; 3]], pen: w::Hpen) {
        let mut run = [w::Point::default(); MAX_POINTS];
        let mut count = 0usize;
        // SAFETY: `pen` is an owned GDI pen; restored to NULL_PEN at the end.
        unsafe {
            w::SelectObject(dc, pen);
        }
        for point in points {
            match sc::project(view, *point, self.width as f32, self.height as f32) {
                Some((sx, sy, depth))
                    if depth > sc::NEAR_DRAW && sx.abs() < 19_000.0 && sy.abs() < 19_000.0 =>
                {
                    if count == MAX_POINTS {
                        // SAFETY: `count` valid points are in `run`.
                        unsafe {
                            w::Polyline(dc, run.as_ptr(), count as i32);
                        }
                        count = 0;
                    }
                    run[count] = w::Point { x: to_i32(sx), y: to_i32(sy) };
                    count += 1;
                }
                _ => {
                    if count >= 2 {
                        // SAFETY: `count` valid points are in `run`.
                        unsafe {
                            w::Polyline(dc, run.as_ptr(), count as i32);
                        }
                    }
                    count = 0;
                }
            }
        }
        if count >= 2 {
            // SAFETY: `count` valid points are in `run`.
            unsafe {
                w::Polyline(dc, run.as_ptr(), count as i32);
            }
        }
        // SAFETY: restores the stock NULL_PEN on the memory DC.
        unsafe {
            w::SelectObject(dc, self.null_pen);
        }
    }

    /* ------------------------------- scene -------------------------------- */

    fn draw_grid(&self, dc: w::Hdc, view: &[f32; 16]) {
        let mut pts = [[0.0f32; 3]; MAX_POINTS];
        // Lanes along Z (constant x).
        for lane in -4..=4 {
            let x = lane as f32 * 250.0;
            let mut count = 0usize;
            let mut z = 80.0f32;
            while z <= 2600.0 && count < pts.len() {
                pts[count] = [x, sc::GROUND_Y, z];
                count += 1;
                z += 80.0;
            }
            let pen = if lane == 0 { self.grid_major_pen } else { self.grid_pen };
            self.polyline(dc, view, &pts[..count], pen);
        }
        // Cross lines (constant z).
        for cross in 0..=12 {
            let z = 100.0 + cross as f32 * 200.0;
            let mut count = 0usize;
            let mut x = -1000.0f32;
            while x <= 1000.0 && count < pts.len() {
                pts[count] = [x, sc::GROUND_Y, z];
                count += 1;
                x += 100.0;
            }
            let pen = if cross % 5 == 0 { self.grid_major_pen } else { self.grid_pen };
            self.polyline(dc, view, &pts[..count], pen);
        }
        // Back-wall posts at z = 2500.
        for post in -3..=3 {
            let x = post as f32 * 300.0;
            let corners = [
                [x - 16.0, sc::GROUND_Y, 2500.0],
                [x + 16.0, sc::GROUND_Y, 2500.0],
                [x + 16.0, sc::GROUND_Y + 78.0, 2500.0],
                [x - 16.0, sc::GROUND_Y + 78.0, 2500.0],
            ];
            self.fill_world_poly(dc, view, &corners, self.marker_brush, self.null_pen);
        }
    }

    /// Draws one target: contact shadow, legs, arms, torso, helmet head with
    /// visor and a full health bar. Every vertex goes through `sc::project`
    /// with the published view matrix, so the drawing matches the memory.
    fn draw_enemy(&self, dc: w::Hdc, view: &[f32; 16], origin: [f32; 3]) {
        let (ox, oy, oz) = (origin[0], origin[1], origin[2]);
        let width = self.width as f32;
        let height = self.height as f32;
        let focal = self.focal;
        let project = |dx: f32, dy: f32| sc::project(view, [ox + dx, oy + dy, oz], width, height);

        // Contact shadow at the feet bone.
        if let Some((fx, fy, depth)) = project(0.0, mem::FEET_OFFSET_Y) {
            if depth > sc::NEAR_DRAW {
                let rx = 30.0 * focal / depth;
                let ry = 7.0 * focal / depth;
                self.fill_ellipse(dc, &self.shadow_brush, fx - rx, fy - ry, fx + rx, fy + ry);
            }
        }

        let part = |points: &[(f32, f32)]| -> Vec<[f32; 3]> {
            points.iter().map(|&(dx, dy)| [ox + dx, oy + dy, oz]).collect()
        };

        // Legs.
        let left_leg = part(&[(-19.0, -10.0), (-5.0, -10.0), (-5.0, -95.0), (-19.0, -95.0)]);
        self.fill_world_poly(dc, view, &left_leg, self.limb_brush, self.outline_pen);
        let right_leg = part(&[(5.0, -10.0), (19.0, -10.0), (19.0, -95.0), (5.0, -95.0)]);
        self.fill_world_poly(dc, view, &right_leg, self.limb_brush, self.outline_pen);
        // Arms.
        let left_arm = part(&[(-40.0, 27.0), (-29.0, 27.0), (-31.0, -12.0), (-41.0, -12.0)]);
        self.fill_world_poly(dc, view, &left_arm, self.limb_brush, self.outline_pen);
        let right_arm = part(&[(29.0, 27.0), (40.0, 27.0), (41.0, -12.0), (31.0, -12.0)]);
        self.fill_world_poly(dc, view, &right_arm, self.limb_brush, self.outline_pen);
        // Torso (shoulders to hips).
        let torso = part(&[(-30.0, 29.0), (30.0, 29.0), (23.0, -10.0), (-23.0, -10.0)]);
        self.fill_world_poly(dc, view, &torso, self.torso_brush, self.outline_pen);

        // Head: centred on the head bone (origin Y + 40), radius 20 world units.
        if let Some((hx, hy, hd)) = project(0.0, mem::HEAD_OFFSET_Y) {
            if hd > sc::NEAR_DRAW {
                let r = 20.0 * focal / hd;
                if hx > -r * 2.0 && hx < width + r * 2.0 && hy > -r * 4.0 && hy < height + r * 4.0 {
                    self.fill_ellipse_outlined(dc, &self.head_brush, hx - r, hy - r, hx + r, hy + r);
                    // Visor band.
                    self.fill_round_rect(
                        dc,
                        &self.visor_brush,
                        hx - r * 0.62,
                        hy - r * 0.30,
                        hx + r * 0.62,
                        hy + r * 0.10,
                        r * 0.36,
                    );
                    // Health bar above the helmet.
                    let bar_w = 26.0 * focal / hd;
                    let bar_h = (5.0 * focal / hd).max(3.0);
                    let gap = (9.0 * focal / hd).max(6.0);
                    let top = hy - r - gap - bar_h;
                    let pad = (2.0 * self.scale).max(1.5);
                    self.fill_rect_f(
                        dc,
                        &self.health_bg_brush,
                        hx - bar_w * 0.5 - pad,
                        top - pad,
                        hx + bar_w * 0.5 + pad,
                        top + bar_h + pad,
                    );
                    self.fill_rect_f(
                        dc,
                        &self.health_fg_brush,
                        hx - bar_w * 0.5,
                        top,
                        hx + bar_w * 0.5,
                        top + bar_h,
                    );
                }
            }
        }
    }

    fn draw_reticle(&self, dc: w::Hdc) {
        let s = self.scale;
        let cx = self.width / 2;
        let cy = self.height / 2;
        let r = (11.0 * s).round().max(5.0) as i32;
        let gap = (5.0 * s).round().max(3.0) as i32;
        let len = (9.0 * s).round().max(5.0) as i32;
        let thickness = (2.0 * s).round().max(1.0) as i32;
        let half = thickness / 2;
        // Ring.
        // SAFETY: DC and GDI objects are valid; coordinates are clamped.
        unsafe {
            let old_brush = w::SelectObject(dc, self.null_brush);
            let old_pen = w::SelectObject(dc, self.reticle_pen);
            w::Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
            w::SelectObject(dc, old_pen);
            w::SelectObject(dc, old_brush);
        }
        // Four ticks outside the ring.
        self.fill_rect(dc, &self.reticle_brush, cx - r - gap - len, cy - half, cx - r - gap, cy - half + thickness);
        self.fill_rect(dc, &self.reticle_brush, cx + r + gap, cy - half, cx + r + gap + len, cy - half + thickness);
        self.fill_rect(dc, &self.reticle_brush, cx - half, cy - r - gap - len, cx - half + thickness, cy - r - gap);
        self.fill_rect(dc, &self.reticle_brush, cx - half, cy + r + gap, cx - half + thickness, cy + r + gap + len);
        // Centre dot.
        let d = (1.6 * s).round().max(1.0) as i32;
        self.fill_ellipse(dc, &self.accent_brush, (cx - d) as f32, (cy - d) as f32, (cx + d) as f32, (cy + d) as f32);
    }

    fn draw_hud(&self, dc: w::Hdc, world: &sc::World, fps: f32, s: f32) {
        let width = self.width;
        let height = self.height;
        let margin = (46.0 * s).round() as i32;
        let title_size = (44.0 * s).round() as i32;
        let line = (24.0 * s).round() as i32;

        // Title block (top-left) with an accent bar.
        self.fill_rect(
            dc,
            &self.accent_brush,
            margin - (16.0 * s).round() as i32,
            (36.0 * s).round() as i32,
            margin - (10.0 * s).round() as i32,
            (72.0 * s).round() as i32,
        );
        self.text(dc, "AIMFORGE ARENA", margin, (30.0 * s).round() as i32, width, (30.0 * s).round() as i32 + title_size, TEXT, &self.title_font, w::DT_LEFT);
        self.text(
            dc,
            "PHASE 1  //  LIVE TARGET RANGE",
            margin,
            (82.0 * s).round() as i32,
            width,
            (82.0 * s).round() as i32 + line,
            ACCENT,
            &self.label_font,
            w::DT_LEFT,
        );

        // Telemetry block (top-right, mono).
        let right = width - margin;
        let top = (32.0 * s).round() as i32;
        let right_align = w::DT_RIGHT;
        let lines = [
            (format!("IN VIEW   {:>2} / {}", world.visible, mem::ENTITY_COUNT), TEXT),
            (format!("FPS       {:>3.0}", fps), TEXT),
            (format!("YAW     {:>+6.1}\u{00B0}", world.yaw.to_degrees()), TEXT_DIM),
            (format!("PITCH   {:>+6.1}\u{00B0}", world.pitch.to_degrees()), TEXT_DIM),
        ];
        for (index, (label, color)) in lines.iter().enumerate() {
            let y = top + index as i32 * (line + (4.0 * s).round() as i32);
            self.text(dc, label, 0, y, right, y + line, *color, &self.mono_font, right_align);
        }

        // Controls (bottom-left).
        let bottom = height - (40.0 * s).round() as i32;
        self.text(dc, "ESC  QUIT", margin, bottom, width, bottom + line, TEXT, &self.label_font, w::DT_LEFT);
        self.text(dc, "MOUSE  LOOK", margin, bottom - line - (4.0 * s).round() as i32, width, bottom - (4.0 * s).round() as i32, TEXT_DIM, &self.label_font, w::DT_LEFT);

        // Camera tag (bottom-right).
        let aspect = width as f32 / height.max(1) as f32;
        let tag = format!("VFOV 60\u{00B0}  /  ASPECT {aspect:.2}:1  /  VIEW-ONLY CAMERA");
        let tag_line = (20.0 * s).round() as i32;
        self.text(
            dc,
            &tag,
            0,
            bottom,
            right,
            bottom + tag_line,
            TEXT_DIM,
            &self.mono_small_font,
            w::DT_RIGHT,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        dc: w::Hdc,
        text: &str,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        color: Color,
        font: &w::Hfont,
        align: u32,
    ) {
        let wide = w::wide(text);
        let mut rect = w::Rect { left, top, right, bottom };
        // SAFETY: `wide` is NUL-terminated UTF-16; `rect` is writable; `font`
        // is an owned GDI font that is restored after the call.
        unsafe {
            let old = w::SelectObject(dc, *font);
            w::SetBkMode(dc, w::TRANSPARENT);
            w::SetTextColor(dc, rgb(color.0, color.1, color.2));
            w::DrawTextW(
                dc,
                wide.as_ptr(),
                wide.len() as i32 - 1,
                &mut rect,
                align | w::DT_SINGLELINE | w::DT_NOCLIP,
            );
            w::SelectObject(dc, old);
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: every handle below was created by this renderer, is not
        // selected into any DC at this point, and is deleted exactly once.
        unsafe {
            w::SelectObject(self.mem_dc, self.old_bmp);
            w::DeleteObject(self.back_bmp);
            for handle in &self.sky {
                w::DeleteObject(*handle);
            }
            for handle in &self.ground {
                w::DeleteObject(*handle);
            }
            for handle in [
                self.horizon_brush,
                self.marker_brush,
                self.torso_brush,
                self.limb_brush,
                self.head_brush,
                self.shadow_brush,
                self.visor_brush,
                self.health_bg_brush,
                self.health_fg_brush,
                self.reticle_brush,
                self.accent_brush,
            ] {
                w::DeleteObject(handle);
            }
            for handle in [
                self.grid_pen,
                self.grid_major_pen,
                self.outline_pen,
                self.reticle_pen,
                self.title_font,
                self.label_font,
                self.mono_font,
                self.mono_small_font,
            ] {
                w::DeleteObject(handle);
            }
            w::DeleteDC(self.mem_dc);
            w::ReleaseDC(self.hwnd, self.window_dc);
        }
    }
}
