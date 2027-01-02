//! 360° pictures: where things are in an equirectangular picture as it is
//! looked at, and painting that view.
//!
//! The view is painted with WebGL onto one hidden canvas that all of them
//! share, as a page may have only a few such canvases, and copied from there.
//! The browser build does so through web-sys, since a page's policy may refuse
//! script made from text; the Mac app asks its window with the same steps.

use scormcraft_core::schema::{Panorama, PanoramaPin};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::native::panorama::{caption, paint};

/// Where the learner looks: degrees right, degrees up, and degrees in view
/// from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub yaw: f64,
    pub pitch: f64,
    pub zoom: f64,
}

impl From<&Panorama> for Look {
    fn from(p: &Panorama) -> Self {
        Self { yaw: p.yaw, pitch: p.pitch, zoom: p.zoom }.kept()
    }
}

impl Look {
    /// Within what can be looked at, with the turn from -180 to 180.
    pub fn kept(self) -> Self {
        let n = |v: f64| if v.is_finite() { v } else { 0.0 };
        Self {
            yaw: (n(self.yaw) + 180.0).rem_euclid(360.0) - 180.0,
            pitch: n(self.pitch).clamp(-85.0, 85.0),
            zoom: n(self.zoom).clamp(Panorama::NEAREST, Panorama::WIDEST),
        }
    }

    pub fn turned(self, right: f64, up: f64) -> Self {
        Self { yaw: self.yaw + right, pitch: self.pitch + up, ..self }.kept()
    }

    /// Closer (below 1) or wider.
    pub fn zoomed(self, by: f64) -> Self {
        Self { zoom: self.zoom * by, ..self }.kept()
    }

    /// Half the height of what is in view, one step ahead.
    pub(crate) fn reach(self) -> f64 {
        (self.zoom.to_radians() / 2.0).tan()
    }

    /// Where a place in the picture is on a view of `(w, h)`, from its top
    /// left. `None` when it is behind, or beyond the edges.
    pub fn place(self, yaw: f64, pitch: f64, (w, h): (f64, f64)) -> Option<(f64, f64)> {
        let (y, p, up) = ((yaw - self.yaw).to_radians(), pitch.to_radians(), self.pitch.to_radians());
        let d = (y.sin() * p.cos(), p.sin(), y.cos() * p.cos());
        let (cy, cz) = (d.1 * up.cos() - d.2 * up.sin(), d.1 * up.sin() + d.2 * up.cos());
        if cz <= 0.01 || h <= 0.0 {
            return None;
        }
        let t = self.reach();
        let (nx, ny) = (d.0 / cz / (t * w / h), cy / cz / t);
        (nx.abs() <= 1.0 && ny.abs() <= 1.0).then_some(((1.0 + nx) / 2.0 * w, (1.0 - ny) / 2.0 * h))
    }

    /// What is at a point of a view of `(w, h)`: the turn and height there.
    pub fn at(self, (x, y): (f64, f64), (w, h): (f64, f64)) -> (f64, f64) {
        let t = self.reach();
        let c = ((2.0 * x / w - 1.0) * t * w / h, (1.0 - 2.0 * y / h) * t);
        let up = self.pitch.to_radians();
        let (dy, dz) = (c.1 * up.cos() + up.sin(), up.cos() - c.1 * up.sin());
        let yaw = self.yaw + c.0.atan2(dz).to_degrees();
        ((yaw + 180.0).rem_euclid(360.0) - 180.0, dy.atan2(c.0.hypot(dz)).to_degrees())
    }

    /// Looking straight at a pinned block.
    pub fn toward(self, pin: &PanoramaPin) -> Self {
        Self { yaw: pin.yaw, pitch: pin.pitch, ..self }.kept()
    }
}

pub(crate) const VERTEX: &str = "attribute vec2 p;varying vec2 n;void main(){n=p;gl_Position=vec4(p,0.,1.);}";
/// `v`: turn and height in radians, reach, width over height.
pub(crate) const FRAGMENT: &str = "precision highp float;uniform sampler2D s;uniform vec4 v;varying vec2 n;void main(){\
vec2 c=vec2(n.x*v.z*v.w,n.y*v.z);float y=c.y*cos(v.y)+sin(v.y);float z=cos(v.y)-c.y*sin(v.y);\
float a=v.x+atan(c.x,z);float b=atan(y,length(vec2(c.x,z)));\
gl_FragColor=texture2D(s,vec2(fract(a/6.283185307+.5),.5+b/3.141592654));}";
/// Widest view painted, in the screen's px.
pub(crate) const MOST: f64 = 2048.0;

