use airdroppe_core::{Node, NodeConfig};
use leptos::prelude::*;
use leptos_router::{
    components::{A, Route, Router, Routes},
    path,
};
use std::rc::Rc;

pub type NodeState = RwSignal<Option<Rc<Node>>, LocalStorage>;

#[component]
pub fn App() -> impl IntoView {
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
        <Router>
            <div class="app-card">
            <header>
                <A href="/">"Airdroppe"</A>
                <p class="connection-status" role="status">{move || if !error.get().is_empty() { error.get() } else if node.get().is_none() { "Starting file sharing…".into() } else { "Ready to share".into() }}</p>
            </header>
            <main>
                <Routes fallback=|| view! { <h1>"Page not found"</h1><A href="/">"Go home"</A> }>
                    <Route path=path!("/") view=Home />
                    <Route path=path!("/send") view=super::send::Send />
                    <Route path=path!("/recv") view=super::recv::Recv />
                </Routes>
            </main>
            </div>
        </Router>
    }
}

#[component]
fn Home() -> impl IntoView {
    let navigate = leptos_router::hooks::use_navigate();
    let send = navigate.clone();
    view! {
        <h1>"Share files and text"</h1>
        <p>"Choose Send on this device and Receive on the other device."</p>
        <div class="home-actions">
            <button on:click=move |_| send("/send", Default::default())>"Send"</button>
            <button on:click=move |_| navigate("/recv", Default::default())>"Receive"</button>
        </div>
    }
}
