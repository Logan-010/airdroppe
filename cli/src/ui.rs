use crate::{recv, send};
use airdroppe_core::{Node, ShareType};
use color_eyre::eyre::{ContextCompat, bail, ensure};
use crossterm::{
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
};
use futures_util::StreamExt;
use ratatui::{
    DefaultTerminal,
    layout::{Constraint, Layout},
    widgets::{Block, Paragraph, Wrap},
};
use std::{
    future::Future,
    io::{self, IsTerminal},
    path::PathBuf,
};
use tokio::sync::mpsc;

struct Ui {
    term: DefaultTerminal,
    events: EventStream,
}

impl Drop for Ui {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
        ratatui::restore();
    }
}

impl Ui {
    fn draw(&mut self, title: &str, text: &str, help: &str, scroll: u16) -> io::Result<()> {
        self.term.draw(|f| {
            let [body, footer] =
                Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).areas(f.area());
            f.render_widget(
                Paragraph::new(text)
                    .block(Block::bordered().title(format!(" airdroppe / {title} ")))
                    .wrap(Wrap { trim: false })
                    .scroll((scroll, 0)),
                body,
            );
            f.render_widget(Paragraph::new(help), footer);
        })?;
        Ok(())
    }

    async fn event(&mut self) -> color_eyre::Result<Event> {
        loop {
            let event = self
                .events
                .next()
                .await
                .context("Terminal input closed")??;
            if let Event::Key(key) = event {
                if key.kind == KeyEventKind::Release {
                    continue;
                }
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    bail!("Cancelled");
                }
            }
            return Ok(event);
        }
    }

    async fn input(
        &mut self,
        title: &str,
        mut value: String,
        multiline: bool,
    ) -> color_eyre::Result<Option<String>> {
        loop {
            let help = if multiline {
                "Type or paste text · Enter: new line · Ctrl+S: continue · Esc: back"
            } else {
                "Type or paste · Enter: continue · Esc: back"
            };
            let height = self.term.size()?.height.saturating_sub(5).max(1);
            let scroll = value.lines().count().saturating_sub(usize::from(height)) as u16;
            self.draw(title, &format!("{value}▏"), help, scroll)?;
            match self.event().await? {
                Event::Key(key) => match key.code {
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Enter if !multiline => return Ok(Some(value)),
                    KeyCode::Char('s')
                        if multiline && key.modifiers.contains(KeyModifiers::CONTROL) =>
                    {
                        return Ok(Some(value));
                    }
                    KeyCode::Enter => value.push('\n'),
                    KeyCode::Backspace => {
                        value.pop();
                    }
                    KeyCode::Char(c)
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        value.push(c)
                    }
                    _ => {}
                },
                Event::Paste(text) => {
                    if multiline {
                        value.push_str(&text.replace("\r\n", "\n").replace('\r', "\n"));
                    } else {
                        value.extend(text.chars().filter(|c| !c.is_control()));
                    }
                }
                _ => {}
            }
        }
    }

    async fn message(
        &mut self,
        title: &str,
        text: &str,
        confirm: bool,
    ) -> color_eyre::Result<bool> {
        let mut scroll: u16 = 0;
        loop {
            self.draw(
                title,
                text,
                if confirm {
                    "Y: accept · N / Esc: reject · ↑/↓: scroll"
                } else {
                    "Enter / Esc: back · ↑/↓: scroll"
                },
                scroll,
            )?;
            if let Event::Key(key) = self.event().await? {
                match key.code {
                    KeyCode::Char('y' | 'Y') if confirm => return Ok(true),
                    KeyCode::Char('n' | 'N') if confirm => return Ok(false),
                    KeyCode::Esc => return Ok(false),
                    KeyCode::Enter if !confirm => return Ok(true),
                    KeyCode::Up => scroll = scroll.saturating_sub(1),
                    KeyCode::Down => scroll = scroll.saturating_add(1),
                    _ => {}
                }
            }
        }
    }

    async fn wait<T>(
        &mut self,
        title: &str,
        future: impl Future<Output = color_eyre::Result<T>>,
        mut progress: Option<mpsc::Receiver<(String, u64)>>,
    ) -> color_eyre::Result<T> {
        tokio::pin!(future);
        let mut status = String::from("Working…");
        loop {
            self.draw(title, &status, "Esc: cancel", 0)?;
            tokio::select! {
                result = &mut future => return result,
                event = self.event() => {
                    if let Event::Key(key) = event? && key.code == KeyCode::Esc {
                        bail!("Cancelled");
                    }
                }
                update = async { progress.as_mut().unwrap().recv().await }, if progress.is_some() => {
                    match update {
                        Some((phase, bytes)) => status = format!("{phase}: {bytes} bytes"),
                        None => progress = None,
                    }
                }
            }
        }
    }

    async fn send(&mut self, node: &Node, text: bool) -> color_eyre::Result<()> {
        let Some(code) = self.input("Receiver code", String::new(), false).await? else {
            return Ok(());
        };
        ensure!(!code.trim().is_empty(), "Enter a receiver code");
        let Some(value) = self
            .input(
                if text {
                    "Text"
                } else {
                    "File or directory path"
                },
                String::new(),
                text,
            )
            .await?
        else {
            return Ok(());
        };
        ensure!(!value.is_empty(), "Enter text or a path to send");
        let id = self
            .wait(
                "Finding receiver",
                async {
                    node.discovery()
                        .resolve(code.trim(), None)
                        .await?
                        .context("No providers for code")
                },
                None,
            )
            .await?;
        if text {
            self.wait(
                "Sending text / waiting for receiver",
                send::send_text(node, value, id),
                None,
            )
            .await?;
        } else {
            let path = PathBuf::from(value);
            let (tx, rx) = mpsc::channel(32);
            let (import_tx, import_rx) = mpsc::channel(32);
            let (upload_tx, upload_rx) = mpsc::channel(32);
            self.wait(
                "Sending files / waiting for receiver",
                async {
                    let (result, (), ()) = tokio::join!(
                        send::send_path(node, &path, id, Some(import_tx), Some(upload_tx)),
                        progress(import_rx, tx.clone(), "Import"),
                        progress(upload_rx, tx, "Upload"),
                    );
                    result
                },
                Some(rx),
            )
            .await?;
        }
        self.message("Sent", "Receiver confirmed completion.", false)
            .await?;
        Ok(())
    }

    async fn receive(&mut self, node: &Node) -> color_eyre::Result<()> {
        let Some(base) = self
            .input("Save files to", String::from("."), false)
            .await?
        else {
            return Ok(());
        };
        ensure!(!base.is_empty(), "Enter a destination directory");
        let base = PathBuf::from(base);
        let requests = node.fileshare().requests();
        tokio::pin!(requests);
        let code = airdroppe_core::code::generate(3);
        self.wait(
            "Publishing receive code",
            node.discovery().publish(&code, node.id(), None),
            None,
        )
        .await?;
        loop {
            let request = self
                .wait(
                    &format!("Receive / code: {code}"),
                    async {
                        requests
                            .next()
                            .await
                            .context("Request stream closed")?
                            .map_err(Into::into)
                    },
                    None,
                )
                .await?;
            let metadata = self
                .wait(
                    "Reading incoming share",
                    async {
                        let ticket = request.ticket().context("Invalid ticket")?;
                        let description = match request.share {
                            ShareType::Text => format!(
                                "Text ({} bytes)",
                                node.fileshare().get_text_size(&ticket).await?
                            ),
                            ShareType::File => {
                                let (name, size) =
                                    node.fileshare().get_file_metadata(&ticket).await?;
                                format!("{name} ({size} bytes)")
                            }
                            ShareType::Files => node
                                .fileshare()
                                .get_files_metadata(&ticket)
                                .await?
                                .iter()
                                .map(|(name, size)| format!("{name} ({size} bytes)"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        };
                        Ok(format!(
                            "{description}\n\nSave files to: {}",
                            base.display()
                        ))
                    },
                    None,
                )
                .await;
            let decision = match metadata {
                Ok(description) => self.message("Incoming share", &description, true).await,
                Err(e) => {
                    node.fileshare().reject(&request).await?;
                    return Err(e);
                }
            };
            if !matches!(decision, Ok(true)) {
                node.fileshare().reject(&request).await?;
                decision?;
                continue;
            }
            node.fileshare().accept(&request).await?;
            let (tx, rx) = mpsc::channel(32);
            let (download_tx, download_rx) = mpsc::channel(32);
            let (export_tx, export_rx) = mpsc::channel(32);
            let result = self
                .wait(
                    "Receiving",
                    async {
                        let receive = async {
                            match request.share {
                                ShareType::Text => recv::recv_text(node, request.clone()).await,
                                ShareType::File => {
                                    recv::recv_file(
                                        node,
                                        &base,
                                        request.clone(),
                                        Some(download_tx),
                                        Some(export_tx),
                                    )
                                    .await?;
                                    Ok(format!("Saved file in {}", base.display()))
                                }
                                ShareType::Files => {
                                    recv::recv_files(
                                        node,
                                        &base,
                                        request.clone(),
                                        Some(download_tx),
                                        Some(export_tx),
                                    )
                                    .await?;
                                    Ok(format!("Saved files in {}", base.display()))
                                }
                            }
                        };
                        let (result, (), ()) = tokio::join!(
                            receive,
                            progress(download_rx, tx.clone(), "Download"),
                            progress(export_rx, tx, "Export"),
                        );
                        result
                    },
                    Some(rx),
                )
                .await;
            node.fileshare().complete(&request, result.is_ok()).await;
            self.message("Received", &result?, false).await?;
        }
    }
}

async fn progress(mut rx: mpsc::Receiver<u64>, tx: mpsc::Sender<(String, u64)>, phase: &str) {
    while let Some(bytes) = rx.recv().await {
        if tx.send((phase.to_owned(), bytes)).await.is_err() {
            break;
        }
    }
}

pub async fn run(node: &Node) -> color_eyre::Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "TUI requires a terminal; use the send or recv subcommand instead"
    );
    let mut ui = Ui {
        term: ratatui::init(),
        events: EventStream::new(),
    };
    execute!(io::stdout(), EnableBracketedPaste)?;
    loop {
        ui.draw(
            "Home",
            "1  Send text\n2  Send file or directory\n3  Receive\n\nQ  Quit",
            "Choose 1–3 · Q / Esc: quit",
            0,
        )?;
        let result = match ui.event().await? {
            Event::Key(key) => match key.code {
                KeyCode::Char('1') => ui.send(node, true).await,
                KeyCode::Char('2') => ui.send(node, false).await,
                KeyCode::Char('3') => ui.receive(node).await,
                KeyCode::Char('q' | 'Q') | KeyCode::Esc => break,
                _ => continue,
            },
            _ => continue,
        };
        if let Err(e) = result {
            ui.message("Transfer stopped", &format!("{e:#}"), false)
                .await?;
        }
    }
    Ok(())
}