/// Paint `look` at the picture or video `source` on the canvas `canvas`, both
/// ids of elements. Unless `always`, a paused video is left as it is. False
/// when it couldn't be: no WebGL, or a picture this page may not read.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn paint(canvas: &str, source: &str, look: Look, always: bool) -> bool {
    web::paint(canvas, source, look, always).unwrap_or(false)
}

/// How the picture or video at `url` is asked for. A page in a sandbox, as the
/// server's shared courses and LTI launches are, has an origin of its own, and
/// WebGL may only read what such a page asked for with CORS.
#[cfg(target_arch = "wasm32")]
pub(crate) fn cross_origin(url: &str) -> Option<&'static str> {
    let window = web_sys::window()?;
    let page = window.document()?.url().ok()?;
    asks_with_cors(&window.origin(), &page, url).then_some("anonymous")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cross_origin(_url: &str) -> Option<&'static str> {
    None
}

/// Only in a sandbox, and only for the course's own files: a plain relative
/// path. A server that doesn't answer with CORS would have its picture not
/// shown at all, where without CORS it is shown flat. Anything a browser could
/// read as another site (a scheme, `//`, a backslash, or spaces and control
/// characters it drops) is asked for as before.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn asks_with_cors(origin: &str, page: &str, url: &str) -> bool {
    let plain = !url.is_empty()
        && !url.chars().any(|c| c == '\\' || c.is_whitespace() || c.is_control())
        && !url.starts_with("//")
        && !url.split(['/', '?', '#']).next().unwrap_or_default().contains(':');
    origin == "null" && page.starts_with("http") && plain
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;

    use wasm_bindgen::JsCast;
    use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement, HtmlVideoElement, WebGlRenderingContext as Gl, WebGlUniformLocation};

    use super::{Look, FRAGMENT, MOST, VERTEX};

    struct Painter {
        canvas: HtmlCanvasElement,
        gl: Gl,
        view: WebGlUniformLocation,
        most: f64,
        /// The picture that is loaded now: its element's id and address.
        loaded: (String, String),
    }

    thread_local!(static PAINTER: RefCell<Option<Painter>> = const { RefCell::new(None) });

    fn canvas() -> Option<HtmlCanvasElement> {
        web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into().ok()
    }

    impl Painter {
        fn new() -> Option<Self> {
            let canvas = canvas()?;
            let gl: Gl = canvas.get_context("webgl").ok()??.dyn_into().ok()?;
            let program = gl.create_program()?;
            for (kind, code) in [(Gl::VERTEX_SHADER, VERTEX), (Gl::FRAGMENT_SHADER, FRAGMENT)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(&s, code);
                gl.compile_shader(&s);
                gl.attach_shader(&program, &s);
            }
            gl.link_program(&program);
            if !gl.get_program_parameter(&program, Gl::LINK_STATUS).as_bool().unwrap_or(false) {
                return None;
            }
            gl.use_program(Some(&program));
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&gl.create_buffer()?));
            // One triangle that covers the view.
            let corners = js_sys::Float32Array::from([-1.0f32, -1.0, 3.0, -1.0, -1.0, 3.0].as_slice());
            gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &corners, Gl::STATIC_DRAW);
            let p = gl.get_attrib_location(&program, "p") as u32;
            gl.enable_vertex_attrib_array(p);
            gl.vertex_attrib_pointer_with_i32(p, 2, Gl::FLOAT, false, 0, 0);
            gl.bind_texture(Gl::TEXTURE_2D, Some(&gl.create_texture()?));
            for (what, how) in [
                (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
                (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
                (Gl::TEXTURE_MIN_FILTER, Gl::LINEAR),
                (Gl::TEXTURE_MAG_FILTER, Gl::LINEAR),
            ] {
                gl.tex_parameteri(Gl::TEXTURE_2D, what, how as i32);
            }
            gl.pixel_storei(Gl::UNPACK_FLIP_Y_WEBGL, 1);
            let view = gl.get_uniform_location(&program, "v")?;
            let most = gl.get_parameter(Gl::MAX_TEXTURE_SIZE).ok()?.as_f64()?;
            Some(Self { canvas, gl, view, most, loaded: Default::default() })
        }

        fn load(&mut self, id: &str, source: &web_sys::Element) -> Option<()> {
            let (gl, kind, rgba) = (&self.gl, Gl::UNSIGNED_BYTE, Gl::RGBA);
            if let Some(video) = source.dyn_ref::<HtmlVideoElement>() {
                self.loaded = Default::default();
                return gl.tex_image_2d_with_u32_and_u32_and_video(Gl::TEXTURE_2D, 0, rgba as i32, rgba, kind, video).ok();
            }
            let img = source.dyn_ref::<HtmlImageElement>()?;
            let key = (id.to_owned(), img.current_src());
            if self.loaded == key {
                return Some(());
            }
            self.loaded = Default::default();
            let (w, h) = (f64::from(img.natural_width()), f64::from(img.natural_height()));
            if w.max(h) > self.most {
                // Larger than the graphics chip takes.
                let k = self.most / w.max(h);
                let small = canvas()?;
                small.set_width((w * k) as u32);
                small.set_height((h * k) as u32);
                let to: CanvasRenderingContext2d = small.get_context("2d").ok()??.dyn_into().ok()?;
                to.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, w * k, h * k).ok()?;
                gl.tex_image_2d_with_u32_and_u32_and_canvas(Gl::TEXTURE_2D, 0, rgba as i32, rgba, kind, &small).ok()?;
            } else {
                gl.tex_image_2d_with_u32_and_u32_and_image(Gl::TEXTURE_2D, 0, rgba as i32, rgba, kind, img).ok()?;
            }
            self.loaded = key;
            Some(())
        }
    }

    pub fn paint(canvas: &str, source: &str, look: Look, always: bool) -> Option<bool> {
        let window = web_sys::window()?;
        let doc = window.document()?;
        let from = doc.get_element_by_id(source)?;
        if let Some(v) = from.dyn_ref::<HtmlVideoElement>() {
            if (v.paused() && !always) || v.ready_state() < 2 {
                return Some(true);
            }
        }
        let to: HtmlCanvasElement = doc.get_element_by_id(canvas)?.dyn_into().ok()?;
        let r = to.get_bounding_client_rect();
        let k = window.device_pixel_ratio().min(MOST / r.width().max(r.height()).max(1.0));
        let (w, h) = ((r.width() * k).round() as u32, (r.height() * k).round() as u32);
        if w == 0 || h == 0 {
            return Some(true);
        }
        PAINTER.with_borrow_mut(|kept| {
            if kept.as_ref().is_some_and(|p| p.gl.is_context_lost()) {
                *kept = None;
            }
            if kept.is_none() {
                *kept = Painter::new();
            }
            let p = kept.as_mut()?;
            p.load(source, &from)?;
            if (p.canvas.width(), p.canvas.height()) != (w, h) {
                p.canvas.set_width(w);
                p.canvas.set_height(h);
            }
            p.gl.viewport(0, 0, w as i32, h as i32);
            let (yaw, pitch) = (look.yaw.to_radians() as f32, look.pitch.to_radians() as f32);
            p.gl.uniform4f(Some(&p.view), yaw, pitch, look.reach() as f32, (f64::from(w) / f64::from(h)) as f32);
            p.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
            if (to.width(), to.height()) != (w, h) {
                to.set_width(w);
                to.set_height(h);
            }
            let on: CanvasRenderingContext2d = to.get_context("2d").ok()??.dyn_into().ok()?;
            on.draw_image_with_html_canvas_element(&p.canvas, 0.0, 0.0).ok()?;
            Some(true)
        })
    }
}

