//! ratatui-based TUI for browsing the parsed database.
//!
//! ── Key Rust/borrow-checker concepts in this file ────────────────────────────
//!
//! 1. The `App` struct holds *only* a `&Database` — an immutable borrow. It
//!    never owns the database. Therefore `App` carries a lifetime parameter
//!    `App<'a>` indicating that it cannot outlive the database it borrows.
//!    This is how Rust prevents you from showing UI for a database that's
//!    been dropped.
//!
//! 2. ratatui's `Frame<'_>` is itself a borrow into the terminal's draw
//!    buffer. You cannot stash a `Frame` in a struct or send it across
//!    threads — the compiler enforces that frames are short-lived, used only
//!    within a single `terminal.draw(|frame| ...)` closure.
//!
//! 3. We use `&mut self` on `App` for input handling. Inside `draw`, we use
//!    `&self` (immutable). Calling a `&mut self` method while *also* holding
//!    references to fields of `self` is the canonical place beginners
//!    encounter borrow conflicts; we avoid it by being careful about scope.

use std::io;
use std::time::Duration;

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Terminal;

use crate::types::{Database, Object};

#[derive(Copy, Clone, PartialEq, Eq)]
enum Pane {
    List,
    Detail,
    Code,
}

impl Pane {
    fn next(self) -> Self {
        match self {
            Pane::List => Pane::Detail,
            Pane::Detail => Pane::Code,
            Pane::Code => Pane::List,
        }
    }
    fn prev(self) -> Self {
        match self {
            Pane::List => Pane::Code,
            Pane::Detail => Pane::List,
            Pane::Code => Pane::Detail,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Mode {
    Verbs,
    Props,
}

/// The application state. Note the lifetime: `App` borrows the `Database` for
/// at least lifetime `'a`. Trying to construct an `App<'a>` with a database
/// that doesn't live that long is a compile error — that's the borrow checker
/// keeping us honest.
struct App<'a> {
    db: &'a Database,
    /// Pre-computed list of "live" object indices. Indexes into `db.objects`.
    /// We could compute this on the fly, but caching avoids work each frame.
    live: Vec<usize>,

    list_idx: usize,
    item_idx: usize,
    code_off: u16,
    mode: Mode,
    focus: Pane,

    /// ratatui's `ListState` tracks selection + scroll offset for `List`
    /// widgets. We hold one per scrollable pane. Note that ratatui requires
    /// `&mut ListState` when rendering, which means our `draw` method needs
    /// `&mut self` — even though logically nothing about the *data* changes,
    /// the *view* state does. This is a fairly common Rust pattern: data-vs-
    /// view separation drives mutability boundaries.
    list_state: ListState,
    item_state: ListState,
}

impl<'a> App<'a> {
    fn new(db: &'a Database) -> Self {
        let live: Vec<usize> = db
            .objects
            .iter()
            .enumerate()
            // `filter` takes a closure returning bool. The argument is a
            // *reference* to the iterator's item — here `&(usize, &Object)`,
            // hence the `&(_, o)` pattern destructure.
            .filter(|&(i, o)| !o.recycled && (!o.name.is_empty() || i == 0))
            .map(|(i, _)| i)
            .collect();

        let mut list_state = ListState::default();
        list_state.select(Some(0));
        let mut item_state = ListState::default();
        item_state.select(Some(0));

        Self {
            db,
            live,
            list_idx: 0,
            item_idx: 0,
            code_off: 0,
            mode: Mode::Verbs,
            focus: Pane::List,
            list_state,
            item_state,
        }
    }

    /// Returns the currently-selected object, or None if the list is empty.
    /// The return type `Option<&Object>` ties the borrow's lifetime to `self`.
    /// You can't keep this reference and call `&mut self` methods at the same
    /// time — exactly the rule that prevents iterator invalidation bugs.
    fn current(&self) -> Option<&Object> {
        self.live.get(self.list_idx).map(|&i| &self.db.objects[i])
    }

    fn item_max(&self) -> usize {
        match self.current() {
            None => 0,
            Some(o) => match self.mode {
                Mode::Verbs => o.verbs.len().saturating_sub(1),
                Mode::Props => o.propvals.len().saturating_sub(1),
            },
        }
    }

    fn move_by(&mut self, d: i32) {
        match self.focus {
            Pane::List => {
                let new = clamp_signed(self.list_idx as i32 + d, 0, self.live.len() as i32 - 1);
                self.list_idx = new as usize;
                self.list_state.select(Some(self.list_idx));
                self.item_idx = 0;
                self.code_off = 0;
                self.item_state.select(Some(0));
            }
            Pane::Detail => {
                let max = self.item_max() as i32;
                let new = clamp_signed(self.item_idx as i32 + d, 0, max);
                self.item_idx = new as usize;
                self.item_state.select(Some(self.item_idx));
                self.code_off = 0;
            }
            Pane::Code => {
                let new = (self.code_off as i32 + d).max(0);
                self.code_off = new as u16;
            }
        }
    }

    fn jump(&mut self, end: bool) {
        let target = if end { i32::MAX / 2 } else { 0 };
        self.move_by(target - self.position() as i32);
    }

    fn position(&self) -> usize {
        match self.focus {
            Pane::List => self.list_idx,
            Pane::Detail => self.item_idx,
            Pane::Code => self.code_off as usize,
        }
    }
}

fn clamp_signed(x: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo {
        return lo;
    }
    x.clamp(lo, hi)
}

/// Entry point called from main. Sets up the terminal, runs the event loop,
/// and tears down the terminal *even if the loop errors out*.
///
/// The teardown-on-error story is non-trivial: if we used `?` to propagate
/// errors before tearing down, we'd leave the user's terminal in raw mode.
/// We avoid that by destructuring the result and tearing down before
/// returning.
pub fn run(db: &Database) -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(db);
    let result = event_loop(&mut terminal, &mut app);

    // Always restore terminal — note the `let _ =` to swallow errors during
    // cleanup. If cleanup fails, there's not much useful we can do.
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    result
}

fn event_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
) -> io::Result<()> {
    loop {
        // `terminal.draw` takes a closure `FnOnce(&mut Frame)`. The Frame's
        // lifetime is tied to this closure — you can't smuggle it out.
        terminal.draw(|f| draw(f, app))?;

        // Poll with a timeout so we could integrate periodic work later.
        // Currently the UI is event-driven, so a long poll is fine.
        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(k) = event::read()? {
                if k.kind != KeyEventKind::Press {
                    continue;
                }
                match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Tab => app.focus = app.focus.next(),
                    KeyCode::BackTab => app.focus = app.focus.prev(),
                    KeyCode::Char('v') => {
                        app.mode = Mode::Verbs;
                        app.item_idx = 0;
                        app.item_state.select(Some(0));
                        app.code_off = 0;
                    }
                    KeyCode::Char('p') => {
                        app.mode = Mode::Props;
                        app.item_idx = 0;
                        app.item_state.select(Some(0));
                    }
                    KeyCode::Char('j') | KeyCode::Down => app.move_by(1),
                    KeyCode::Char('k') | KeyCode::Up => app.move_by(-1),
                    KeyCode::Char('g') | KeyCode::Home => app.jump(false),
                    KeyCode::Char('G') | KeyCode::End => app.jump(true),
                    KeyCode::PageDown | KeyCode::Char('d') => app.move_by(10),
                    KeyCode::PageUp | KeyCode::Char('u') => app.move_by(-10),
                    _ => {}
                }
            }
        }
    }
}

