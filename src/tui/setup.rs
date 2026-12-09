use crate::config::LlmConfig;
use crate::{
    config::Config,
    i18n::Lang,
    llm::{ListedModel, PROVIDER_PRESETS},
};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use futures_util::future::BoxFuture;
use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, List, ListState, Paragraph, Wrap},
};
use std::path::Path;
use tui_textarea::TextArea;

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Continue,
    Save,
    Cancel,
}
pub(super) struct Form {
    fields: [TextArea<'static>; 4],
    initial: [String; 4],
    locked: [bool; 4],
    selected: usize,
    preset_selection: Option<usize>,
    connection: LlmConfig,
    pending: Option<BoxFuture<'static, Option<Vec<ListedModel>>>>,
    picker: Option<(Vec<ListedModel>, usize)>,
    lang: Lang,
    error: Option<String>,
}
impl Form {
    pub(super) fn new(cfg: &Config, locked: [bool; 4]) -> Self {
        let mut models = vec![cfg.llm.model.as_str()];
        if !locked[3] {
            models.extend(
                cfg.llm
                    .models
                    .iter()
                    .map(|m| m.model.as_str())
                    .filter(|id| *id != cfg.llm.model),
            );
        }
        let initial = [
            cfg.llm.provider.clone(),
            cfg.llm.base_url.clone(),
            cfg.llm.api_key.clone(),
            models.join("\n"),
        ];
        let mut fields = initial.each_ref().map(|s| TextArea::from(s.split('\n')));
        fields[2].set_mask_char('*');
        Self {
            fields,
            initial,
            locked,
            selected: 0,
            preset_selection: None,
            connection: cfg.llm.clone(),
            pending: None,
            picker: None,
            lang: cfg.lang,
            error: None,
        }
    }
    fn text(&self, en: &'static str, zh: &'static str) -> &'static str {
        if self.lang == Lang::Zh { zh } else { en }
    }
    fn submit(&mut self) -> Action {
        let values = self.values();
        let error = if !crate::setup::valid_provider(&values[0]) {
            Some(self.text("Unsupported provider.", "不支持该模型服务商。"))
        } else if (values[0] == "openai_compatible" || !values[1].is_empty())
            && !crate::setup::valid_base_url(&values[1])
        {
            Some(self.text(
                "Enter a valid http:// or https:// base_url.",
                "请输入有效的 http:// 或 https:// base_url。",
            ))
        } else if self.locked[3] && !crate::setup::valid_model(&values[3]) {
            Some(self.text(
                "Enter one unique model ID per line. IDs cannot contain whitespace.",
                "请每行填写一个模型 ID，名称不能重复或含有空格。",
            ))
        } else if values[2] == "sk-xxx" {
            Some(self.text(
                "Replace the example API key, or leave it empty for a keyless endpoint.",
                "请替换示例 API Key；免密服务可留空。",
            ))
        } else {
            None
        };
        self.error = error.map(str::to_owned);
        if self.error.is_none() {
            if self.locked[3] {
                return Action::Save;
            }
            let [provider, base_url, api_key, _] = values;
            let mut connection = self.connection.clone();
            if provider != connection.provider || base_url != connection.base_url {
                connection.headers.clear();
            }
            connection.provider = provider;
            connection.base_url = base_url;
            connection.api_key = api_key;
            self.pending = Some(Box::pin(
                async move { connection.discover_models().await.ok() },
            ));
        }
        Action::Continue
    }
    pub(super) async fn next_discovery(form: Option<&mut Self>) -> Option<Vec<ListedModel>> {
        match form.and_then(|form| form.pending.as_mut()) {
            Some(request) => request.await,
            None => std::future::pending().await,
        }
    }