/// The words a video says now, from the captions the learner turned on: the
/// view covers the browser's own.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn caption(video: &str) -> String {
    use wasm_bindgen::JsCast;
    let read = || {
        let el = web_sys::window()?.document()?.get_element_by_id(video)?;
        let tracks = el.dyn_ref::<web_sys::HtmlMediaElement>()?.text_tracks()?;
        let on = (0..tracks.length()).filter_map(|i| tracks.get(i)).find(|t| t.mode() == web_sys::TextTrackMode::Showing)?;
        let cues = on.active_cues()?;
        let text = |i| js_sys::Reflect::get(&js_sys::Reflect::get_u32(&cues, i).ok()?, &"text".into()).ok()?.as_string();
        Some((0..cues.length()).filter_map(text).collect::<Vec<_>>().join("\n"))
    };
    read().unwrap_or_default()
}

/// Send the rest of a drag to the element `id`, wherever the pointer goes.
pub(crate) fn hold_pointer(id: &str, pointer: i32) {
    #[cfg(target_arch = "wasm32")]
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id)) {
        let _ = el.set_pointer_capture(pointer);
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::native::panorama::hold_pointer(id, pointer);
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: (f64, f64) = (800.0, 400.0);

    #[test]
    fn a_place_is_where_it_is_seen() {
        let ahead = Look { yaw: 0.0, pitch: 0.0, zoom: 90.0 };
        let near = |a: Option<(f64, f64)>, b: (f64, f64)| a.is_some_and(|a| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6);
        assert!(near(ahead.place(0.0, 0.0, BOX), (400.0, 200.0)));
        // 45° up is the top edge of a view 90° high; 45° right is half way there, as it is twice as wide.
        assert!(near(ahead.place(0.0, 44.999_999_9, BOX), (400.0, 0.0)) || ahead.place(0.0, 44.999_999, BOX).unwrap().1 < 0.01);
        assert!(near(ahead.place(45.0, 0.0, BOX), (600.0, 200.0)));
        assert_eq!(ahead.place(180.0, 0.0, BOX), None);
        assert_eq!(ahead.place(80.0, 0.0, BOX), None, "beyond the edge");
    }

    #[test]
    fn there_and_back() {
        for look in [Look { yaw: 170.0, pitch: 30.0, zoom: 60.0 }, Look { yaw: -20.0, pitch: -70.0, zoom: 100.0 }] {
            for p in [(10.0, 10.0), (400.0, 200.0), (790.0, 300.0)] {
                let (yaw, pitch) = look.at(p, BOX);
                assert!((-180.0..=180.0).contains(&yaw) && (-90.0..=90.0).contains(&pitch));
                let back = look.place(yaw, pitch, BOX).unwrap();
                assert!((back.0 - p.0).abs() < 1e-6 && (back.1 - p.1).abs() < 1e-6, "{p:?} {back:?}");
            }
        }
    }

    #[test]
    fn a_page_in_a_sandbox_asks_for_its_own_pictures_with_cors() {
        let page = "https://courses.example/play/abc/";
        for own in ["media/hall.jpg", "./media/hall.jpg", "/play/abc/media/hall.jpg", "../abc/media/hall.jpg", "media/hall.jpg?v=2"] {
            assert!(asks_with_cors("null", page, own), "{own}");
            assert!(!asks_with_cors("https://courses.example", page, own), "an LMS's page, or the studio: {own}");
        }
        // Another site, or what a browser may read as one.
        for other in [
            "https://cdn.example/hall.jpg", "//cdn.example/hall.jpg", "https://courses.example/play/abc/media/hall.jpg",
            "https:\\\\cdn.example/x.jpg", "\\\\cdn.example/x.jpg", "/\\cdn.example/x.jpg", "http:cdn.example/x.jpg",
            "https:/\t/cdn.example/x.jpg", " //cdn.example/x.jpg", "/\t/cdn.example/x.jpg", "data:image/png;base64,AA", "blob:x", "",
        ] {
            assert!(!asks_with_cors("null", page, other), "{other:?}");
        }
        assert!(!asks_with_cors("null", "file:///C:/course/index.html", "media/hall.jpg"), "a course opened from a folder");
    }

    #[test]
    fn looking_goes_all_the_way_round_but_not_over_the_top() {
        let l = Look { yaw: 170.0, pitch: 80.0, zoom: 75.0 }.turned(20.0, 30.0);
        assert_eq!((l.yaw, l.pitch), (-170.0, 85.0));
        assert_eq!(l.zoomed(0.001).zoom, Panorama::NEAREST);
        assert_eq!(Look { yaw: f64::NAN, pitch: 0.0, zoom: 75.0 }.kept().yaw, 0.0);
    }
}
