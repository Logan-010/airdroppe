use airdroppe_core::{Node, Share, ShareType};
use color_eyre::eyre::{ContextCompat, bail, ensure};
use futures_util::{FutureExt, StreamExt};
use iroh_blobs::{
    api::remote::GetProgressItem, format::collection::Collection, ticket::BlobTicket,
};
use leptos::prelude::*;
use wasm_bindgen::JsValue;

#[derive(Clone, Default)]
pub struct Progress {
    pub stage: String,
    pub bytes: u64,
    pub total: u64,
}

pub type TransferProgress = RwSignal<Progress>;

fn update(progress: TransferProgress, f: impl FnOnce(&mut Progress)) {
    let _ = progress.try_update(f);
}

#[component]
pub fn ProgressBar(progress: TransferProgress) -> impl IntoView {
    view! {
        <div class="transfer-progress" role="status">
            <p>{move || progress.get().stage}</p>
            <progress aria-label="Transfer progress" max=move || progress.get().total.max(1) value=move || progress.get().bytes>
                {move || format!("{} / {} bytes", progress.get().bytes, progress.get().total)}
            </progress>
            <p>{move || format!("{} / {} bytes", progress.get().bytes, progress.get().total)}</p>
        </div>
    }
}

pub fn js_error(value: JsValue) -> color_eyre::Report {
    color_eyre::eyre::eyre!(value.as_string().unwrap_or_else(|| format!("{value:?}")))
}

pub async fn send(
    node: &Node,
    code: &str,
    files: Vec<web_sys::File>,
    text: String,
    progress: TransferProgress,
) -> color_eyre::Result<()> {
    update(progress, |state| {
        *state = Progress {
            stage: "Looking up receiver…".into(),
            ..Default::default()
        }
    });
    let peer = node
        .discovery()
        .resolve(code, None)
        .await?
        .context("No receiver found for this code")?;
    let total = if files.is_empty() {
        text.len() as u64
    } else {
        files.iter().map(|file| file.size() as u64).sum()
    };
    update(progress, |state| {
        *state = Progress {
            stage: "Preparing share…".into(),
            bytes: 0,
            total,
        }
    });
    let mut tags = Vec::new();
    let mut collection = Collection::default();
    let mut imported = 0;
    let (ticket, kind, collection_tag) = if files.is_empty() {
        ensure!(!text.is_empty(), "Enter text or choose files");
        let tag = node.blobs().blobs().add_bytes(text).temp_tag().await?;
        let ticket = BlobTicket::new(node.id().into(), tag.hash(), tag.format());
        tags.push(tag);
        (ticket, ShareType::Text, None)
    } else {
        let count = files.len();
        let mut names = std::collections::HashSet::new();
        for file in files {
            ensure!(
                names.insert(file.name()),
                "Duplicate filename: {}",
                file.name()
            );
            let data = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
                .await
                .map_err(js_error)?;
            let bytes = js_sys::Uint8Array::new(&data).to_vec();
            let tag = node.blobs().blobs().add_bytes(bytes).temp_tag().await?;
            collection.push(file.name(), tag.hash());
            imported += file.size() as u64;
            tags.push(tag);
            update(progress, |state| state.bytes = imported);
        }
        let tag = collection.store(node.blobs().store()).await?;
        (
            BlobTicket::new(node.id().into(), tag.hash(), tag.format()),
            if count == 1 {
                ShareType::File
            } else {
                ShareType::Files
            },
            Some(tag),
        )
    };
    let root = ticket.hash();
    let is_text = kind == ShareType::Text;
    let mut events = node.upload_progress();
    update(progress, |state| {
        state.stage = "Waiting for receiver to accept…".into();
        state.bytes = 0;
    });
    let send = node
        .fileshare()
        .send_share_and_wait(peer, Share::new(ticket, kind))
        .fuse();
    futures_util::pin_mut!(send);
    loop {
        futures_util::select! {
            result = send => {
                ensure!(result?, "Receiver declined the share");
                break;
            },
            event = events.recv().fuse() => {
                if let Ok((id, hash, bytes)) = event
                    && id == peer && hash == root {
                    update(progress, |state| {
                        state.stage = "Sending…".into();
                        if !is_text { state.bytes = state.bytes.max(bytes).min(total); }
                    });
                }
            }
        }
    }
    update(progress, |state| {
        state.bytes = total;
        state.stage = "Receiver confirmed completion".into();
    });
    drop(collection_tag);
    drop(tags);
    Ok(())
}

pub async fn metadata(node: &Node, share: &Share) -> color_eyre::Result<Vec<(String, u64)>> {
    let ticket = share.ticket().context("Invalid share ticket")?;
    match share.share {
        ShareType::Text => Ok(vec![(
            "Text message".into(),
            node.fileshare().get_text_size(&ticket).await?,
        )]),
        ShareType::File => Ok(vec![node.fileshare().get_file_metadata(&ticket).await?]),
        ShareType::Files => node.fileshare().get_files_metadata(&ticket).await,
    }
}

#[derive(Clone)]
pub struct Download {
    pub name: String,
    pub url: String,
}

pub struct Received {
    pub text: Option<String>,
    pub files: Vec<Download>,
}

pub async fn receive(
    node: &Node,
    share: &Share,
    progress: TransferProgress,
) -> color_eyre::Result<Received> {
    let ticket = share.ticket().context("Invalid share ticket")?;
    let conn = node.blob_conn(&ticket).await?;
    let mut events = node
        .blobs()
        .remote()
        .fetch(conn, ticket.hash_and_format())
        .stream();
    let mut done = false;
    while let Some(event) = events.next().await {
        match event {
            GetProgressItem::Progress(bytes) => {
                update(progress, |state| state.bytes = bytes.min(state.total))
            }
            GetProgressItem::Done(_) => {
                done = true;
                break;
            }
            GetProgressItem::Error(error) => bail!(error),
        }
    }
    ensure!(done, "Download ended before completion");
    if share.share == ShareType::Text {
        let bytes = node.blobs().blobs().get_bytes(ticket.hash()).await?;
        return Ok(Received {
            text: Some(String::from_utf8(bytes.to_vec())?),
            files: vec![],
        });
    }
    let collection = Collection::load(ticket.hash(), node.blobs().store()).await?;
    ensure!(
        share.share != ShareType::File || collection.len() == 1,
        "Invalid single-file collection"
    );
    let mut files: Vec<Download> = Vec::new();
    let result = async {
        for (name, hash) in collection.iter() {
            let bytes = node.blobs().blobs().get_bytes(*hash).await?;
            let parts = js_sys::Array::new();
            parts.push(&js_sys::Uint8Array::from(bytes.as_ref()));
            let options = web_sys::BlobPropertyBag::new();
            options.set_type("application/octet-stream");
            let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
                .map_err(js_error)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_error)?;
            let name = name
                .rsplit(['/', '\\'])
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or("download")
                .to_owned();
            files.push(Download { name, url });
        }
        color_eyre::Result::<()>::Ok(())
    }
    .await;
    if let Err(error) = result {
        for file in &files {
            let _ = web_sys::Url::revoke_object_url(&file.url);
        }
        return Err(error);
    }
    Ok(Received { text: None, files })
}
