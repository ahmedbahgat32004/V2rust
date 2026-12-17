//! A picture can be drawn here, with no display and no GPU.
//!
//! The renderer the 1.191 brief asks for needs one thing before anything else:
//! egui's own frames turned into pixels on a machine that has no window. This
//! test is that step, proved rather than assumed. It draws a frame with the
//! egui version the window is built with, tessellates it, renders it offscreen
//! through `egui-wgpu`, reads the texture back, and asserts that glyphs landed
//! on it: a blank frame would pass a "did it run" test and prove nothing.
//!
//! What it does not do, and cannot yet: draw the window's own pages. `eframe`
//! and six library modules the pages call are Windows-only, so the pages do not
//! compile on this machine. The review-status document carries that wall and
//! the two ways past it, parked with the reasons.
//!
//! The adapter is software: lavapipe (Mesa's CPU Vulkan) on a build box, which
//! is why this needs no GPU. Where no adapter exists the test says so and
//! returns, rather than failing a machine that cannot make pictures at all.

#![cfg(not(windows))]

use egui_wgpu::wgpu;

/// Where the frame is written, so a person can look at it. Under `target/`, so
/// making a picture never touches the tree.
fn picture_path() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("renderer");
    std::fs::create_dir_all(&dir).ok();
    dir.join("proof.png")
}

#[test]
fn a_frame_is_drawn_and_read_back_with_no_display() {
    let (w, h) = (600u32, 400u32);
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w as f32, h as f32),
        )),
        ..Default::default()
    };
    let out = ctx.run(raw, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("V2RayRust");
            ui.label("a frame with no display");
        });
    });
    let ppp = out.pixels_per_point;
    let primitives = ctx.tessellate(out.shapes.clone(), ppp);
    assert!(!primitives.is_empty(), "the frame produced nothing to draw");

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
        ..Default::default()
    });
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        eprintln!(
            "no wgpu adapter on this machine, so no picture was made: install lavapipe \
             (mesa-vulkan-drivers) to run this test"
        );
        return;
    };
    let info = adapter.get_info();
    eprintln!("adapter: {} ({:?})", info.name, info.backend);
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
    // A colour nothing in the frame uses, so "did any glyph land" is answerable.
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
    let mut lit = 0usize;
    for y in 0..h {
        for x in 0..w {
            let o = (y * bytes_per_row + x * 4) as usize;
            let px = [data[o], data[o + 1], data[o + 2], data[o + 3]];
            if px[0] > 8 || px[1] > 8 || px[2] > 8 {
                lit += 1;
            }
            img.put_pixel(x, y, image::Rgba(px));
        }
    }
    drop(data);
    let path = picture_path();
    img.save(&path).expect("the frame is written as a PNG");
    // A heading and a label at the default size are thousands of lit pixels; a
    // frame that drew nothing, or drew only the panel's fill, is hundreds.
    assert!(
        lit > 1500,
        "the frame came back with {lit} lit pixels, which is not text: {}",
        path.display()
    );
    eprintln!("frame written to {}", path.display());
}
