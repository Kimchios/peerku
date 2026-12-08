//! The chat UI, as DESIGN.md specifies it: top bar, chat list, conversation, input, footer.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use chrono::{Local, TimeZone};
use crossterm::event::{
    Event as TermEvent, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use futures::StreamExt;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout, Margin, Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthChar;

use crate::{
    core::{Client, Event, Trust, UNREACHABLE},
    store::{ChatMessage, Conv, Delivery},
    theme,
};

const NOTICE_FOR: Duration = Duration::from_secs(8);
const HINTS: &str =
    " Tab next chat, /dm <user> new chat, /verify <user> safety number, /help more, Ctrl-C quit";

enum Internal {
    Connected(Result<String, String>),
    DmOpened(Result<String, String>),
    SafetyNumber(Result<(String, String), String>),
    SendFailed(String),
}

struct App {
    client: Client,
    convs: Vec<Conv>,
    selected: usize,
    messages: Vec<ChatMessage>,
    unread: HashMap<String, usize>,
    input: String,
    scroll: usize,
    node: Option<String>,
    connecting: bool,
    retry_at: Option<Instant>,
    attempts: u32,
    notice: Option<(String, Instant, bool)>,
    /// The safety number view: conversation id and its number.
    verifying: Option<(String, String)>,
    quit: bool,
}

/// A notice is one sentence: capital first letter, full stop at the end.
fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().chain(chars).collect();
    if !out.ends_with(['.', '?', '!']) {
        out.push('.');
    }
    out
}

impl App {
    fn new(client: Client) -> Self {
        let mut app = Self {
            client,
            convs: Vec::new(),
            selected: 0,
            messages: Vec::new(),
            unread: HashMap::new(),
            input: String::new(),
            scroll: 0,
            node: None,
            connecting: false,
            retry_at: None,
            attempts: 0,
            notice: None,
            verifying: None,
            quit: false,
        };
        app.reload();
        app
    }

    fn need_username(&self) -> bool {
        self.client.username().is_none()
    }

    fn selected_conv(&self) -> Option<&Conv> {
        self.convs.get(self.selected)
    }

    /// Re-reads conversations and the open conversation's history from the store.
    fn reload(&mut self) {
        let keep = self.selected_conv().map(|c| c.id.clone());
        self.convs = self.client.conversations();
        if let Some(i) = keep.and_then(|id| self.convs.iter().position(|c| c.id == id)) {
            self.selected = i;
        }
        self.selected = self.selected.min(self.convs.len().saturating_sub(1));
        self.messages = self
            .selected_conv()
            .map(|c| self.client.history(&c.id))
            .unwrap_or_default();
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.scroll = 0;
        self.verifying = None;
        if let Some(id) = self.selected_conv().map(|c| c.id.clone()) {
            self.unread.remove(&id);
        }
        self.reload();
    }

    fn select_id(&mut self, id: &str) {
        self.reload();
        if let Some(i) = self.convs.iter().position(|c| c.id == id) {
            self.select(i);
        }
    }

    fn notify(&mut self, text: &str, is_error: bool) {
        self.notice = Some((sentence(text), Instant::now(), is_error));
    }
}

pub async fn run(client: Client, mut events: mpsc::UnboundedReceiver<Event>) -> anyhow::Result<()> {
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal, client, &mut events).await;
    ratatui::restore();
    result
}

fn start_connect(app: &mut App, tx: &mpsc::UnboundedSender<Internal>, register_as: Option<String>) {
    if app.connecting {
        return;
    }
    app.connecting = true;
    app.retry_at = None;
    let (client, tx) = (app.client.clone(), tx.clone());
    tokio::spawn(async move {
        let result = client
            .connect(register_as.as_deref())
            .await
            .map_err(|e| crate::core::user_error(&e));
        let _ = tx.send(Internal::Connected(result));
    });
}

async fn event_loop(
    terminal: &mut DefaultTerminal,
    client: Client,
    events: &mut mpsc::UnboundedReceiver<Event>,
) -> anyhow::Result<()> {
    let (tx, mut internal) = mpsc::unbounded_channel();
    let mut app = App::new(client);
    let mut keys = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));

    if !app.need_username() {
        start_connect(&mut app, &tx, None);
    }

    while !app.quit {
        terminal.draw(|f| draw(f, &app))?;
        tokio::select! {
            Some(Ok(TermEvent::Key(key))) = keys.next() => on_key(&mut app, key, &tx),
            Some(event) = events.recv() => on_event(&mut app, event),
            Some(msg) = internal.recv() => on_internal(&mut app, msg),
            _ = tick.tick() => {
                if app.retry_at.is_some_and(|t| Instant::now() >= t) {
                    start_connect(&mut app, &tx, None);
                }
            }
        }
    }
    Ok(())
}

