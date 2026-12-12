use super::{
    app::NodeState,
    copy::CopyButton,
    transfer::{self, Download, Progress, ProgressBar},
};
use airdroppe_core::{Share, code};
use futures_util::{
    StreamExt,
    future::{AbortHandle, Abortable},
};
use leptos::prelude::*;
use qrcode::{QrCode, render::svg};

#[derive(Clone)]
struct Request {
    id: usize,
    share: Share,
    files: Vec<(String, u64)>,
}

#[component]
pub fn Recv() -> impl IntoView {
    let node = expect_context::<NodeState>();
    let code = StoredValue::new(code::generate(4));
    let qr = QrCode::new(code.get_value()).map(|value| value.render::<svg::Color>().build());
    let status = RwSignal::new("Preparing receiver…".to_owned());
    let error = RwSignal::new(String::new());
    let pending = RwSignal::new(Vec::<Request>::new());
    let downloads = RwSignal::new(Vec::<Download>::new());
    let messages = RwSignal::new(Vec::<String>::new());
    let busy = RwSignal::new(false);
    let progress = RwSignal::new(Progress::default());
    let started = StoredValue::new(false);
    let abort = StoredValue::new(None::<AbortHandle>);
    let inspecting = StoredValue::new(None::<Share>);
    Effect::new(move |_| {
        let Some(node) = node.get() else {
            return;
        };
        if started.get_value() {
            return;
        }
        started.set_value(true);
        let (handle, registration) = AbortHandle::new_pair();
        abort.set_value(Some(handle));
        let code = code.get_value();
        leptos::task::spawn_local(async move {
            let _ = Abortable::new(
                async move {
                    let requests = node.fileshare().requests();
                    futures_util::pin_mut!(requests);
                    if let Err(value) = node.discovery().publish(&code, node.id(), None).await {
                        error.set(format!(
                            "Could not publish receiver code: {value}. Reopen Receive to retry."
                        ));
                        status.set("Receiver unavailable".into());
                        return;
                    }
                    status.set("Waiting for shares…".into());
                    let mut id = 0;
                    while let Some(request) = requests.next().await {
                        match request {
                            Ok(share) => {
                                inspecting.set_value(Some(share.clone()));
                                match transfer::metadata(&node, &share).await {
                                    Ok(files) => {
                                        id += 1;
                                        pending.update(|items| {
                                            items.push(Request { id, share, files })
                                        });
                                    }
                                    Err(value) => {
                                        let _ = node.fileshare().reject(&share).await;
                                        error.set(format!(
                                            "Could not inspect incoming share: {value}"
                                        ));
                                    }
                                }
                                inspecting.set_value(None);
                            }
                            Err(value) => error.set(format!("Missed an incoming request: {value}")),
                        }
                    }
                },
                registration,
            )
            .await;
        });
    });
    on_cleanup(move || {
        if let Some(handle) = abort.get_value() {
            handle.abort();
        }
        for file in downloads.get_untracked() {
            let _ = web_sys::Url::revoke_object_url(&file.url);
        }
        if let Some(node) = node.get_untracked() {
            let code = code.get_value();
            let requests = pending.get_untracked();
            let inspecting = inspecting.get_value();
            leptos::task::spawn_local(async move {
                if let Some(share) = inspecting {
                    let _ = node.fileshare().reject(&share).await;
                }
                for request in requests {
                    let _ = node.fileshare().reject(&request.share).await;
                }
                let _ = node.discovery().delete(&code, None).await;
            });
        }
    });
    view! {
        <h1>"Receive"</h1>
        <p>"Enter this code on the sending device, or scan the QR code."</p>
        <div class="receiver-code">
            <strong>{code.get_value()}</strong>
            <CopyButton text=code.get_value() label="receiver code" />
        </div>
        {match qr {
            Ok(svg) => view! { <div class="qr-code" role="img" aria-label=format!("Receiver code: {}", code.get_value()) inner_html=svg></div> }.into_any(),
            Err(value) => view! { <p role="alert">{format!("Could not generate QR code: {value}")}</p> }.into_any(),
        }}
        <p role="status">{move || status.get()}</p>
        <p role="alert">{move || error.get()}</p>
        <h2>"Incoming shares"</h2>
        <For each=move || pending.get() key=|request| request.id children=move |request| {
            let accept = request.clone();
            let reject = request.clone();
            view! {
                <section>
                    <h3>{format!("{:?} share", request.share.share)}</h3>
                    <ul>{request.files.iter().map(|(name, size)| view! { <li>{format!("{name} ({size} bytes)")}</li> }).collect_view()}</ul>
                    <button disabled=move || busy.get() on:click=move |_| {
                        let Some(node) = node.get_untracked() else { return; };
                        let request = accept.clone();
                        busy.set(true);
                        error.set(String::new());
                        progress.set(Progress { stage: "Receiving…".into(), bytes: 0, total: request.files.iter().map(|(_, size)| size).sum() });
                        leptos::task::spawn_local(async move {
                            let result = async {
                                node.fileshare().accept(&request.share).await?;
                                transfer::receive(&node, &request.share, progress).await
                            }.await;
                            let active = busy.try_get_untracked().is_some();
                            node.fileshare().complete(&request.share, result.is_ok() && active).await;
                            if !active || busy.try_get_untracked().is_none() {
                                if let Ok(received) = result { for file in received.files { let _ = web_sys::Url::revoke_object_url(&file.url); } }
                                return;
                            }
                            match result {
                                Ok(received) => {
                                    if let Some(text) = received.text { messages.update(|items| items.push(text)); }
                                    downloads.update(|items| items.extend(received.files));
                                    progress.update(|state| { state.bytes = state.total; state.stage = "Received — files are ready to save".into(); });
                                }
                                Err(value) => {
                                    error.set(format!("Could not receive share: {value}"));
                                    progress.update(|state| state.stage = "Transfer failed".into());
                                }
                            }
                            pending.update(|items| items.retain(|item| item.id != request.id));
                            busy.set(false);
                        });
                    }>"Accept"</button>
                    <button disabled=move || busy.get() on:click=move |_| {
                        let Some(node) = node.get_untracked() else { return; };
                        let request = reject.clone();
                        busy.set(true);
                        leptos::task::spawn_local(async move {
                            let result = node.fileshare().reject(&request.share).await;
                            if busy.try_get_untracked().is_some() {
                                if let Err(value) = result { error.set(format!("Could not reject share: {value}")); }
                                pending.update(|items| items.retain(|item| item.id != request.id));
                                busy.set(false);
                            }
                        });
                    }>"Reject"</button>
                </section>
            }
        } />
        <Show when=move || !progress.get().stage.is_empty()><ProgressBar progress=progress /></Show>
        <h2>"Received text"</h2>
        {move || messages.get().into_iter().map(|text| view! {
            <div class="received-message">
                <pre>{text.clone()}</pre>
                <CopyButton text=text label="received text" />
            </div>
        }).collect_view()}
        <h2>"Received files"</h2>
        <ul>{move || downloads.get().into_iter().map(|file| view! { <li><a href=file.url.clone() download=file.name.clone()>{format!("Save {}", file.name)}</a></li> }).collect_view()}</ul>
        <p>"Keep this page open to receive shares. Received files stay in browser memory until you leave; save them using the links above."</p>
    }
}