    pub(super) fn finish_discovery(&mut self, names: Option<Vec<ListedModel>>) -> Action {
        self.pending = None;
        let [provider, url, _, manual] = self.values();
        if let Some(names) = names.filter(|names| !names.is_empty()) {
            let preferred = self.connection.preferred_model.as_deref().filter(|_| {
                provider == self.connection.provider && url == self.connection.base_url
            });
            let selected = preferred
                .and_then(|id| names.iter().position(|m| m.id == id))
                .or_else(|| {
                    manual
                        .lines()
                        .next()
                        .and_then(|id| names.iter().position(|m| m.id == id))
                })
                .unwrap_or(0);
            if !manual.is_empty() && crate::setup::model_ids(&manual).is_none() {
                self.error = Some(
                    self.text(
                        "Invalid fallback list · selected model will also be the fallback",
                        "手填列表格式有误，所选模型也将作为备用模型",
                    )
                    .into(),
                );
            }
            self.picker = Some((names, selected));
            Action::Continue
        } else if crate::setup::model_ids(&manual).is_some() {
            Action::Save
        } else {
            self.selected = 3;
            self.error = Some(
                self.text(
                    "Could not fetch models. Enter one unique model ID per line (no spaces) or retry.",
                    "未能获取模型列表。请每行填写一个不含空格、不重复的备用模型 ID，或按 Enter 重试。",
                )
                .into(),
            );
            Action::Continue
        }
    }

    pub(super) fn save(&self, path: &Path) -> anyhow::Result<LlmConfig> {
        let mut values = self.values();
        if self.picker.is_some() && crate::setup::model_ids(&values[3]).is_none() {
            values[3].clear();
        }
        let updates = std::array::from_fn(|i| (!self.locked[i]).then_some(values[i].as_str()));
        let preferred = self
            .picker
            .as_ref()
            .map(|(names, index)| names[*index].id.as_str());
        crate::setup::save_login_fields(path, updates, preferred)
    }

    pub(super) fn take_models(&mut self) -> Option<Vec<ListedModel>> {
        self.picker.take().map(|(names, _)| names)
    }

    pub(super) fn save_failed(&mut self) {
        self.picker = None;
        // Avoid showing TOML excerpts, which may contain credentials.
        self.error =
            Some(crate::i18n::text(self.lang, crate::i18n::Key::NoteLoginSaveFailed).to_owned());
    }