/// `draw` takes `&mut Frame` and `&mut App`. It does *not* return anything;
/// the side effect is rendering.
///
/// Borrow-checker note: when we want to render a `List` widget AND also
/// pass `&mut app.list_state` to `render_stateful_widget`, we run into the
/// classic "two mutable borrows of fields of `self`" issue. Rust's borrow
/// checker is field-aware — you *can* hold `&mut self.list_state` and
/// `&self.live` simultaneously, because they are disjoint fields. But you
/// can't hold `&mut self` and `&self.live` simultaneously through method
/// calls, because a method takes the *whole* self. The fix is to bind the
/// borrows you need to local variables before calling the rendering API.
fn draw(f: &mut ratatui::Frame, app: &mut App) {
    let area = f.area();
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(area);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(33), Constraint::Percentage(67)])
        .split(outer[0]);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(cols[1]);

    draw_list(f, app, cols[0]);
    draw_detail(f, app, right[0]);
    draw_bottom(f, app, right[1]);
    draw_help(f, outer[1]);
}

fn focus_style(active: bool) -> Style {
    if active {
        Style::default().fg(Color::Magenta)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

fn draw_list(f: &mut ratatui::Frame, app: &mut App, area: Rect) {
    // Build ListItems by iterating over the live indices. Each ListItem
    // owns its content (a Line of Spans). We could borrow strings from the
    // database since `app.db` outlives this draw call, but ratatui's API
    // wants `Line<'_>` and the lifetime juggling becomes noisier than it's
    // worth — copying short strings is fine.
    let items: Vec<ListItem> = app
        .live
        .iter()
        .map(|&i| {
            let o = &app.db.objects[i];
            let s = format!("#{:<4} {}", o.id, o.name);
            ListItem::new(s)
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style(app.focus == Pane::List))
        .title(format!(" Objects ({}) ", app.live.len()));

    let list = List::default()
        .block(block)
        .items(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));

    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn draw_detail(f: &mut ratatui::Frame, app: &mut App, area: Rect) {
    // ── Splitting borrows lesson ────────────────────────────────────────────
    // We need `&app.db.objects[..]` for read-only access and
    // `&mut app.item_state` for the stateful widget. Both can coexist
    // because they are disjoint fields. But if we wrote `&mut app` in a way
    // that obscured this disjointness — say, by calling a `&mut self`
    // method that returned a reference into `self.db` — the compiler would
    // assume potential aliasing and reject it. The cleanest workaround is
    // what we do here: take the immutable reads first into locals.
    let Some(o) = app.current() else {
        // `let-else` is the cleanest way to early-return on `None`. The
        // bound name `o` is used after the `else` block.
        let p = Paragraph::new("(no object)").block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(focus_style(app.focus == Pane::Detail)),
        );
        f.render_widget(p, area);
        return;
    };

    let header = vec![
        Line::from(vec![
            Span::styled(
                format!("#{} ", o.id),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(o.name.clone()),
        ]),
        Line::from(format!(
            "parent=#{}  owner=#{}  location=#{}  flags=0x{:x}",
            o.parent, o.owner, o.location, o.flags
        )),
        Line::from(format!(
            "verbs={}  propdefs={}  propvals={}",
            o.verbs.len(),
            o.propdefs.len(),
            o.propvals.len()
        )),
    ];

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style(app.focus == Pane::Detail))
        .title(format!(
            " {} ",
            match app.mode {
                Mode::Verbs => "Verbs",
                Mode::Props => "Props",
            }
        ));

    // Split the inner area: header lines on top, list below.
    let inner = block.inner(area);
    f.render_widget(block, area);

    let split = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1)])
        .split(inner);

    f.render_widget(Paragraph::new(header), split[0]);

    let items: Vec<ListItem> = match app.mode {
        Mode::Verbs => o
            .verbs
            .iter()
            .enumerate()
            .map(|(i, v)| {
                ListItem::new(format!(
                    "{:>2} {}  (owner=#{} perms=0x{:x})",
                    i, v.names, v.owner, v.perms
                ))
            })
            .collect(),
        Mode::Props => {
            let n_inherited = o.propvals.len().saturating_sub(o.propdefs.len());
            o.propvals
                .iter()
                .enumerate()
                .map(|(i, pv)| {
                    let name = if i >= n_inherited && i - n_inherited < o.propdefs.len() {
                        o.propdefs[i - n_inherited].name.clone()
                    } else {
                        format!("(inherited {})", i)
                    };
                    let val = pv.value.to_string();
                    let val = truncate(&val, 60);
                    ListItem::new(format!("{:>2} {:<20} = {}", i, name, val))
                })
                .collect()
        }
    };

    let list = List::default()
        .items(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, split[1], &mut app.item_state);
}

