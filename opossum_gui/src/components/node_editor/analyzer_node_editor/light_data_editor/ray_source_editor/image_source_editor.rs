use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledFileInput, LabeledQuantityInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    error::OpmResult,
    prelude::{ImageSrc, RayDataSource},
};
use std::path::Path;
use uom::si::f64::{Angle, Energy, Length};

/// Applies a fallible mutation to `img` and emits it as a [`RayDataSource`] on success,
/// logging validation errors without dispatching a spurious save event.
fn update_image_src(
    mut img: ImageSrc,
    context: &str,
    on_save: EventHandler<RayDataSource>,
    mutate: impl FnOnce(&mut ImageSrc) -> OpmResult<()>,
) {
    match mutate(&mut img) {
        Ok(()) => on_save.call(img.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for an image-based ray source ([`ImageSrc`]).
#[component]
pub fn ImageSourceEditor(
    image_src: ImageSrc,
    on_save: EventHandler<RayDataSource>,
    readonly: bool,
) -> Element {
    let file_label = image_src
        .file_path()
        .file_name()
        .map_or("no file selected", |f| {
            f.to_str().unwrap_or("no file selected")
        })
        .to_string();

    let img_file = image_src.clone();
    let img_pxl = image_src.clone();
    let img_energy = image_src.clone();
    let img_wvl = image_src.clone();
    let img_angle = image_src.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "imageSrcPixelSize".to_string(),
                label: "Pixel size".to_string(),
                value: image_src.pixel_size(),
                default_unit: "µm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_image_src(
                        img_pxl.clone(),
                        "`set_pixel_size` of ImgSrc",
                        on_save,
                        |img| img.set_pixel_size(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Energy> {
                id: "imageSrcEnergy".to_string(),
                label: "Energy".to_string(),
                value: image_src.energy(),
                default_unit: "mJ",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Energy| {
                    update_image_src(
                        img_energy.clone(),
                        "`set_energy` of ImgSrc",
                        on_save,
                        |img| img.set_energy(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "imageSrcWavelength".to_string(),
                label: "Wavelength".to_string(),
                value: image_src.wavelength(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    update_image_src(
                        img_wvl.clone(),
                        "`set_wavelength` of ImgSrc",
                        on_save,
                        |img| img.set_wavelength(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Angle> {
                id: "imageSrcConeAngle".to_string(),
                label: "Cone Angle".to_string(),
                value: image_src.cone_angle(),
                default_unit: "°",
                readonly,
                onchange: move |val: Angle| {
                    update_image_src(
                        img_angle.clone(),
                        "`set_cone_angle` of ImgSrc",
                        on_save,
                        |img| img.set_cone_angle(val),
                    );
                },
            }
        },
    ];

    rsx! {
        LabeledFileInput {
            id: "imageSrcFileInput".to_string(),
            label: "File:".to_string(),
            value: file_label,
            accept: ".png".to_string(),
            readonly,
            onchange: move |e: Event<FormData>| {
                // Prefer the text value written by the rfd file dialog; fall back to browser files.
                let val = e.value();
                let selected = if val.is_empty() {
                    let files = e.files();
                    if files.is_empty() {
                        None
                    } else {
                        Some(files[0].name())
                    }
                } else {
                    Some(val)
                };
                if let Some(path_str) = selected {
                    update_image_src(
                        img_file.clone(),
                        "`set_file_path` of ImgSrc",
                        on_save,
                        |img| img.set_file_path(Path::new(&path_str).to_path_buf()),
                    );
                }
            },
        }
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