    pub(super) fn values(&self) -> [String; 4] {
        std::array::from_fn(|i| self.fields[i].lines().join("\n").trim().to_owned())
    }
    pub(super) fn handle(&mut self, event: Event) -> Action {
        // A terminal may forward Command-C for Koala selections. Setup fields
        // must not insert a literal 'c' or interpret it as Control-C.
        if matches!(event, Event::Key(key) if matches!(key.code, KeyCode::Char('c' | 'C'))
            && key.modifiers.contains(KeyModifiers::SUPER))
        {
            return Action::Continue;
        }
        if self.pending.is_some() || self.picker.is_some() {
            if let Event::Key(key) = event
                && key.kind != KeyEventKind::Release
            {
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    return Action::Cancel;
                }
                if key.code == KeyCode::Esc {
                    self.pending = None;
                    self.picker = None;
                } else if let Some((names, index)) = &mut self.picker {
                    match key.code {
                        KeyCode::Up => *index = index.saturating_sub(1),
                        KeyCode::Down => *index = (*index + 1).min(names.len() - 1),
                        KeyCode::Enter => return Action::Save,
                        _ => {}
                    }
                }
            }
            return Action::Continue;
        }
        let previous_provider = self.fields[0].lines()[0].clone();
        let action = match self.preset_selection {
            Some(index) => self.handle_preset(index, event),
            None => self.handle_fields(event),
        };
        if self.fields[0].lines()[0] != previous_provider {
            self.clear_previous_connection();
        }
        action
    }
    fn preset_index(&self) -> Option<usize> {
        PROVIDER_PRESETS
            .iter()
            .position(|&name| name == self.fields[0].lines()[0])
    }
    fn adjacent_preset(current: Option<usize>, forward: bool) -> usize {
        let len = PROVIDER_PRESETS.len();
        if forward {
            current.map_or(0, |i| (i + 1) % len)
        } else {
            current.map_or(len - 1, |i| (i + len - 1) % len)
        }
    }
    fn handle_preset(&mut self, index: usize, event: Event) -> Action {
        if let Event::Key(key) = event
            && key.kind != KeyEventKind::Release
        {
            match key.code {
                KeyCode::Up | KeyCode::Down => {
                    self.preset_selection = Some(Self::adjacent_preset(
                        Some(index),
                        key.code == KeyCode::Down,
                    ));
                }
                KeyCode::Enter => {
                    self.fields[0] = TextArea::new(vec![PROVIDER_PRESETS[index].into()]);
                    self.preset_selection = None;
                }
                KeyCode::Esc | KeyCode::F(2) => self.preset_selection = None,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Action::Cancel;
                }
                _ => {}
            }
        }
        Action::Continue
    }
    fn handle_fields(&mut self, event: Event) -> Action {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Esc => return Action::Cancel,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Action::Cancel;
                }
                KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return self.submit();
                }
                KeyCode::F(2) if self.selected == 3 && !self.locked[3] => {
                    self.fields[3].move_cursor(tui_textarea::CursorMove::End);
                    self.fields[3].insert_newline();
                }
                KeyCode::Enter
                    if self.selected == 3
                        && !self.locked[3]
                        && key.modifiers.contains(KeyModifiers::SHIFT) =>
                {
                    self.fields[3].insert_newline();
                }
                KeyCode::Char('j')
                    if self.selected == 3
                        && !self.locked[3]
                        && key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    self.fields[3].insert_newline();
                }
                KeyCode::Up if self.selected == 3 && self.fields[3].cursor().0 > 0 => {
                    self.fields[3].move_cursor(tui_textarea::CursorMove::Up);
                }
                KeyCode::Down
                    if self.selected == 3
                        && self.fields[3].cursor().0 + 1 < self.fields[3].lines().len() =>
                {
                    self.fields[3].move_cursor(tui_textarea::CursorMove::Down);
                }
                KeyCode::Tab | KeyCode::Down => self.selected = (self.selected + 1) % 4,
                KeyCode::BackTab | KeyCode::Up => self.selected = (self.selected + 3) % 4,
                KeyCode::Enter if self.selected == 3 => return self.submit(),
                KeyCode::Enter => self.selected += 1,
                KeyCode::F(2) if self.selected == 0 && !self.locked[0] => {
                    self.preset_selection = Some(self.preset_index().unwrap_or(0));
                }
                KeyCode::Left | KeyCode::Right if self.selected == 0 && !self.locked[0] => {
                    let next =
                        Self::adjacent_preset(self.preset_index(), key.code == KeyCode::Right);
                    self.fields[0] = TextArea::new(vec![PROVIDER_PRESETS[next].into()]);
                }
                KeyCode::Char(_)
                    if key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {}
                _ if !self.locked[self.selected] => {
                    self.fields[self.selected].input(key);
                }
                _ => {}
            },
            Event::Paste(text) if !self.locked[self.selected] => {
                if self.selected == 3 {
                    let lines = super::text::clean_paste(&text);
                    self.fields[3].insert_str(lines.trim_end_matches('\n'));
                } else {
                    let text: String = text.chars().filter(|c| !c.is_control()).collect();
                    self.fields[self.selected].insert_str(text);
                }
            }
            _ => {}
        }
        Action::Continue
    }
    fn clear_previous_connection(&mut self) {
        // Credentials and model IDs belong to the previous provider. Avoid
        // silently sending its key to the newly chosen provider.
        for index in 1..4 {
            if !self.locked[index] && self.fields[index].lines().join("\n") == self.initial[index] {
                let replacement = if index == 1 && self.fields[0].lines()[0] == "openai_compatible"
                {
                    "https://api.openai.com/v1"
                } else {
                    ""
                };
                self.fields[index] = TextArea::new(vec![replacement.into()]);
                if index == 2 {
                    self.fields[index].set_mask_char('*');
                }
            }
        }
    }
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let list = if let Some((models, index)) = &self.picker {
            Some((
                models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
                *index,
                self.error
                    .as_deref()
                    .unwrap_or(self.text("Choose a model", "选择模型")),
            ))
        } else {
            self.preset_selection.map(|index| {
                (
                    PROVIDER_PRESETS.to_vec(),
                    index,
                    self.text("Provider presets", "服务商预设"),
                )
            })
        };
        if let Some((items, index, title)) = list {
            let block = Block::bordered()
                .title(format!("{} ({}/{})", title, index + 1, items.len()))
                .title_bottom(self.text(
                    "↑↓ select · Enter confirm · Esc back",
                    "↑↓ 选择 · Enter 确认 · Esc 返回",
                ));
            let list = List::new(items)
                .block(block)
                .highlight_symbol("› ")
                .highlight_style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                );
            frame.render_stateful_widget(
                list,
                frame.area(),
                &mut ListState::default().with_selected(Some(index)),
            );
            return;
        }
        let areas = Layout::vertical([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(frame.area().height.saturating_sub(17).clamp(3, 8)),
            Constraint::Min(2),
        ])
        .margin(1)
        .split(frame.area());
        frame.render_widget(Paragraph::new(self.text(
            "Koala /login — provider setup\nIn the provider field, press F2 to browse all presets or type a provider name. Native providers may leave base_url empty.",
            "Koala /login — 模型服务配置\n在 provider 栏按 F2 浏览全部预设，也可直接输入名称。原生服务可留空 base_url。",
        )).wrap(Wrap { trim: false }), areas[0]);
        for (i, label) in ["provider", "base_url", "api_key", "model"]
            .iter()
            .enumerate()
        {
            let title = if self.locked[i] {
                format!("{label} (KOALA_{} · env)", label.to_uppercase())
            } else if i == 3 {
                self.text(
                    "Fallback models (optional) · one ID per line",
                    "备用模型（可留空）· 每行一个 ID",
                )
                .into()
            } else {
                (*label).into()
            };
            let style = if self.selected == i {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default()
            };
            self.fields[i].set_block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(title)
                    .border_style(style),
            );
            self.fields[i].set_cursor_line_style(Style::default());
            self.fields[i].set_cursor_style(if self.selected == i && !self.locked[i] {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            });
            frame.render_widget(&self.fields[i], areas[i + 1]);
        }
        let help = if self.pending.is_some() {
            self.text(
                "Fetching provider models… · Esc back",
                "正在获取服务商模型列表… · Esc 返回",
            )
        } else if self.selected == 3 && !self.locked[3] {
            self.text(
                "F2 add row · ↑↓ move · Enter fetch models · Tab next field · Esc cancel",
                "F2 新增一行 · ↑↓ 移动 · Enter 获取模型 · Tab 切换字段 · Esc 取消",
            )
        } else {
            self.text("Tab / ↑↓: select · ←→: provider · Enter: next/fetch · Ctrl-S: fetch models · Esc: exit\nFields marked env are controlled by environment variables.",
                "Tab / ↑↓ 切换 · ←→ 选择服务商 · Enter 下一项/获取模型 · Ctrl-S 获取模型 · Esc 退出\n标记 env 的字段由环境变量控制。")
        };
        let message = match &self.error {
            Some(e) => format!("{help}\n{e}"),
            None => help.to_owned(),
        };
        frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: false }), areas[5]);
    }
}