fn on_internal(app: &mut App, msg: Internal) {
    match msg {
        Internal::Connected(Ok(node)) => {
            app.connecting = false;
            app.attempts = 0;
            app.node = Some(node);
            app.reload();
        }
        Internal::Connected(Err(e)) => {
            app.connecting = false;
            app.node = None;
            if app.need_username() {
                app.notify(&e, true); // registration problem: stay on the username prompt
            } else {
                app.attempts += 1;
                let wait = Duration::from_secs((1u64 << app.attempts.min(4)).min(15));
                app.retry_at = Some(Instant::now() + wait);
                let text = if e == UNREACHABLE {
                    format!("Can't reach the server. Retrying in {}s.", wait.as_secs())
                } else {
                    format!("Couldn't log in: {e}. Retrying in {}s.", wait.as_secs())
                };
                app.notify(&text, true);
            }
        }
        Internal::DmOpened(Ok(id)) => app.select_id(&id),
        Internal::DmOpened(Err(e)) => app.notify(&e, true),
        Internal::SafetyNumber(Ok((id, number))) => {
            app.select_id(&id);
            app.verifying = Some((id, number));
        }
        Internal::SafetyNumber(Err(e)) => app.notify(&e, true),
        Internal::SendFailed(e) => {
            let text = if e == UNREACHABLE {
                "Not sent: can't reach the server. It will reconnect on its own; send it again then.".to_owned()
            } else {
                format!("Not sent: {e}")
            };
            app.notify(&text, true);
        }
    }
}

fn on_event(app: &mut App, event: Event) {
    match event {
        Event::Message { conv_id, msg_id } => {
            let open = app.selected_conv().is_some_and(|c| c.id == conv_id);
            if !open {
                let incoming = app
                    .client
                    .history(&conv_id)
                    .iter()
                    .any(|m| m.id == msg_id && !m.from_me);
                if incoming {
                    *app.unread.entry(conv_id).or_default() += 1;
                }
            }
            app.reload();
        }
        Event::Conversations => app.reload(),
        Event::Disconnected => {
            app.node = None;
            app.attempts = 0;
            app.retry_at = Some(Instant::now() + Duration::from_secs(1));
            app.notify("Disconnected from the server, reconnecting.", true);
        }
        Event::Connected => {}
        Event::Status(s) => app.notify(&s, false),
        Event::Error(e) => app.notify(&e, true),
    }
}

fn on_key(app: &mut App, key: KeyEvent, tx: &mpsc::UnboundedSender<Internal>) {
    if key.kind != KeyEventKind::Press {
        return;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('c' | 'q') if ctrl => app.quit = true,
        KeyCode::Char('u') if ctrl => app.input.clear(),
        KeyCode::Char('n') if ctrl => next(app, 1),
        KeyCode::Char('p') if ctrl => next(app, -1),
        KeyCode::Tab => next(app, 1),
        KeyCode::BackTab => next(app, -1),
        KeyCode::PageUp => app.scroll = app.scroll.saturating_add(8),
        KeyCode::PageDown => app.scroll = app.scroll.saturating_sub(8),
        KeyCode::Esc => {
            app.input.clear();
            app.verifying = None;
        }
        KeyCode::Backspace => {
            app.input.pop();
        }
        KeyCode::Char(c) if !ctrl => app.input.push(c),
        KeyCode::Enter => submit(app, tx),
        _ => {}
    }
}

fn next(app: &mut App, step: isize) {
    if app.convs.is_empty() {
        return;
    }
    let len = app.convs.len() as isize;
    app.select((app.selected as isize + step).rem_euclid(len) as usize);
}

