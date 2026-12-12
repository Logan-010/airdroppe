use super::{
    app::NodeState,
    code_input::{CodeInput, normalize, valid},
    scanner::Scanner,
    transfer::{self, Progress, ProgressBar},
};
use leptos::prelude::*;

#[component]
pub fn Send() -> impl IntoView {
    let node = expect_context::<NodeState>();
    let code = RwSignal::new(String::new());
    let text = RwSignal::new(String::new());
    let files = RwSignal::new_local(Vec::<web_sys::File>::new());
    let mode = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let progress = RwSignal::new(Progress::default());
    let disabled = Signal::derive(move || busy.get());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        if busy.get_untracked() {
            return;
        }
        let value = normalize(&code.get_untracked());
        if !valid(&value) {
            error.set("Enter a complete code using only dictionary words.".into());
            return;
        }
        let Some(node) = node.get_untracked() else {
            error.set("File sharing is still starting.".into());
            return;
        };
        let selected = if mode.get_untracked() {
            files.get_untracked()
        } else {
            Vec::new()
        };
        let message = if mode.get_untracked() {
            String::new()
        } else {
            text.get_untracked()
        };
        if selected.is_empty() && message.is_empty() {
            error.set("Choose files or enter some text.".into());
            return;
        }
        busy.set(true);
        error.set(String::new());
        leptos::task::spawn_local(async move {
            let result = transfer::send(&node, &value, selected, message, progress).await;
            if busy.try_get_untracked().is_some() {
                if let Err(value) = result {
                    error.set(format!("Could not send: {value}"));
                    progress.update(|state| state.stage = "Transfer failed".into());
                }
                busy.set(false);
            }
        });
    };
    view! {
        <h1>"Send"</h1>
        <p>"Enter or scan the code shown on the receiving device."</p>
        <form on:submit=submit>
            <CodeInput code=code disabled=disabled />
            <Scanner code=code disabled=disabled />
            <fieldset disabled=disabled>
                <legend>"What would you like to send?"</legend>
                <label><input type="radio" name="share-type" prop:checked=move || !mode.get() on:change=move |_| mode.set(false) />"Text"</label>
                <label><input type="radio" name="share-type" prop:checked=move || mode.get() on:change=move |_| mode.set(true) />"Files"</label>
                <div hidden=move || mode.get()>
                    <label for="message">"Text to send"</label>
                    <textarea id="message" prop:value=move || text.get() on:input=move |event| text.set(event_target_value(&event))></textarea>
                </div>
                <div hidden=move || !mode.get()>
                    <label for="files">"Choose one or more files"</label>
                    <input id="files" type="file" multiple on:change=move |event| {
                        let input = event_target::<web_sys::HtmlInputElement>(&event);
                        files.set(input.files().map(|list| (0..list.length()).filter_map(|index| list.get(index)).collect()).unwrap_or_default());
                    } />
                    <ul>{move || files.get().iter().map(|file| view! { <li>{format!("{} ({} bytes)", file.name(), file.size() as u64)}</li> }).collect_view()}</ul>
                </div>
            </fieldset>
            <button type="submit" disabled=move || busy.get() || node.get().is_none() || !valid(&code.get()) || if mode.get() { files.get().is_empty() } else { text.get().is_empty() }>"Send"</button>
        </form>
        <p role="alert">{move || error.get()}</p>
        <Show when=move || !progress.get().stage.is_empty()><ProgressBar progress=progress /></Show>
        <p>"Keep this tab open until the receiver confirms completion. Files are prepared in browser memory."</p>
    }
}
