//! Shared session commands. Build the contextual list only for menus and shortcuts.
use super::*;
use icons::{Icon, icon};
mod diff;
mod popup;
#[cfg(test)]
pub(crate) mod smoke;

pub(super) const HEIGHT: f32 = 34.;
const ROW: f32 = 31.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Group {
    Session,
    File,
    Edit,
    View,
    Task,
    Settings,
    Search,
}

impl Group {
    const BAR: [Self; 6] = [
        Self::Session,
        Self::File,
        Self::Edit,
        Self::View,
        Self::Task,
        Self::Settings,
    ];
    pub(super) fn name(self, merge: bool) -> &'static str {
        match self {
            Self::Session if merge => tr("controls-merge"),
            Self::Session => tr("merge-compare"),
            Self::File => tr("shell-file"),
            Self::Edit => tr("merge-edit"),
            Self::View => tr("shell-view"),
            Self::Task if merge => tr("shell-resolve"),
            Self::Task => tr("shell-differences"),
            Self::Settings => tr("shell-settings"),
            Self::Search => tr("shell-search-commands"),
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Session => 128.,
            Self::File => 52.,
            Self::Edit | Self::View => 78.,
            Self::Task => 102.,
            Self::Settings => 106.,
            Self::Search => 0.,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Branch {
    Layout,
    Result,
    Lines,
    Font,
    Algorithm,
    Grammar,
    Filters,
    Encoding,
    Appearance,
    Delimiter,
    Headers,
    Columns,
    Rows,
}

#[derive(Clone)]
pub(super) enum Action<A> {
    Run(A),
    Open(Branch),
    Profile(String),
    Preferences(shell::Section),
    Language,
    Home,
    Folders,
    Hex,
    Table,
    New(bool),
    Find,
    Zoom(&'static str),
}

pub(super) struct Entry<A> {
    pub group: Group,
    parent: Option<Branch>,
    pub name: SharedString,
    pub key: &'static str,
    pub action: Action<A>,
    pub enabled: bool,
    pub checked: bool,
}

impl<A> Entry<A> {
    pub fn new(group: Group, name: &'static str, key: &'static str, cmd: A) -> Self {
        Self::action(group, name, key, Action::Run(cmd))
    }

    pub fn action(
        group: Group,
        name: impl Into<SharedString>,
        key: &'static str,
        action: Action<A>,
    ) -> Self {
        Self {
            group,
            parent: None,
            name: name.into(),
            key,
            action,
            enabled: true,
            checked: false,
        }
    }

    pub fn branch(group: Group, name: &'static str, key: &'static str, branch: Branch) -> Self {
        Self::action(group, name, key, Action::Open(branch))
    }

    pub fn under(mut self, parent: Branch) -> Self {
        self.parent = Some(parent);
        self
    }

    fn opens(&self) -> Option<Branch> {
        match self.action {
            Action::Open(branch) => Some(branch),
            _ => None,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn preferences(theme: A, help: A) -> [Self; 4] {
        let [appearance, theme, language] = Self::appearance(theme);
        [
            appearance,
            theme,
            language,
            Self::new(Group::Settings, tr("controls-shortcuts"), "F1", help),
        ]
    }

    pub fn appearance(theme: A) -> [Self; 3] {
        [
            Self::branch(
                Group::Settings,
                tr("controls-appearance"),
                "Ctrl+,",
                Branch::Appearance,
            ),
            Self::new(
                Group::Settings,
                tr("shell-dark-theme"),
                "Ctrl+Shift+T",
                theme,
            )
            .checked(settings::CURRENT.get().dark),
            Self::action(
                Group::Settings,
                tr("shell-language"),
                "Ctrl+L",
                Action::Language,
            ),
        ]
    }

    fn matches(&self, query: &str, group: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let text = format!("{} {} {}", group, self.name, self.key).to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    }
}

#[derive(Default)]
pub(super) struct Menus {
    pub popup: Option<Group>,
    search: Option<Entity<field::Field>>,
    root: Level,
    pub child: Option<Branch>,
    direct: bool,
    toolbar_x: Option<f32>,
    nested: Level,
    hover: Option<(usize, Task<()>)>,
}

#[derive(Default)]
struct Level {
    cursor: usize,
    navigating: bool,
    scroll: ScrollHandle,
}

impl Level {
    fn step(&mut self, up: bool, count: usize, enabled: impl Fn(usize) -> bool) {
        if count == 0 {
            return;
        }
        if !self.navigating {
            self.cursor = if up { 0 } else { count - 1 };
        }
        self.navigating = true;
        let step = if up { count - 1 } else { 1 };
        for _ in 0..count {
            self.cursor = (self.cursor + step) % count;
            if enabled(self.cursor) {
                break;
            }
        }
        self.scroll.scroll_to_item(self.cursor);
    }
}

fn shortcut(k: &Keystroke) -> Option<String> {
    let ctrl = k.modifiers.control || k.modifiers.platform;
    let key = k.key.as_str();
    if !ctrl
        && !k.modifiers.alt
        && !matches!(
            key,
            "f1" | "f2"
                | "f3"
                | "f5"
                | "f7"
                | "f8"
                | "f9"
                | "1"
                | "2"
                | "3"
                | "4"
                | "5"
                | "6"
                | "enter"
        )
    {
        return None;
    }
    let mut name = String::new();
    if ctrl {
        name.push_str("Ctrl+")
    }
    if k.modifiers.alt {
        name.push_str("Alt+")
    }
    if k.modifiers.shift && !matches!(key, "+" | "=" | "add") {
        name.push_str("Shift+")
    }
    name.push_str(match key {
        "add" | "=" => "+",
        "subtract" => "-",
        "f3" => "f7",
        "right" => "→",
        "left" => "←",
        _ => key,
    });
    Some(match name.as_str() {
        "Ctrl+Shift+z" => "Ctrl+Y".into(),
        "f5" => "Ctrl+R".into(),
        "Alt+z" => "Ctrl+Shift+W".into(),
        "enter" => "F2".into(),
        _ => name,
    })
}

pub(super) trait Host: Sized + 'static {
    type Cmd: Clone + 'static;
    const MERGE: bool;
    fn group_name(group: Group) -> &'static str {
        group.name(Self::MERGE)
    }

    fn menus(&mut self) -> &mut Menus;
    fn focus(&self) -> &FocusHandle;
    fn entries(&self, rows: &mut Vec<Entry<Self::Cmd>>);
    fn profiles(&self) -> (&str, &[String]);
    fn execute(&mut self, action: Action<Self::Cmd>, w: &mut Window, cx: &mut Context<Self>);
    fn prepare_menu(&mut self);
    fn has_tree(&self) -> bool {
        false
    }
    fn blocked(&self) -> bool;

    fn registry(&self) -> Vec<Entry<Self::Cmd>> {
        use Group::*;
        let mut entries = Vec::with_capacity(48);
        entries.extend([
            Entry::action(
                Session,
                tr("shell-home-and-recent-sessions"),
                "",
                Action::Home,
            ),
            Entry::action(Session, tr("shell-new-comparison"), "", Action::New(false)),
            Entry::action(
                Session,
                tr("shell-new-three-way-merge"),
                "",
                Action::New(true),
            ),
        ]);
        if !self.has_tree() {
            entries.push(Entry::action(
                Session,
                tr("folders-compare-folders"),
                "",
                Action::Folders,
            ));
        }
        entries.push(Entry::action(Session, tr("table-title"), "", Action::Table));
        entries.push(Entry::action(Session, tr("hex-title"), "", Action::Hex));
        self.entries(&mut entries);
        entries.extend([
            Entry::action(
                Settings,
                tr("grammars-title"),
                "",
                Action::Preferences(shell::Section::Grammars),
            ),
            Entry::action(
                Settings,
                tr("settings-all"),
                "F9",
                Action::Preferences(shell::Section::Appearance),
            ),
            Entry::action(
                Settings,
                tr("settings-about"),
                "",
                Action::Preferences(shell::Section::About),
            ),
        ]);
        entries.extend([
            Entry::branch(View, tr("shell-font-size"), "", Branch::Font),
            Entry::action(
                View,
                tr("shell-increase-font-size"),
                "Ctrl++",
                Action::Zoom("+"),
            )
            .under(Branch::Font)
            .enabled(settings::font_size() < 24.),
            Entry::action(
                View,
                tr("shell-decrease-font-size"),
                "Ctrl+-",
                Action::Zoom("-"),
            )
            .under(Branch::Font)
            .enabled(settings::font_size() > 11.),
            Entry::action(
                View,
                tr("shell-reset-font-size"),
                "Ctrl+0",
                Action::Zoom("0"),
            )
            .under(Branch::Font),
        ]);
        entries
    }

    fn show_menu(&mut self, group: Group, w: &mut Window, cx: &mut Context<Self>) {
        if self.blocked() {
            return;
        }
        self.prepare_menu();
        self.focus().focus(w, cx);
        let menus = self.menus();
        let same = menus.popup == Some(group);
        *menus = Menus::default();
        if !same {
            menus.popup = Some(group);
            if group == Group::Search {
                let input = cx.new(field::Field::new);
                input.read(cx).focus.clone().focus(w, cx);
                cx.observe(&input, |host, _, cx| {
                    let menus = host.menus();
                    menus.root.cursor = 0;
                    menus.root.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                })
                .detach();
                menus.root.navigating = true;
                menus.search = Some(input);
            }
        }
        cx.notify();
    }

    fn close_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        *self.menus() = Menus::default();
        self.focus().focus(w, cx);
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.menus().toolbar_x.is_some() {
            self.close_menu(w, cx);
            return;
        }
        let menus = self.menus();
        menus.direct = false;
        menus.hover = None;
        menus.child = None;
        menus.nested = Level::default();
        menus.root.navigating = true;
        if let Some(input) = &menus.search {
            input.read(cx).focus.clone().focus(w, cx);
        }
        cx.notify();
    }

    fn filtered(&mut self, group: Group, cx: &App) -> Vec<Entry<Self::Cmd>> {
        let query = self
            .menus()
            .search
            .as_ref()
            .map(|f| f.read(cx).text.trim().to_lowercase())
            .unwrap_or_default();
        self.registry()
            .into_iter()
            .filter(|item| {
                if group == Group::Search {
                    item.enabled && item.matches(&query, Self::group_name(item.group))
                } else {
                    item.group == group && item.parent.is_none()
                }
            })
            .collect()
    }

    fn children(&self, group: Group, branch: Branch) -> Vec<Entry<Self::Cmd>> {
        match branch {
            Branch::Appearance => Vec::new(), // The preview has its own layout.
            Branch::Grammar => {
                let (current, profiles) = self.profiles();
                controls::profile_names(profiles)
                    .map(|name| {
                        Entry::action(
                            group,
                            controls::profile_label(name),
                            "",
                            Action::Profile(name.to_owned()),
                        )
                        .checked(name == current)
                    })
                    .collect()
            }
            _ => self
                .registry()
                .into_iter()
                .filter(|item| {
                    item.parent == Some(branch)
                    // Match the complete Filters picker in the comparison toolbar.
                    || (branch == Branch::Filters && item.parent == Some(Branch::Lines))
                })
                .collect(),
        }
    }

    fn select_parent(
        &mut self,
        index: usize,
        branch: Option<Branch>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let menus = self.menus();
        menus.hover = None;
        let Some(group) = menus.popup else { return };
        menus.root.cursor = index;
        menus.root.navigating = keyboard;
        if menus.child != branch {
            menus.child = branch;
            menus.nested = Level::default();
            if branch == Some(Branch::Appearance) {
                menus.nested.cursor = usize::from(settings::CURRENT.get().dark);
            } else if let Some(branch) = branch {
                let items = self.children(group, branch);
                let current = items
                    .iter()
                    .position(|e| e.checked && e.enabled)
                    .or_else(|| items.iter().position(|e| e.enabled))
                    .unwrap_or_default();
                let nested = &mut self.menus().nested;
                nested.cursor = current;
                nested.scroll.scroll_to_item(current);
            }
        }
        self.menus().nested.navigating = keyboard;
        cx.notify();
    }

    // A direct shortcut (Ctrl+, or Ctrl+E) opens the corresponding bar menu.
    fn open_submenu(&mut self, branch: Branch, w: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self
            .registry()
            .iter()
            .find(|e| e.opens() == Some(branch))
            .map(|e| e.group)
        else {
            return;
        };
        self.show_menu(group, w, cx);
        if let Some(i) = self
            .filtered(group, cx)
            .iter()
            .position(|e| e.opens() == Some(branch))
        {
            self.select_parent(i, Some(branch), true, cx);
            self.menus().direct = true;
        }
    }

    fn activate(
        &mut self,
        i: usize,
        action: Action<Self::Cmd>,
        keyboard: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Action::Open(branch) = action {
            if self.menus().search.is_some() {
                self.focus().focus(w, cx);
            }
            self.select_parent(i, Some(branch), keyboard, cx);
        } else {
            self.close_menu(w, cx);
            self.execute(action, w, cx);
        }
    }

    fn toolbar_menu(&mut self, branch: Branch, w: &mut Window, cx: &mut Context<Self>) {
        self.open_submenu(branch, w, cx);
        if self.menus().child == Some(branch) {
            self.menus().toolbar_x = Some(f32::from(w.mouse_position().x));
        }
    }

    // Runs before document editing. Printable keys belong to the native search field.
    fn menu_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = &e.keystroke;
        if k.modifiers.alt && k.key == "f4" {
            // Let Windows send a close request through the normal unsaved-work guard.
            return false;
        }
        let ctrl = k.modifiers.control || k.modifiers.platform;
        if ctrl && k.modifiers.shift && k.key == "p" {
            self.show_menu(Group::Search, w, cx);
        } else if let Some(group) = self.menus().popup {
            let menus = self.menus();
            menus.hover = None;
            let child = menus.child;
            let picker = child == Some(Branch::Appearance);
            match k.key.as_str() {
                "escape" if child.is_none() || menus.direct => self.close_menu(w, cx),
                "left" | "right" if group == Group::Search && child.is_none() => return true,
                "escape" | "left" if child.is_some() => self.back(w, cx),
                "," if ctrl && picker => self.close_menu(w, cx),
                "t" if ctrl && k.modifiers.shift && picker => {
                    theme::toggle();
                    cx.notify();
                }
                "up" | "down" | "enter" | "right" if picker => {
                    let level = &mut menus.nested;
                    if k.key == "enter" {
                        theme::apply_picker(level.cursor);
                    } else {
                        level.step(k.key == "up", theme::PICKER_ITEMS, |_| true);
                    }
                    cx.notify();
                }
                "up" | "down" | "enter" | "right" => {
                    let items = match child {
                        Some(branch) => self.children(group, branch),
                        None => self.filtered(group, cx),
                    };
                    let menus = self.menus();
                    let level = if child.is_some() {
                        &mut menus.nested
                    } else {
                        &mut menus.root
                    };
                    if k.key == "enter" || k.key == "right" {
                        let i = level.cursor;
                        if let Some(item) = items.get(i)
                            && item.enabled
                            && (k.key == "enter" || item.opens().is_some())
                        {
                            self.activate(i, item.action.clone(), true, w, cx);
                        }
                    } else {
                        level.step(k.key == "up", items.len(), |i| items[i].enabled);
                        cx.notify();
                    }
                }
                _ if group == Group::Search && child.is_none() => return true,
                _ => {}
            }
        } else {
            return false;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    fn shortcut(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = shortcut(&e.keystroke) else {
            return false;
        };
        let Some(item) = self
            .registry()
            .into_iter()
            .find(|r| r.key.eq_ignore_ascii_case(&key))
        else {
            return false;
        };
        if item.enabled {
            self.execute(item.action, w, cx)
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    fn menubar(&mut self, cx: &mut Context<Self>) -> Div {
        use Group::*;
        let active = self.menus().popup;
        let p = palette();
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(HEIGHT))
            .px(px(8.))
            .bg(rgb(p.panel))
            .border_b_1()
            .border_color(rgb(p.border))
            .whitespace_nowrap();
        for group in Group::BAR {
            let mode = group == Session;
            bar = bar.child(
                div()
                    .id(("command-menu", group as usize))
                    .w(px(group.width()))
                    .h(px(27.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(7.))
                    .flex_none()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(p.track)))
                    .when(active == Some(group), |d| {
                        d.bg(rgb(accent().tint)).text_color(rgb(accent().color))
                    })
                    .when(mode, |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .child(icons::app_icon(21.))
                    })
                    .child(Self::group_name(group))
                    .when(mode, |d| d.child(icon(Icon::Down, p.muted, 13.)))
                    .on_click(cx.listener(move |v, _, w, cx| v.show_menu(group, w, cx))),
            );
        }
        bar.when(self.has_tree(), |d| {
            d.child(
                div()
                    .id("back-to-folders")
                    .cursor_pointer()
                    .flex()
                    .gap(px(5.))
                    .items_center()
                    .px(px(6.))
                    .h(px(26.))
                    .rounded(px(5.))
                    .bg(rgb(accent().tint))
                    .text_color(rgb(accent().color))
                    .child(icon(Icon::CopyLeft, accent().color, 15.))
                    .child(tr("folders-folders"))
                    .tooltip(controls::tooltip(tr("folders-back-to-folders")))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.close_menu(w, cx);
                        v.execute(Action::Folders, w, cx);
                    })),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .id("search-commands")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(10.))
                .h(px(26.))
                .rounded(px(6.))
                .text_color(rgb(p.muted))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(accent().tint)).text_color(rgb(accent().color)))
                .child(Search.name(Self::MERGE))
                .when(!self.has_tree(), |d| {
                    d.child(div().text_size(px(11.)).child("Ctrl+Shift+P"))
                })
                .on_click(cx.listener(|v, _, w, cx| v.show_menu(Search, w, cx))),
        )
    }

    fn command_popup(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        popup::render(self, w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Keystroke, shortcut};

    #[test]
    fn shortcut_aliases_share_the_primary_action() {
        for (alias, primary) in [
            ("ctrl-shift-z", "Ctrl+Y"),
            ("alt-z", "Ctrl+Shift+W"),
            ("alt-shift-right", "Alt+Shift+→"),
            ("alt-left", "Alt+←"),
            ("ctrl-alt-s", "Ctrl+Alt+S"),
            ("ctrl-=", "Ctrl++"),
            ("f5", "Ctrl+R"),
            ("f9", "F9"),
            ("shift-f3", "Shift+F7"),
        ] {
            let key = Keystroke::parse(alias).unwrap();
            assert!(
                shortcut(&key).unwrap().eq_ignore_ascii_case(primary),
                "{alias}"
            );
        }
        assert!(shortcut(&Keystroke::parse("down").unwrap()).is_none());
    }
}
