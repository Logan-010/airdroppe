use super::code_input::{normalize, valid};
use gloo_timers::future::TimeoutFuture;
use leptos::{html, prelude::*};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

fn stop(stream: &web_sys::MediaStream) {
    for track in stream.get_tracks().iter() {
        if let Ok(track) = track.dyn_into::<web_sys::MediaStreamTrack>() {
            track.stop();
        }
    }
}

#[component]
pub fn Scanner(code: RwSignal<String>, disabled: Signal<bool>) -> impl IntoView {
    let video = NodeRef::<html::Video>::new();
    let running = RwSignal::new(false);
    let generation = StoredValue::new(0_u64);
    let stream = StoredValue::new_local(None::<web_sys::MediaStream>);
    let error = RwSignal::new(String::new());
    on_cleanup(move || {
        running.set(false);
        generation.update_value(|value| *value += 1);
        if let Some(value) = stream.get_value() {
            stop(&value);
        }
    });
    let start = move |_| {
        generation.update_value(|value| *value += 1);
        let current = generation.get_value();
        running.set(true);
        error.set(String::new());
        leptos::task::spawn_local(async move {
            let mut owned_stream = None;
            let result = async {
                let constraints = web_sys::MediaStreamConstraints::new();
                let camera = js_sys::Object::new();
                js_sys::Reflect::set(&camera, &"facingMode".into(), &"environment".into())?;
                constraints.set_video(&camera);
                constraints.set_audio(&JsValue::FALSE);
                let devices = window().navigator().media_devices()?;
                let value =
                    JsFuture::from(devices.get_user_media_with_constraints(&constraints)?).await?;
                let media = value.dyn_into::<web_sys::MediaStream>()?;
                if running.try_get_untracked() != Some(true)
                    || generation.try_get_value() != Some(current)
                {
                    stop(&media);
                    return Ok(());
                }
                owned_stream = Some(media.clone());
                stream.set_value(Some(media.clone()));
                let element = video
                    .get_untracked()
                    .ok_or_else(|| JsValue::from_str("Camera view is unavailable"))?;
                element.set_src_object(Some(&media));
                JsFuture::from(element.play()?).await?;
                let canvas = document()
                    .create_element("canvas")?
                    .dyn_into::<web_sys::HtmlCanvasElement>()?;
                let context = canvas
                    .get_context("2d")?
                    .ok_or_else(|| JsValue::from_str("Canvas is unavailable"))?
                    .dyn_into::<web_sys::CanvasRenderingContext2d>()?;
                while running.try_get_untracked() == Some(true)
                    && generation.try_get_value() == Some(current)
                {
                    if disabled.get_untracked() {
                        break;
                    }
                    let width = element.video_width().min(640);
                    let height = if element.video_width() == 0 {
                        0
                    } else {
                        element.video_height() * width / element.video_width()
                    };
                    if width > 0 && height > 0 {
                        canvas.set_width(width);
                        canvas.set_height(height);
                        context.draw_image_with_html_video_element_and_dw_and_dh(
                            &element,
                            0.0,
                            0.0,
                            width.into(),
                            height.into(),
                        )?;
                        let image = context
                            .get_image_data(0.0, 0.0, width.into(), height.into())?
                            .data();
                        let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(
                            width as usize,
                            height as usize,
                            |x, y| {
                                let index = (y * width as usize + x) * 4;
                                ((u16::from(image[index])
                                    + u16::from(image[index + 1])
                                    + u16::from(image[index + 2]))
                                    / 3) as u8
                            },
                        );
                        for grid in prepared.detect_grids() {
                            if let Ok((_, value)) = grid.decode() {
                                let value = normalize(&value);
                                if valid(&value) {
                                    code.set(value);
                                    running.set(false);
                                    break;
                                } else {
                                    error.set(
                                        "This QR code does not contain a valid Airdroppe code."
                                            .into(),
                                    );
                                }
                            }
                        }
                    }
                    TimeoutFuture::new(250).await;
                }
                Ok::<(), JsValue>(())
            }
            .await;
            if let Some(media) = owned_stream {
                stop(&media);
            }
            if generation.try_get_value() != Some(current) {
                return;
            }
            if let Some(element) = video.get_untracked() {
                element.set_src_object(None);
            }
            if running.try_get_untracked().is_some() {
                running.set(false);
                if let Err(value) = result {
                    error.set(format!("Could not scan QR code: {value:?}. Allow camera access over HTTPS or localhost, or enter the code manually."));
                }
            }
        });
    };
    view! {
        <button type="button" disabled=move || disabled.get() || running.get() on:click=start>"Scan QR code"</button>
        <button type="button" hidden=move || !running.get() on:click=move |_| {
            running.set(false);
            generation.update_value(|value| *value += 1);
            if let Some(media) = stream.get_value() { stop(&media); }
        }>"Stop camera"</button>
        <video node_ref=video hidden=move || !running.get() autoplay muted playsinline aria-label="QR code camera preview"></video>
        <p role="alert">{move || error.get()}</p>
    }
}
