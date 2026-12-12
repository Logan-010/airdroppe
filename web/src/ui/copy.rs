use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[component]
pub fn CopyButton(text: String, label: &'static str) -> impl IntoView {
    let busy = RwSignal::new(false);
    let status = RwSignal::new("");
    let copy = move |_| {
        if busy.get_untracked() {
            return;
        }
        let clipboard = js_sys::Reflect::get(&window().navigator(), &"clipboard".into())
            .ok()
            .and_then(|value| value.dyn_into::<web_sys::Clipboard>().ok());
        let Some(clipboard) = clipboard else {
            status.set("Copy unavailable. Use HTTPS or copy manually.");
            return;
        };
        busy.set(true);
        status.set("");
        let write = clipboard.write_text(&text);
        leptos::task::spawn_local(async move {
            let result = JsFuture::from(write).await;
            let _ = status.try_set(if result.is_ok() {
                "Copied!"
            } else {
                "Copy failed. Allow clipboard access or copy manually."
            });
            let _ = busy.try_set(false);
        });
    };
    view! {
        <div class="copy-control">
            <button type="button" aria-label=format!("Copy {label}") disabled=move || busy.get() on:click=copy>"Copy"</button>
            <span role="status">{move || status.get()}</span>
        </div>
    }
}
