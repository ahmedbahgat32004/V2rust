//! Turning an egui frame into a PNG, for the tests that look at a page.
//!
//! The window cannot be built on this box - eframe is a Windows dependency and
//! the pages used to live in the window crate - so a page that has been moved
//! into the library is drawn here through the same egui, tessellated, rendered
//! offscreen with the software Vulkan adapter, and read back. The picture is the
//! point: a layout claim that nobody looked at is a guess.

#![allow(dead_code)]

pub mod host;

use egui_wgpu::wgpu;

/// Draw one frame of whatever `add` puts on the page, and write it as a PNG.
///
/// Returns the number of lit pixels: a frame that drew nothing, or drew only a
/// panel's fill, is hundreds, and a frame with text on it is thousands.
pub fn frame_png(
    ctx: &egui::Context,
    w: u32,
    h: u32,
    path: &std::path::Path,
    add: impl FnOnce(&mut egui::Ui),
) -> Option<usize> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w as f32, h as f32),
        )),
        ..Default::default()
    };
    let mut add = Some(add);
    let out = ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal(ctx).bg))
            .show(ctx, |ui| {
                if let Some(f) = add.take() {
                    f(ui);
                }
            });
    });
    let ppp = out.pixels_per_point;
    let primitives = ctx.tessellate(out.shapes.clone(), ppp);

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .expect("a device from the adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = egui_wgpu::Renderer::new(&device, format, None, 1, false);
    for (id, delta) in &out.textures_delta.set {
        renderer.update_texture(&device, &queue, *id, delta);
    }
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [w, h],
        pixels_per_point: ppp,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    renderer.update_buffers(&device, &queue, &mut encoder, &primitives, &screen);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let clear = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        renderer.render(&mut pass.forget_lifetime(), &primitives, &screen);
    }
    let bytes_per_row = (w * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bytes_per_row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(Some(encoder.finish()));
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::Maintain::Wait);
    let data = buffer.slice(..).get_mapped_range();

    let mut img = image::RgbaImage::new(w, h);
    // lit means "not the page's own background": the panel is filled with the
    // palette's bg, so counting every non-black pixel would count the page
    // itself and prove nothing
    let bg = pal(ctx).bg;
    let (br, bgc, bb) = (bg.r() as i32, bg.g() as i32, bg.b() as i32);
    let mut lit = 0usize;
    for y in 0..h {
        for x in 0..w {
            let o = (y * bytes_per_row + x * 4) as usize;
            let px = [data[o], data[o + 1], data[o + 2], data[o + 3]];
            let d = (px[0] as i32 - br).abs() + (px[1] as i32 - bgc).abs() + (px[2] as i32 - bb).abs();
            if d > 12 {
                lit += 1;
            }
            img.put_pixel(x, y, image::Rgba(px));
        }
    }
    drop(data);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    img.save(path).expect("the frame is written as a PNG");
    Some(lit)
}

/// Where a page's picture is written: under `target/`, so making one never
/// touches the tree.
pub fn picture(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("renderer");
    std::fs::create_dir_all(&dir).ok();
    dir.join(name)
}

/// The window's palette, read the way the pages read it.
pub fn pal(ctx: &egui::Context) -> v2rayrust::theme::Pal {
    ctx.memory(|m| m.data.get_temp::<v2rayrust::theme::Pal>(egui::Id::new("pal")))
        .unwrap_or_else(|| v2rayrust::theme::Pal::from_name("dark"))
}

/// A context set up the way the window sets it up: the bundled fonts, the
/// language, and the palette in memory where the pages look for it.
pub fn context(family: &str, pal_name: &str) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(v2rayrust::fonts::definitions(family));
    ctx.memory_mut(|m| {
        m.data
            .insert_temp(egui::Id::new("pal"), v2rayrust::theme::Pal::from_name(pal_name));
    });
    ctx
}