fn draw_bottom(f: &mut ratatui::Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style(app.focus == Pane::Code));

    let Some(o) = app.current() else {
        f.render_widget(Paragraph::new("").block(block), area);
        return;
    };

    let content: Vec<Line> = match app.mode {
        Mode::Verbs => {
            if let Some(v) = o.verbs.get(app.item_idx) {
                if v.code.is_empty() {
                    vec![Line::from("(no code / builtin)")]
                } else {
                    v.code
                        .iter()
                        .enumerate()
                        // `as_str` borrows the &str inside the String. The
                        // resulting Line<'_> borrows from `v.code`, which
                        // borrows from `o`, which borrows from `app.db`.
                        // The whole chain is valid for this draw call.
                        .map(|(i, line)| Line::from(format!("{:>4}  {}", i + 1, line)))
                        .collect()
                }
            } else {
                Vec::new()
            }
        }
        Mode::Props => {
            if let Some(pv) = o.propvals.get(app.item_idx) {
                vec![
                    Line::from(format!("owner=#{}  perms=0x{:x}", pv.owner, pv.perms)),
                    Line::from(""),
                    Line::from(pv.value.to_string()),
                ]
            } else {
                Vec::new()
            }
        }
    };

    let title = match app.mode {
        Mode::Verbs => o
            .verbs
            .get(app.item_idx)
            .map(|v| format!(" verb: {} ", v.names))
            .unwrap_or_else(|| " verb ".into()),
        Mode::Props => " property ".into(),
    };

    let p = Paragraph::new(content)
        .scroll((app.code_off, 0))
        .wrap(Wrap { trim: false })
        .block(block.title(title));
    f.render_widget(p, area);
}

fn draw_help(f: &mut ratatui::Frame, area: Rect) {
    let p = Paragraph::new("tab/⇧tab focus · j/k move · g/G top/bot · v/p verbs/props · q quit")
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(p, area);
}

fn truncate(s: &str, max: usize) -> String {
    // `chars().count()` walks the string — O(n). For ASCII-mostly content
    // it's fine. For perf-critical paths you'd track byte lengths instead.
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