/// Run before constructing the agent, so no provider or MCP starts before setup.
pub(super) enum SetupResult {
    Saved(Option<Vec<ListedModel>>),
    Cancelled,
}

pub(super) async fn run(cfg: &Config) -> anyhow::Result<SetupResult> {
    use futures_util::StreamExt;
    use std::io::IsTerminal;
    anyhow::ensure!(
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        "Connection setup requires a terminal. Run koala interactively or configure ~/.koala/config.toml / KOALA_BASE_URL / KOALA_API_KEY / KOALA_MODEL."
    );
    let locked = [
        "KOALA_PROVIDER",
        "KOALA_BASE_URL",
        "KOALA_API_KEY",
        "KOALA_MODEL",
    ]
    .map(|key| std::env::var(key).is_ok());
    let mut form = Form::new(cfg, locked);
    let path = crate::config::koala_dir()?.join("config.toml");
    let mut terminal = ratatui::init();
    let result = async {
        crossterm::execute!(std::io::stdout(), crossterm::event::EnableBracketedPaste)?;
        let mut events = crossterm::event::EventStream::new();
        loop {
            terminal.draw(|frame| form.draw(frame))?;
            let action = tokio::select! {
                event = events.next() => match event {
                    Some(event) => form.handle(event?),
                    None => return Ok(SetupResult::Cancelled),
                },
                names = Form::next_discovery(Some(&mut form)) => form.finish_discovery(names),
            };
            match action {
                Action::Cancel => return Ok(SetupResult::Cancelled),
                Action::Continue => {}
                Action::Save => match form.save(&path) {
                    Ok(_) => return Ok(SetupResult::Saved(form.take_models())),
                    Err(_) => form.save_failed(),
                },
            }
        }
    }
    .await;
    let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableBracketedPaste);
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;
    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }
    #[test]
    fn completes_form_with_keyless_endpoint_and_cancels_without_saving() {
        let mut cfg = Config::default();
        cfg.llm.base_url = "http://localhost:1234/v1".into();
        let mut form = Form::new(&cfg, [false; 4]);
        form.handle(key(KeyCode::Tab));
        form.handle(key(KeyCode::Tab));
        form.handle(key(KeyCode::Tab));
        form.handle(Event::Paste("local-model\r\n".into()));
        assert_eq!(form.handle(key(KeyCode::Enter)), Action::Continue);
        assert!(form.pending.is_some());
        assert_eq!(form.finish_discovery(None), Action::Save);
        assert_eq!(form.fields[3].lines(), &["local-model"]);
        assert_eq!(form.handle(key(KeyCode::Esc)), Action::Cancel);
    }
    #[test]
    fn forwarded_command_c_leaves_setup_fields_intact() {
        let mut form = Form::new(&Config::default(), [false; 4]);
        let before = form.values();
        let event = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::SUPER));
        assert_eq!(form.handle(event), Action::Continue);
        assert_eq!(form.values(), before);
    }
    #[test]
    fn rejects_invalid_values_and_protects_environment_fields() {
        let mut cfg = Config::default();
        cfg.llm.base_url = "invalid".into();
        let mut form = Form::new(&cfg, [false, true, false, false]);
        form.handle(Event::Paste("secret".into()));
        assert_eq!(form.fields[1].lines(), &["invalid"]);
        assert_eq!(
            form.handle(Event::Key(KeyEvent::new(
                KeyCode::Char('s'),
                KeyModifiers::CONTROL
            ))),
            Action::Continue
        );
        assert!(form.error.is_some());
    }
    #[test]
    fn invalid_model_stays_in_form_instead_of_saving_unusable_config() {
        let mut cfg = Config::default();
        cfg.llm.model = "my model".into();
        let mut form = Form::new(&cfg, [false; 4]);
        assert_eq!(form.submit(), Action::Continue);
        assert!(form.pending.is_some());
        assert_eq!(form.finish_discovery(None), Action::Continue);
        assert!(form.error.is_some());
    }

    #[test]
    fn model_field_accepts_multiple_rows_and_shows_the_default_first() {
        let cfg: Config = toml::from_str("[llm]\nmodel='primary'\n[[llm.models]]\nmodel='other'\n[[llm.models]]\nmodel='primary'\n").unwrap();
        let mut form = Form::new(&cfg, [false; 4]);
        for _ in 0..3 {
            form.handle(key(KeyCode::Tab));
        }
        assert_eq!(form.fields[3].lines(), ["primary", "other"]);
        form.handle(key(KeyCode::Down));
        form.handle(key(KeyCode::F(2)));
        form.handle(Event::Paste("third\r\nfourth\r\n".into()));
        assert_eq!(form.handle(key(KeyCode::Enter)), Action::Continue);
        assert!(form.pending.is_some());
        assert_eq!(form.finish_discovery(None), Action::Save);
        assert_eq!(form.values()[3], "primary\nother\nthird\nfourth");
        form.handle(key(KeyCode::F(2)));
        form.handle(Event::Paste("primary".into()));
        assert_eq!(form.handle(key(KeyCode::Enter)), Action::Continue);
        assert_eq!(
            Form::new(&cfg, [false, false, false, true]).values()[3],
            "primary"
        );
    }

    #[test]
    fn discovered_selection_and_manual_fallback_survive_reopening() {
        for (manual, fallback) in [
            ("backup\nsecond", "backup"),
            ("", "online-b"),
            ("bad id", "online-b"),
        ] {
            let cfg = Config::default();
            let path =
                std::env::temp_dir().join(format!("koala-picker-{}.toml", uuid::Uuid::new_v4()));
            crate::setup::ensure_config(&path).unwrap();
            let mut form = Form::new(&cfg, [false; 4]);
            form.selected = 3;
            form.handle(Event::Paste(manual.into()));
            form.submit();
            assert!(form.pending.is_some());
            let remote = vec![
                ListedModel::named("online-a"),
                ListedModel::named("online-b"),
            ];
            assert_eq!(
                form.finish_discovery(Some(remote.clone())),
                Action::Continue
            );
            form.handle(key(KeyCode::Down));
            assert_eq!(form.handle(key(KeyCode::Enter)), Action::Save);
            let saved = form.save(&path).unwrap();
            assert_eq!(saved.model, fallback);
            let cfg: Config = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let mut reopened = Form::new(&cfg, [false; 4]);
            reopened.finish_discovery(Some(remote.clone()));
            assert_eq!(reopened.picker, Some((remote, 1)));
            assert_eq!(reopened.handle(key(KeyCode::Esc)), Action::Continue);
            assert_eq!(reopened.finish_discovery(None), Action::Save);
            assert_eq!(
                reopened.values()[3],
                if manual.starts_with("backup") {
                    manual
                } else {
                    fallback
                }
            );
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn empty_manual_input_allows_discovery_cancel_and_retry() {
        let mut form = Form::new(&Config::default(), [false; 4]);
        form.submit();
        assert!(form.pending.is_some());
        form.handle(key(KeyCode::Esc));
        assert!(form.pending.is_none());
        form.submit();
        assert_eq!(form.finish_discovery(None), Action::Continue);
        assert!(form.error.is_some());
        assert_eq!(form.selected, 3);
        form.handle(Event::Paste("fallback".into()));
        form.submit();
        assert_eq!(form.finish_discovery(None), Action::Save);
    }

    #[tokio::test]
    async fn provider_error_and_timeout_apply_manual_fallback() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for respond in [true, false] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let mut cfg = Config::default();
            cfg.llm.base_url = format!("http://{}/v1", listener.local_addr().unwrap());
            cfg.llm.model = "manual".into();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 1024];
                assert!(socket.read(&mut request).await.unwrap() > 0);
                if respond {
                    socket
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                        .await
                        .unwrap();
                } else {
                    // Wait for the timed-out discovery future to close its connection.
                    assert_eq!(socket.read(&mut request).await.unwrap(), 0);
                }
            });
            let mut form = Form::new(&cfg, [false; 4]);
            form.submit();
            let names = Form::next_discovery(Some(&mut form)).await;
            assert!(names.is_none());
            assert_eq!(form.finish_discovery(names), Action::Save);
            assert_eq!(form.values()[3], "manual");
            server.await.unwrap();
        }
    }

    #[test]
    fn rendered_form_masks_key() {
        let mut cfg = Config::default();
        cfg.llm.api_key = "secret-never-render".into();
        let mut form = Form::new(&cfg, [false; 4]);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 24)).unwrap();
        terminal.draw(|f| form.draw(f)).unwrap();
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("api_key"));
        assert!(!screen.contains("secret-never-render"));
        assert!(screen.contains("******"));
    }

    #[test]
    fn switching_provider_clears_previous_credentials_and_model() {
        let mut cfg = Config::default();
        cfg.llm.api_key = "old-provider-secret".into();
        cfg.llm.model = "old-model".into();
        let mut form = Form::new(&cfg, [false; 4]);
        form.handle(key(KeyCode::Right));
        form.handle(key(KeyCode::Right));
        let values = form.values();
        assert_eq!(values[0], "openai_resp");
        assert!(values[1].is_empty());
        assert!(values[2].is_empty());
        assert!(values[3].is_empty());
    }

    #[test]
    fn provider_field_cycles_through_all_presets_in_both_directions() {
        let mut form = Form::new(&Config::default(), [false; 4]);
        for &provider in PROVIDER_PRESETS {
            assert_eq!(form.values()[0], provider);
            form.handle(key(KeyCode::Right));
        }
        assert_eq!(form.values()[0], PROVIDER_PRESETS[0]);
        for &provider in PROVIDER_PRESETS.iter().rev() {
            form.handle(key(KeyCode::Left));
            assert_eq!(form.values()[0], provider);
        }
    }

    #[test]
    fn browsing_presets_only_changes_the_connection_on_confirmation() {
        let mut cfg = Config::default();
        cfg.llm.provider = "openai".into();
        cfg.llm.api_key = "existing-key".into();
        cfg.llm.model = "existing-model".into();
        let mut form = Form::new(&cfg, [false; 4]);
        let initial = form.values();
        form.handle(key(KeyCode::F(2)));
        form.handle(key(KeyCode::Down));
        form.handle(key(KeyCode::Esc));
        assert_eq!(form.values(), initial);
        form.handle(key(KeyCode::F(2)));
        form.handle(key(KeyCode::Down));
        form.handle(key(KeyCode::Enter));
        assert_eq!(form.values(), ["openai_resp", "", "", ""]);

        let mut locked = Form::new(&cfg, [true; 4]);
        locked.handle(key(KeyCode::F(2)));
        locked.handle(key(KeyCode::Right));
        assert!(locked.preset_selection.is_none());
        assert_eq!(locked.values(), initial);
    }
}
