use airdroppe_core::{Node, NodeConfig};
use leptos::prelude::*;
use std::rc::Rc;

pub type NodeState = RwSignal<Option<Rc<Node>>, LocalStorage>;

#[derive(Clone, Copy)]
enum Screen {
    Home,
    Send,
    Receive,
}

#[component]
pub fn App() -> impl IntoView {
    let screen = RwSignal::new(Screen::Home);
    let node = RwSignal::new_local(None);
    let error = RwSignal::new(String::new());
    provide_context::<NodeState>(node);
    leptos::task::spawn_local(async move {
        match Node::new(NodeConfig::new("airdroppe-web".into())).await {
            Ok(value) => node.set(Some(Rc::new(value))),
            Err(value) => error.set(format!("Could not start Airdroppe: {value}")),
        }
    });
    view! {
        <div class="app-card">
            <header>
                <a href="/" on:click=move |event| {
                    event.prevent_default();
                    screen.set(Screen::Home);
                }>"Airdroppe"</a>
                <p class="connection-status" role="status">{move || if !error.get().is_empty() { error.get() } else if node.get().is_none() { "Starting file sharing…".into() } else { "Ready to share".into() }}</p>
            </header>
            <main>
                {move || match screen.get() {
                    Screen::Home => view! { <Home screen=screen /> }.into_any(),
                    Screen::Send => view! { <super::send::Send /> }.into_any(),
                    Screen::Receive => view! { <super::recv::Recv /> }.into_any(),
                }}
            </main>
        </div>
    }
}

#[component]
fn Home(screen: RwSignal<Screen>) -> impl IntoView {
    view! {
        <h1>"Share files and text"</h1>
        <p>"Choose Send on this device and Receive on the other device."</p>
        <div class="home-actions">
            <button on:click=move |_| screen.set(Screen::Send)>"Send"</button>
            <button on:click=move |_| screen.set(Screen::Receive)>"Receive"</button>
        </div>
    }
}
