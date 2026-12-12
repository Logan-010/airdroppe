use airdroppe_core::code::WORDS;
use leptos::prelude::*;

pub fn normalize(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .split(|c: char| c == '-' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn valid(value: &str) -> bool {
    !value.is_empty()
        && value
            .split('-')
            .all(|word| WORDS.binary_search(&word).is_ok())
}

fn editable(value: &str) -> bool {
    let parts = value.split('-').collect::<Vec<_>>();
    parts.iter().enumerate().all(|(index, word)| {
        if index + 1 == parts.len() {
            word.is_empty() || WORDS.iter().any(|entry| entry.starts_with(word))
        } else {
            WORDS.binary_search(word).is_ok()
        }
    })
}

#[component]
pub fn CodeInput(code: RwSignal<String>, disabled: Signal<bool>) -> impl IntoView {
    let message = RwSignal::new(String::new());
    let matches = move || {
        let value = code.get();
        let prefix = value.rsplit('-').next().unwrap_or_default();
        if prefix.is_empty() {
            return Vec::new();
        }
        WORDS
            .iter()
            .copied()
            .filter(|word| word.starts_with(prefix))
            .collect::<Vec<_>>()
    };
    view! {
        <label for="receiver-code">"Receiver code"</label>
        <input id="receiver-code" type="text" autocomplete="off" spellcheck="false"
            aria-describedby="code-help code-error" prop:value=move || code.get() disabled=disabled
            on:input=move |event| {
                let input = event_target::<web_sys::HtmlInputElement>(&event);
                let value = input.value().to_ascii_lowercase().replace(' ', "-");
                if editable(&value) {
                    code.set(value.clone());
                    input.set_value(&value);
                    message.set(String::new());
                } else {
                    input.set_value(&code.get_untracked());
                    message.set("Use words from the code dictionary, separated by hyphens.".into());
                }
            } />
        <p id="code-help">"Type a word prefix and select a match. Separate complete words with hyphens."</p>
        <p id="code-error" role="alert">{move || message.get()}</p>
        <ul aria-label="Matching code words">
            {move || matches().into_iter().map(|word| view! {
                <li><button type="button" disabled=disabled on:click=move |_| {
                    code.update(|value| {
                        let start = value.rfind('-').map_or(0, |index| index + 1);
                        value.truncate(start);
                        value.push_str(word);
                    });
                    message.set(String::new());
                }>{word}</button></li>
            }).collect_view()}
        </ul>
    }
}