fn open_dm_then(app: &App, tx: &mpsc::UnboundedSender<Internal>, user: &str, verify: bool) {
    let (client, tx, user) = (
        app.client.clone(),
        tx.clone(),
        user.trim_start_matches('@').to_lowercase(),
    );
    tokio::spawn(async move {
        let opened = client
            .open_dm(&user)
            .await
            .map_err(|e| crate::core::user_error(&e));
        if !verify {
            let _ = tx.send(Internal::DmOpened(opened));
            return;
        }
        let result = match opened {
            Ok(id) => client
                .safety_number(&id)
                .await
                .map(|n| (id, n))
                .map_err(|e| crate::core::user_error(&e)),
            Err(e) => Err(e),
        };
        let _ = tx.send(Internal::SafetyNumber(result));
    });
}

fn submit(app: &mut App, tx: &mpsc::UnboundedSender<Internal>) {
    let line = app.input.trim().to_owned();
    if line.is_empty() {
        return;
    }
    app.input.clear();

    if app.need_username() {
        start_connect(app, tx, Some(line.to_lowercase()));
        return;
    }
    if let Some(command) = line.strip_prefix('/') {
        let mut parts = command.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("quit" | "q" | "exit"), _) => app.quit = true,
            (Some("dm"), Some(user)) => open_dm_then(app, tx, user, false),
            (Some("dm"), None) => app.notify("Type /dm <username> to start a chat.", true),
            (Some("verify"), Some(user)) => open_dm_then(app, tx, user, true),
            (Some("verify"), None) => app.notify("Type /verify <username> to see your safety number with them.", true),
            (Some("verified"), _) => match app.verifying.clone() {
                Some((id, number)) => match app.client.mark_verified(&id, &number) {
                    Ok(()) => {
                        let name = app.selected_conv().map(|c| c.peer_username.clone()).unwrap_or_default();
                        app.notify(&format!("Marked @{name} as verified."), false);
                    }
                    Err(e) => app.notify(&crate::core::user_error(&e), true),
                },
                None => app.notify("Open the safety number with /verify <username> first.", true),
            },
            (Some("help" | "?"), _) => app.notify(
                "/dm <user> opens a chat, /verify <user> shows the safety number, /verified marks it matched, PgUp and PgDn scroll, /quit leaves",
                false,
            ),
            _ => app.notify("Unknown command, type /help for the list.", true),
        }
        return;
    }
    let Some(conv) = app.selected_conv().map(|c| c.id.clone()) else {
        app.notify("No chat open. Type /dm <username> to start one.", true);
        return;
    };
    app.scroll = 0;
    app.verifying = None;
    let (client, tx) = (app.client.clone(), tx.clone());
    tokio::spawn(async move {
        if let Err(e) = client.send_text(&conv, &line).await {
            let _ = tx.send(Internal::SendFailed(crate::core::user_error(&e)));
        }
    });
}

// ---- drawing ------------------------------------------------------------------------

fn muted() -> Style {
    Style::new().fg(theme::MUTED)
}

fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    if app.need_username() {
        return draw_register(f, app, area);
    }
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(area);
    draw_top(f, app, rows[0]);
    let cols = Layout::horizontal([Constraint::Length(26), Constraint::Min(20)]).split(rows[1]);
    draw_sidebar(f, app, cols[0]);
    let body = cols[1].inner(Margin {
        horizontal: 1,
        vertical: 0,
    });
    match &app.verifying {
        Some((_, number)) => draw_verify(f, app, body, number),
        None => draw_messages(f, app, body),
    }
    draw_input(f, app, rows[2]);
    draw_footer(f, app, rows[3]);
}

fn badge() -> Span<'static> {
    Span::styled(
        " peerku ",
        Style::new()
            .bg(theme::ACCENT_FILL)
            .fg(theme::ON_ACCENT)
            .add_modifier(Modifier::BOLD),
    )
}

