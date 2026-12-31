// SPDX-License-Identifier: AGPL-3.0-or-later
use eframe::egui;

const PNG: &[u8] = include_bytes!("../../../assets/logo-icon.png");

fn decode() -> egui::IconData {
    eframe::icon_data::from_png_bytes(PNG).expect("embedded logo-icon.png is a valid PNG")
}

pub fn window_icon() -> egui::IconData {
    decode()
}

pub fn image(ctx: &egui::Context, size: f32) -> egui::Image<'static> {
    let id = egui::Id::new("rakione-logo");
    let texture = match ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        Some(texture) => texture,
        None => {
            let icon = decode();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            let options = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            let texture = ctx.load_texture("rakione-logo", pixels, options);
            ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        }
    };
    egui::Image::from_texture(egui::load::SizedTexture::new(texture.id(), egui::Vec2::splat(size)))
        .fit_to_exact_size(egui::Vec2::splat(size))
}