fn draw_top(f: &mut Frame, app: &App, area: Rect) {
    let me = app.client.username().unwrap_or_default();
    let (dot, colour, state) = match (&app.node, app.connecting) {
        (Some(node), _) => ("●", theme::SUCCESS, format!("connected to {node}")),
        (None, true) => ("○", theme::MUTED, "connecting".to_owned()),
        (None, false) => ("○", theme::MUTED, "offline".to_owned()),
    };
    let line = Line::from(vec![
        badge(),
        Span::raw(format!("  @{me}  ")),
        Span::styled(dot, Style::new().fg(colour)),
        Span::styled(format!(" {state}"), muted()),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

fn trust_mark(trust: Trust) -> Option<Span<'static>> {
    match trust {
        Trust::Verified => Some(Span::styled(" ✓", Style::new().fg(theme::SUCCESS))),
        Trust::Changed => Some(Span::styled(
            " !",
            Style::new().fg(theme::WARNING).add_modifier(Modifier::BOLD),
        )),
        Trust::Unverified => None,
    }
}

fn draw_sidebar(f: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = app
        .convs
        .iter()
        .map(|c| {
            let mut spans = vec![Span::raw(format!("@{}", c.peer_username))];
            if let Some(n) = app.unread.get(&c.id).filter(|n| **n > 0) {
                spans.push(Span::styled(
                    format!(" ({n})"),
                    Style::new()
                        .fg(theme::ACCENT_INK)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            spans.extend(trust_mark(app.client.trust(&c.peer_user_id)));
            ListItem::new(Line::from(spans))
        })
        .collect();
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::new().fg(theme::RULE))
        .title(Span::styled(" chats ", muted()));
    let list = List::new(items)
        .block(block)
        .highlight_style(
            Style::new()
                .fg(theme::ON_ACCENT)
                .bg(theme::ACCENT_FILL)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol(" ");
    let mut state =
        ListState::default().with_selected((!app.convs.is_empty()).then_some(app.selected));
    f.render_stateful_widget(list, area, &mut state);
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for ch in raw.chars() {
            let w = ch.width().unwrap_or(0);
            if used + w > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(ch);
            used += w;
        }
        lines.push(line);
    }
    lines
}

fn draw_messages(f: &mut Frame, app: &App, area: Rect) {
    let Some(conv) = app.selected_conv() else {
        let hint = Line::from(vec![
            Span::raw("No chats yet. Type "),
            Span::styled("/dm <username>", Style::new().fg(theme::ACCENT_INK)),
            Span::raw(" to start one."),
        ]);
        return f.render_widget(Paragraph::new(vec![Line::from(""), hint]), area);
    };

    const PREFIX: usize = 6; // "12:34 "
    let width = area.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut last_day = String::new();
    for m in &app.messages {
        let when = Local.timestamp_millis_opt(m.ts).single();
        let day = when
            .map(|t| t.format("%a %d %b").to_string())
            .unwrap_or_default();
        if day != last_day {
            lines.push(Line::from(Span::styled(format!("── {day} ──"), muted())));
            last_day = day;
        }
        let stamp = when
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default();
        if m.system {
            for (i, part) in wrap(&m.text, width.saturating_sub(PREFIX).max(8))
                .into_iter()
                .enumerate()
            {
                let lead = if i == 0 {
                    format!("{stamp} ")
                } else {
                    " ".repeat(PREFIX)
                };
                lines.push(Line::from(vec![
                    Span::styled(lead, muted()),
                    Span::styled(part, Style::new().fg(theme::WARNING)),
                ]));
            }
            continue;
        }
        let (name, name_style) = if m.from_me {
            (
                "you".to_owned(),
                Style::new()
                    .fg(theme::ACCENT_INK)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (m.sender.clone(), Style::new().add_modifier(Modifier::BOLD))
        };
        let head = format!("{name}: ");
        let indent = PREFIX + head.chars().count();
        for (i, part) in wrap(&m.text, width.saturating_sub(indent).max(8))
            .into_iter()
            .enumerate()
        {
            let mut spans = Vec::new();
            if i == 0 {
                spans.push(Span::styled(format!("{stamp} "), muted()));
                spans.push(Span::styled(head.clone(), name_style));
            } else {
                spans.push(Span::raw(" ".repeat(indent)));
            }
            spans.push(Span::raw(part));
            lines.push(Line::from(spans));
        }
        let marker = match m.state {
            Delivery::Sending => Some(Span::styled(" sending", muted())),
            Delivery::Failed => Some(Span::styled(" not sent", Style::new().fg(theme::DANGER))),
            Delivery::Sent => Some(Span::styled(" ✓", muted())),
            Delivery::Received => None,
        };
        if let (Some(marker), Some(last)) = (marker, lines.last_mut()) {
            last.spans.push(marker);
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                "No messages with @{} yet. Type below to send one.",
                conv.peer_username
            ),
            muted(),
        )));
    }

    let height = area.height as usize;
    let max_scroll = lines.len().saturating_sub(height);
    let scroll = app.scroll.min(max_scroll);
    let start = lines.len().saturating_sub(height + scroll);
    let end = (start + height).min(lines.len());
    f.render_widget(Paragraph::new(lines[start..end].to_vec()), area);
}

fn draw_verify(f: &mut Frame, app: &App, area: Rect, number: &str) {
    let Some(conv) = app.selected_conv() else {
        return;
    };
    let name = &conv.peer_username;
    let groups: Vec<&str> = (0..12).map(|i| &number[i * 5..i * 5 + 5]).collect();
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("Safety number with @{name}"),
            Style::new().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "Compare it with @{name} in person or on a call you trust. If every digit matches, nobody is in the middle."
            ),
            muted(),
        )),
        Line::from(""),
    ];
    for row in groups.chunks(4) {
        lines.push(Line::from(row.join("  ")));
    }
    lines.push(Line::from(""));
    let footer = match (
        app.client.trust(&conv.peer_user_id),
        app.client.verified_at(&conv.peer_user_id),
    ) {
        (Trust::Verified, Some(at)) => {
            let day = Local
                .timestamp_millis_opt(at)
                .single()
                .map(|t| t.format("%-d %b %Y").to_string())
                .unwrap_or_default();
            Span::styled(
                format!("Verified on {day}."),
                Style::new().fg(theme::SUCCESS),
            )
        }
        _ => Span::styled("Type /verified when they match.", muted()),
    };
    lines.push(Line::from(footer));
    f.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
        area,
    );
}

fn draw_input(f: &mut Frame, app: &App, area: Rect) {
    let title = match app.selected_conv() {
        Some(c) => format!(" message @{} ", c.peer_username),
        None => " command ".to_owned(),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::new().fg(theme::ACCENT))
        .title(title);
    let inner = block.inner(area);
    f.render_widget(Paragraph::new(app.input.as_str()).block(block), area);
    let col = app
        .input
        .chars()
        .map(|c| c.width().unwrap_or(0))
        .sum::<usize>() as u16;
    f.set_cursor_position(Position::new(
        (inner.x + col).min(inner.right().saturating_sub(1)),
        inner.y,
    ));
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let line = match &app.notice {
        Some((text, at, is_error)) if at.elapsed() < NOTICE_FOR => Line::from(Span::styled(
            format!(" {text}"),
            Style::new().fg(if *is_error {
                theme::DANGER
            } else {
                theme::MUTED
            }),
        )),
        _ => Line::from(Span::styled(HINTS, muted())),
    };
    f.render_widget(Paragraph::new(line), area);
}

fn draw_register(f: &mut Frame, app: &App, area: Rect) {
    let rows = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(9),
        Constraint::Min(1),
    ])
    .split(area);
    let cols = Layout::horizontal([
        Constraint::Min(1),
        Constraint::Length(64),
        Constraint::Min(1),
    ])
    .split(rows[1]);
    let inner = cols[1];
    let prompt = "username ▸ ";
    let mut lines = vec![
        Line::from(badge()),
        Line::from(""),
        Line::from(Span::styled(
            "Welcome. Pick a username to create your account.",
            Style::new().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "3 to 32 characters: a-z, 0-9 and _. You can't change it later.",
            muted(),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(prompt, Style::new().fg(theme::ACCENT_INK)),
            Span::raw(app.input.clone()),
        ]),
        Line::from(""),
    ];
    if app.connecting {
        lines.push(Line::from(Span::styled("creating your account", muted())));
    } else if let Some((text, _, true)) = &app.notice {
        lines.push(Line::from(Span::styled(
            text.clone(),
            Style::new().fg(theme::DANGER),
        )));
    }
    f.render_widget(Paragraph::new(lines), inner);
    let col = prompt.chars().count() as u16
        + app
            .input
            .chars()
            .map(|c| c.width().unwrap_or(0))
            .sum::<usize>() as u16;
    f.set_cursor_position(Position::new(inner.x + col, inner.y + 5));
}

#[cfg(test)]
mod tests {
    use super::{sentence, wrap};

    #[test]
    fn wraps_long_text_and_keeps_newlines() {
        assert_eq!(wrap("abcdef", 3), vec!["abc", "def"]);
        assert_eq!(wrap("ab\ncd", 10), vec!["ab", "cd"]);
        assert_eq!(wrap("", 5), vec![""]);
    }

    #[test]
    fn notices_are_sentences() {
        assert_eq!(
            sentence("that username is taken"),
            "That username is taken."
        );
        assert_eq!(sentence("Retrying in 4s."), "Retrying in 4s.");
        assert_eq!(sentence("  "), "");
    }
}
