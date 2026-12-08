//! Where each tab sits in the sidebar: the essentials grid at the top, a folder,
//! or the loose list below. Folders and loose tabs belong to a workspace and
//! only the active workspace's are shown; essentials are shared by all of them.
//! Tabs are referred to by id; the browser keeps the webviews and asks this
//! crate for the order.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Essentials,
    Folder(u64),
    Loose,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub open: bool,
    pub workspace: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    /// Name of one of the shell's workspace icons.
    pub icon: String,
    /// `#rrggbb`.
    pub accent: String,
}

/// Icons and accents handed out to new workspaces, in turn.
pub const ICONS: &[&str] = &[
    "home",
    "briefcase",
    "code",
    "book",
    "star",
    "leaf",
    "music",
    "game",
];
pub const ACCENTS: &[&str] = &[
    "#5A5BE0", "#0E8A5F", "#D9480F", "#C2255C", "#1971C2", "#0C8599",
];

/// Tabs shown side by side, left to right. Selecting any of them shows all.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub id: u64,
    pub tabs: Vec<u64>,
    /// Each pane's share of the width, in `tabs` order; they add up to one.
    pub sizes: Vec<f32>,
}

/// The most panes one split holds.
pub const MAX_PANES: usize = 4;

/// The narrowest share of the width a pane can be resized to.
pub const MIN_PANE: f32 = 0.1;

#[derive(Clone, Debug)]
struct Entry {
    tab: u64,
    place: Place,
    /// Meaningless for essentials, which show in every workspace.
    workspace: u64,
}

/// Tab order. Within one place, tabs are shown in the order they appear in
/// `entries`. Places are shown as essentials, then each of the active
/// workspace's folders in `folders` order, then its loose tabs. A folder
/// disappears when its last tab leaves. There is always at least one workspace.
#[derive(Clone, Debug)]
pub struct Strip {
    entries: Vec<Entry>,
    folders: Vec<Folder>,
    workspaces: Vec<Workspace>,
    splits: Vec<Split>,
    active: u64,
    /// The tab last shown in each workspace.
    recent: Vec<(u64, u64)>,
    next_folder: u64,
    next_workspace: u64,
    next_split: u64,
}

impl Default for Strip {
    fn default() -> Strip {
        Strip::new()
    }
}

impl Strip {
    pub fn new() -> Strip {
        let mut strip = Strip {
            entries: Vec::new(),
            folders: Vec::new(),
            workspaces: Vec::new(),
            splits: Vec::new(),
            active: 0,
            recent: Vec::new(),
            next_folder: 0,
            next_workspace: 0,
            next_split: 0,
        };
        strip.active = strip.add_workspace("Home", ICONS[0], ACCENTS[0]);
        strip
    }

    pub fn place(&self, tab: u64) -> Option<Place> {
        self.entry(tab).map(|e| e.place)
    }

    /// The workspace a tab belongs to; `None` for essentials and unknown tabs.
    pub fn workspace_of(&self, tab: u64) -> Option<u64> {
        self.entry(tab)
            .filter(|e| e.place != Place::Essentials)
            .map(|e| e.workspace)
    }

    /// Whether the tab shows in the active workspace.
    pub fn is_visible(&self, tab: u64) -> bool {
        self.entry(tab)
            .is_some_and(|e| e.place == Place::Essentials || e.workspace == self.active)
    }

    /// Every folder, in every workspace.
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// The active workspace's folders, in order.
    pub fn visible_folders(&self) -> Vec<&Folder> {
        self.folders
            .iter()
            .filter(|f| f.workspace == self.active)
            .collect()
    }

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// Tabs in `place`; for loose tabs, those of the active workspace.
    pub fn tabs_in(&self, place: Place) -> Vec<u64> {
        self.tabs_in_workspace(place, self.active)
    }

    /// The active workspace's tabs in display order, including tabs in closed
    /// folders, after the essentials.
    pub fn order(&self) -> Vec<u64> {
        self.order_of(self.active)
    }

    /// Adds a tab. A tab opened from a loose or foldered tab goes right after
    /// it, in the same place; anything else goes to the end of the active
    /// workspace's loose list.
    pub fn add(&mut self, tab: u64, opener: Option<u64>) {
        if self.place(tab).is_some() {
            return;
        }
        let next_to = opener.and_then(|o| {
            let index = self.index(o)?;
            let e = &self.entries[index];
            match e.place {
                Place::Essentials => None,
                place => Some((index + 1, place, e.workspace)),
            }
        });
        match next_to {
            Some((index, place, workspace)) => self.entries.insert(
                index,
                Entry {
                    tab,
                    place,
                    workspace,
                },
            ),
            None => self.entries.push(Entry {
                tab,
                place: Place::Loose,
                workspace: self.active,
            }),
        }
    }

    pub fn remove(&mut self, tab: u64) -> bool {
        let Some(index) = self.index(tab) else {
            return false;
        };
        self.entries.remove(index);
        self.recent.retain(|&(_, t)| t != tab);
        self.unsplit(tab);
        self.prune();
        true
    }

    /// Moves a tab into `place`, in front of `before` if that tab is in the same
    /// place, otherwise to the end of it. Loose means the active workspace's
    /// loose list.
    pub fn move_tab(&mut self, tab: u64, place: Place, before: Option<u64>) -> bool {
        let workspace = match place {
            Place::Folder(id) => match self.folder(id) {
                Some(folder) => folder.workspace,
                None => return false,
            },
            Place::Loose => self.active,
            Place::Essentials => match self.entry(tab) {
                Some(e) => e.workspace,
                None => return false,
            },
        };
        self.move_to(tab, place, workspace, before)
    }

    pub fn pin(&mut self, tab: u64) -> bool {
        self.move_tab(tab, Place::Essentials, None)
    }

    /// Takes a tab out of the essentials and puts it at the top of the active
    /// workspace's loose list.
    pub fn unpin(&mut self, tab: u64) -> bool {
        if self.place(tab) != Some(Place::Essentials) {
            return false;
        }
        let first = self.tabs_in(Place::Loose).first().copied();
        self.move_to(tab, Place::Loose, self.active, first)
    }

    /// Creates a folder holding `tab`, placed after the folder the tab was in,
    /// or last. A pinned tab brings the folder into the active workspace.
    pub fn new_folder(&mut self, name: &str, tab: u64) -> Option<u64> {
        let from = self.entry(tab)?;
        let (from_place, workspace) = match from.place {
            Place::Essentials => (Place::Essentials, self.active),
            place => (place, from.workspace),
        };
        self.next_folder += 1;
        let id = self.next_folder;
        let name = name.trim();
        let folder = Folder {
            id,
            name: if name.is_empty() { "Folder" } else { name }.to_owned(),
            open: true,
            workspace,
        };
        let at = match from_place {
            Place::Folder(f) => self
                .folders
                .iter()
                .position(|x| x.id == f)
                .map_or(self.folders.len(), |i| i + 1),
            _ => self.folders.len(),
        };
        self.folders.insert(at, folder);
        self.move_to(tab, Place::Folder(id), workspace, None);
        Some(id)
    }

    pub fn rename_folder(&mut self, id: u64, name: &str) -> bool {
        let name = name.trim();
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(folder) if !name.is_empty() => {
                folder.name = name.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn set_folder_open(&mut self, id: u64, open: bool) -> bool {
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(folder) => {
                folder.open = open;
                true
            }
            None => false,
        }
    }

    /// Removes a folder; its tabs go to the top of its workspace's loose list,
    /// in order.
    pub fn remove_folder(&mut self, id: u64) -> bool {
        let Some(at) = self.folders.iter().position(|f| f.id == id) else {
            return false;
        };
        let workspace = self.folders.remove(at).workspace;
        let place = Place::Folder(id);
        let freed: Vec<u64> = self
            .entries
            .iter()
            .filter(|e| e.place == place)
            .map(|e| e.tab)
            .collect();
        self.entries.retain(|e| e.place != place);
        let start = self
            .entries
            .iter()
            .position(|e| e.place == Place::Loose && e.workspace == workspace)
            .unwrap_or(self.entries.len());
        for (offset, tab) in freed.into_iter().enumerate() {
            self.entries.insert(
                start + offset,
                Entry {
                    tab,
                    place: Place::Loose,
                    workspace,
                },
            );
        }
        true
    }

    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    pub fn workspace(&self, id: u64) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    pub fn active_workspace(&self) -> u64 {
        self.active
    }

    /// Adds a workspace at the end without switching to it. An empty name
    /// becomes "Workspace <n>".
    pub fn add_workspace(&mut self, name: &str, icon: &str, accent: &str) -> u64 {
        self.next_workspace += 1;
        let id = self.next_workspace;
        let name = name.trim();
        let name = if name.is_empty() {
            format!("Workspace {}", self.workspaces.len() + 1)
        } else {
            name.to_owned()
        };
        self.workspaces.push(Workspace {
            id,
            name,
            icon: icon.to_owned(),
            accent: accent.to_owned(),
        });
        id
    }

    /// Adds a workspace with the next default name, icon and accent.
    pub fn new_workspace(&mut self) -> u64 {
        let n = self.workspaces.len();
        self.add_workspace("", ICONS[n % ICONS.len()], ACCENTS[n % ACCENTS.len()])
    }

    pub fn switch_workspace(&mut self, id: u64) -> bool {
        if id == self.active || self.workspace(id).is_none() {
            return false;
        }
        self.active = id;
        true
    }

    pub fn rename_workspace(&mut self, id: u64, name: &str) -> bool {
        let name = name.trim();
        match self.workspace_mut(id) {
            Some(w) if !name.is_empty() && w.name != name => {
                w.name = name.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn set_workspace_icon(&mut self, id: u64, icon: &str) -> bool {
        match self.workspace_mut(id) {
            Some(w) if w.icon != icon => {
                w.icon = icon.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn set_workspace_accent(&mut self, id: u64, accent: &str) -> bool {
        match self.workspace_mut(id) {
            Some(w) if w.accent != accent => {
                w.accent = accent.to_owned();
                true
            }
            _ => false,
        }
    }

    /// Removes a workspace. Its folders and tabs move to the workspace before
    /// it (or after it, for the first), which also becomes active if the
    /// removed one was. The last workspace cannot be removed.
    pub fn remove_workspace(&mut self, id: u64) -> bool {
        if self.workspaces.len() < 2 {
            return false;
        }
        let Some(at) = self.workspaces.iter().position(|w| w.id == id) else {
            return false;
        };
        self.workspaces.remove(at);
        let heir = self.workspaces[at.saturating_sub(1)].id;
        for folder in self.folders.iter_mut().filter(|f| f.workspace == id) {
            folder.workspace = heir;
        }
        // Moved tabs keep their order and land after the heir's own.
        let (mut moved, kept): (Vec<Entry>, Vec<Entry>) = self
            .entries
            .drain(..)
            .partition(|e| e.workspace == id && e.place != Place::Essentials);
        self.entries = kept;
        for entry in self.entries.iter_mut().filter(|e| e.workspace == id) {
            entry.workspace = heir;
        }
        for entry in &mut moved {
            entry.workspace = heir;
        }
        self.entries.extend(moved);
        self.recent.retain(|&(w, _)| w != id);
        if self.active == id {
            self.active = heir;
        }
        true
    }

    /// Moves a tab to the end of another workspace's loose list.
    pub fn move_to_workspace(&mut self, tab: u64, workspace: u64) -> bool {
        if self.workspace(workspace).is_none() || self.workspace_of(tab) == Some(workspace) {
            return false;
        }
        self.unsplit(tab);
        self.move_to(tab, Place::Loose, workspace, None)
    }

    pub fn splits(&self) -> &[Split] {
        &self.splits
    }

    /// The split showing `tab`, if any.
    pub fn split_of(&self, tab: u64) -> Option<&Split> {
        self.splits.iter().find(|s| s.tabs.contains(&tab))
    }

    /// Shows `with` next to `tab`: in `tab`'s split, right after it, or in a new
    /// split of the two. `with` leaves any split it was in and moves next to
    /// `tab` in the sidebar. The panes share the width evenly afterwards.
    /// Returns the split's id.
    pub fn split(&mut self, tab: u64, with: u64) -> Option<u64> {
        if tab == with || self.entry(tab).is_none() || self.entry(with).is_none() {
            return None;
        }
        if self
            .split_of(tab)
            .is_some_and(|s| s.tabs.len() >= MAX_PANES)
        {
            return None;
        }
        self.unsplit(with);
        let id = match self.splits.iter_mut().find(|s| s.tabs.contains(&tab)) {
            Some(split) => {
                let at = split
                    .tabs
                    .iter()
                    .position(|&t| t == tab)
                    .map_or(0, |i| i + 1);
                split.tabs.insert(at, with);
                split.sizes = even(split.tabs.len());
                split.id
            }
            None => {
                self.next_split += 1;
                self.splits.push(Split {
                    id: self.next_split,
                    tabs: vec![tab, with],
                    sizes: even(2),
                });
                self.next_split
            }
        };
        self.place_after(with, tab);
        Some(id)
    }

    /// Takes `tab` out of its split. A split left with one tab goes away; the
    /// others keep their relative sizes.
    pub fn unsplit(&mut self, tab: u64) -> bool {
        let Some(at) = self.splits.iter().position(|s| s.tabs.contains(&tab)) else {
            return false;
        };
        let split = &mut self.splits[at];
        if let Some(i) = split.tabs.iter().position(|&t| t == tab) {
            split.tabs.remove(i);
            split.sizes.remove(i);
        }
        if split.tabs.len() < 2 {
            self.splits.remove(at);
        } else {
            split.sizes = normalised(&split.sizes);
        }
        true
    }

    /// Sets a split's pane sizes. They are scaled to add up to one, and no pane
    /// gets narrower than [`MIN_PANE`].
    pub fn resize_split(&mut self, id: u64, sizes: &[f32]) -> bool {
        let Some(split) = self.splits.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        if sizes.len() != split.tabs.len() || sizes.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return false;
        }
        let clamped: Vec<f32> = normalised(sizes).iter().map(|s| s.max(MIN_PANE)).collect();
        split.sizes = normalised(&clamped);
        true
    }

    /// Notes that `tab` is the one shown, for when its workspace is shown again.
    pub fn focus(&mut self, tab: u64) {
        let Some(entry) = self.entry(tab) else {
            return;
        };
        let workspace = match entry.place {
            Place::Essentials => self.active,
            _ => entry.workspace,
        };
        self.recent.retain(|&(w, _)| w != workspace);
        self.recent.push((workspace, tab));
    }

    /// The tab to show when switching to `workspace`: the one last shown there,
    /// or its first tab outside the essentials. `None` if it has no tabs.
    pub fn shown_tab(&self, workspace: u64) -> Option<u64> {
        let order = self.order_of(workspace);
        self.recent
            .iter()
            .find(|&&(w, _)| w == workspace)
            .map(|&(_, tab)| tab)
            .filter(|tab| order.contains(tab))
            .or_else(|| {
                order
                    .into_iter()
                    .find(|&tab| self.place(tab) != Some(Place::Essentials))
            })
    }

    fn tabs_in_workspace(&self, place: Place, workspace: u64) -> Vec<u64> {
        self.entries
            .iter()
            .filter(|e| e.place == place && (place != Place::Loose || e.workspace == workspace))
            .map(|e| e.tab)
            .collect()
    }

    fn order_of(&self, workspace: u64) -> Vec<u64> {
        let mut order = self.tabs_in_workspace(Place::Essentials, workspace);
        for folder in self.folders.iter().filter(|f| f.workspace == workspace) {
            order.extend(self.tabs_in_workspace(Place::Folder(folder.id), workspace));
        }
        order.extend(self.tabs_in_workspace(Place::Loose, workspace));
        order
    }

    fn move_to(&mut self, tab: u64, place: Place, workspace: u64, before: Option<u64>) -> bool {
        if before == Some(tab) || !self.is_valid(place) {
            return false;
        }
        let Some(from) = self.index(tab) else {
            return false;
        };
        self.entries.remove(from);
        let same =
            |e: &Entry| e.place == place && (place != Place::Loose || e.workspace == workspace);
        let at = before
            .and_then(|b| self.index(b))
            .filter(|&i| same(&self.entries[i]))
            .or_else(|| self.entries.iter().rposition(same).map(|i| i + 1))
            .unwrap_or(self.entries.len());
        self.entries.insert(
            at,
            Entry {
                tab,
                place,
                workspace,
            },
        );
        self.prune();
        true
    }

    /// Moves `tab` right after `anchor`, into the same place and workspace.
    fn place_after(&mut self, tab: u64, anchor: u64) {
        let Some(from) = self.index(tab) else { return };
        let moved = self.entries.remove(from);
        let Some(at) = self.index(anchor) else {
            self.entries.insert(from, moved);
            return;
        };
        let anchor = &self.entries[at];
        let entry = Entry {
            tab: moved.tab,
            place: anchor.place,
            workspace: anchor.workspace,
        };
        self.entries.insert(at + 1, entry);
        self.prune();
    }

    fn entry(&self, tab: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.tab == tab)
    }

    fn workspace_mut(&mut self, id: u64) -> Option<&mut Workspace> {
        self.workspaces.iter_mut().find(|w| w.id == id)
    }

    fn index(&self, tab: u64) -> Option<usize> {
        self.entries.iter().position(|e| e.tab == tab)
    }

    fn is_valid(&self, place: Place) -> bool {
        match place {
            Place::Folder(id) => self.folder(id).is_some(),
            _ => true,
        }
    }

    fn prune(&mut self) {
        let entries = &self.entries;
        self.folders
            .retain(|f| entries.iter().any(|e| e.place == Place::Folder(f.id)));
    }
}

fn even(n: usize) -> Vec<f32> {
    vec![1.0 / n as f32; n]
}

fn normalised(sizes: &[f32]) -> Vec<f32> {
    let total: f32 = sizes.iter().sum();
    if total > 0.0 {
        sizes.iter().map(|s| s / total).collect()
    } else {
        even(sizes.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(tabs: &[u64]) -> Strip {
        let mut strip = Strip::new();
        for &tab in tabs {
            strip.add(tab, None);
        }
        strip
    }

    #[test]
    fn new_tabs_follow_their_opener() {
        let mut s = strip(&[1, 2, 3]);
        s.add(4, Some(1));
        assert_eq!(s.order(), [1, 4, 2, 3]);
        s.add(5, None);
        assert_eq!(s.order(), [1, 4, 2, 3, 5]);
        s.add(5, None);
        assert_eq!(s.order().len(), 5);
    }

    #[test]
    fn tabs_opened_from_essentials_go_loose() {
        let mut s = strip(&[1, 2]);
        s.pin(1);
        s.add(3, Some(1));
        assert_eq!(s.place(3), Some(Place::Loose));
        assert_eq!(s.order(), [1, 2, 3]);
    }

    #[test]
    fn pinning_moves_to_the_top() {
        let mut s = strip(&[1, 2, 3]);
        assert!(s.pin(3));
        assert!(s.pin(2));
        assert_eq!(s.order(), [3, 2, 1]);
        assert!(s.unpin(3));
        assert_eq!(s.order(), [2, 3, 1]);
        assert!(!s.unpin(1));
    }

    #[test]
    fn folders_sit_between_essentials_and_loose_tabs() {
        let mut s = strip(&[1, 2, 3, 4]);
        s.pin(4);
        let f = s.new_folder("  Servo  ", 3).unwrap();
        assert_eq!(s.folder(f).unwrap().name, "Servo");
        assert!(s.move_tab(1, Place::Folder(f), Some(3)));
        assert_eq!(s.order(), [4, 1, 3, 2]);
        assert_eq!(s.tabs_in(Place::Folder(f)), [1, 3]);
    }

    #[test]
    fn new_folder_gets_a_default_name_and_goes_after_its_source() {
        let mut s = strip(&[1, 2, 3]);
        let a = s.new_folder("A", 1).unwrap();
        let b = s.new_folder("B", 2).unwrap();
        s.move_tab(3, Place::Folder(a), None);
        let c = s.new_folder("", 3).unwrap();
        let names: Vec<&str> = s.folders().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["A", "Folder", "B"]);
        assert_eq!(s.folders()[1].id, c);
        assert_eq!(s.folders()[2].id, b);
    }

    #[test]
    fn empty_folders_disappear() {
        let mut s = strip(&[1, 2]);
        let f = s.new_folder("F", 1).unwrap();
        assert!(s.move_tab(1, Place::Loose, Some(2)));
        assert!(s.folder(f).is_none());
        assert_eq!(s.order(), [1, 2]);
        let g = s.new_folder("G", 2).unwrap();
        s.remove(2);
        assert!(s.folder(g).is_none());
    }

    #[test]
    fn removing_a_folder_frees_its_tabs_at_the_top() {
        let mut s = strip(&[1, 2, 3, 4]);
        let f = s.new_folder("F", 3).unwrap();
        s.move_tab(4, Place::Folder(f), None);
        assert!(s.remove_folder(f));
        assert_eq!(s.order(), [3, 4, 1, 2]);
        assert!(!s.remove_folder(f));
    }

    #[test]
    fn invalid_moves_are_refused() {
        let mut s = strip(&[1, 2]);
        assert!(!s.move_tab(1, Place::Folder(99), None));
        assert!(!s.move_tab(9, Place::Loose, None));
        assert!(!s.move_tab(1, Place::Loose, Some(1)));
        assert_eq!(s.order(), [1, 2]);
    }

    #[test]
    fn before_in_another_place_appends() {
        let mut s = strip(&[1, 2, 3]);
        s.pin(1);
        assert!(s.move_tab(3, Place::Loose, Some(1)));
        assert_eq!(s.order(), [1, 2, 3]);
        assert!(s.move_tab(3, Place::Loose, Some(2)));
        assert_eq!(s.order(), [1, 3, 2]);
    }

    #[test]
    fn folders_open_close_and_rename() {
        let mut s = strip(&[1]);
        let f = s.new_folder("F", 1).unwrap();
        assert!(s.set_folder_open(f, false));
        assert!(!s.folder(f).unwrap().open);
        assert!(s.rename_folder(f, "Work"));
        assert!(!s.rename_folder(f, "   "));
        assert_eq!(s.folder(f).unwrap().name, "Work");
        assert!(!s.set_folder_open(42, true));
    }

    #[test]
    fn workspaces_keep_their_own_tabs_and_share_essentials() {
        let mut s = strip(&[1, 2]);
        s.pin(1);
        let home = s.active_workspace();
        let work = s.new_workspace();
        assert_eq!(s.workspace(work).unwrap().name, "Workspace 2");
        assert!(s.switch_workspace(work));
        assert!(!s.switch_workspace(work));
        assert_eq!(s.order(), [1]);
        s.add(3, None);
        s.add(4, Some(3));
        assert_eq!(s.order(), [1, 3, 4]);
        assert!(s.is_visible(1) && s.is_visible(3) && !s.is_visible(2));
        assert_eq!(s.workspace_of(4), Some(work));
        assert_eq!(s.workspace_of(1), None);
        s.switch_workspace(home);
        assert_eq!(s.order(), [1, 2]);
    }

    #[test]
    fn folders_belong_to_a_workspace() {
        let mut s = strip(&[1, 2]);
        let f = s.new_folder("F", 1).unwrap();
        let work = s.new_workspace();
        s.switch_workspace(work);
        s.add(3, None);
        assert!(s.visible_folders().is_empty());
        assert!(s.move_tab(3, Place::Folder(f), None));
        assert_eq!(s.workspace_of(3), Some(s.folder(f).unwrap().workspace));
        assert_eq!(s.order(), Vec::<u64>::new());
    }

    #[test]
    fn shown_tab_remembers_the_last_one() {
        let mut s = strip(&[1, 2, 3]);
        let home = s.active_workspace();
        s.focus(2);
        let work = s.new_workspace();
        assert_eq!(s.shown_tab(work), None);
        s.switch_workspace(work);
        s.add(4, None);
        assert_eq!(s.shown_tab(work), Some(4));
        assert_eq!(s.shown_tab(home), Some(2));
        s.remove(2);
        assert_eq!(s.shown_tab(home), Some(1));
    }

    #[test]
    fn moving_a_tab_to_another_workspace() {
        let mut s = strip(&[1, 2]);
        let work = s.new_workspace();
        assert!(s.move_to_workspace(2, work));
        assert!(!s.move_to_workspace(2, work));
        assert!(!s.move_to_workspace(1, 99));
        assert_eq!(s.order(), [1]);
        s.switch_workspace(work);
        assert_eq!(s.order(), [2]);
    }

    #[test]
    fn removing_a_workspace_hands_its_tabs_on() {
        let mut s = strip(&[1, 2]);
        s.pin(1);
        let home = s.active_workspace();
        assert!(!s.remove_workspace(home));
        let work = s.new_workspace();
        s.switch_workspace(work);
        s.add(3, None);
        s.pin(3);
        s.add(4, None);
        let f = s.new_folder("F", 4).unwrap();
        assert!(s.remove_workspace(work));
        assert_eq!(s.active_workspace(), home);
        assert_eq!(s.workspaces().len(), 1);
        assert_eq!(s.folder(f).unwrap().workspace, home);
        assert_eq!(s.order(), [1, 3, 4, 2]);
    }

    #[test]
    fn workspaces_can_be_edited() {
        let mut s = Strip::new();
        let id = s.active_workspace();
        assert!(s.rename_workspace(id, " Work "));
        assert!(!s.rename_workspace(id, "Work"));
        assert!(!s.rename_workspace(id, ""));
        assert!(s.set_workspace_icon(id, "code"));
        assert!(s.set_workspace_accent(id, "#0E8A5F"));
        let w = s.workspace(id).unwrap();
        assert_eq!(
            (w.name.as_str(), w.icon.as_str(), w.accent.as_str()),
            ("Work", "code", "#0E8A5F")
        );
        assert!(!s.rename_workspace(99, "X"));
    }

    #[test]
    fn unpinning_lands_in_the_active_workspace() {
        let mut s = strip(&[1, 2]);
        s.pin(1);
        let work = s.new_workspace();
        s.switch_workspace(work);
        s.add(3, None);
        assert!(s.unpin(1));
        assert_eq!(s.order(), [1, 3]);
        assert_eq!(s.workspace_of(1), Some(work));
    }

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn splitting_puts_tabs_side_by_side() {
        let mut s = strip(&[1, 2, 3, 4]);
        let id = s.split(1, 3).unwrap();
        assert_eq!(s.split_of(3).unwrap().tabs, [1, 3]);
        assert_eq!(s.order(), [1, 3, 2, 4]);
        assert_eq!(s.split(3, 4), Some(id));
        assert_eq!(s.split_of(1).unwrap().tabs, [1, 3, 4]);
        assert!(close(&s.split_of(1).unwrap().sizes, &[1.0 / 3.0; 3]));
        assert_eq!(s.order(), [1, 3, 4, 2]);
        assert_eq!(s.split(1, 1), None);
        assert_eq!(s.split(1, 99), None);
        assert!(s.split_of(2).is_none());
    }

    #[test]
    fn splits_hold_at_most_four_tabs() {
        let mut s = strip(&[1, 2, 3, 4, 5]);
        s.split(1, 2);
        s.split(2, 3);
        s.split(3, 4);
        assert_eq!(s.split(4, 5), None);
        assert_eq!(s.split_of(1).unwrap().tabs.len(), MAX_PANES);
    }

    #[test]
    fn a_split_tab_follows_its_partner_into_folders_and_essentials() {
        let mut s = strip(&[1, 2, 3]);
        let f = s.new_folder("F", 2).unwrap();
        s.split(2, 3);
        assert_eq!(s.place(3), Some(Place::Folder(f)));
        s.pin(1);
        s.split(1, 2);
        assert_eq!(s.place(2), Some(Place::Essentials));
        assert_eq!(s.split_of(3), None);
        assert!(s.folder(f).is_some());
    }

    #[test]
    fn leaving_a_split() {
        let mut s = strip(&[1, 2, 3]);
        let id = s.split(1, 2).unwrap();
        s.split(2, 3);
        assert!(s.resize_split(id, &[2.0, 1.0, 1.0]));
        assert!(s.unsplit(2));
        assert!(close(
            &s.split_of(1).unwrap().sizes,
            &[2.0 / 3.0, 1.0 / 3.0]
        ));
        assert!(s.remove(3));
        assert!(s.splits().is_empty());
        assert!(!s.unsplit(1));
    }

    #[test]
    fn moving_to_another_workspace_leaves_the_split() {
        let mut s = strip(&[1, 2]);
        s.split(1, 2);
        let work = s.new_workspace();
        s.move_to_workspace(2, work);
        assert!(s.splits().is_empty());
    }

    #[test]
    fn resizing_a_split() {
        let mut s = strip(&[1, 2]);
        let id = s.split(1, 2).unwrap();
        assert!(s.resize_split(id, &[3.0, 1.0]));
        assert!(close(&s.split_of(1).unwrap().sizes, &[0.75, 0.25]));
        assert!(s.resize_split(id, &[1.0, 0.0001]));
        assert!(s.split_of(1).unwrap().sizes[1] >= MIN_PANE * 0.9);
        assert!(!s.resize_split(id, &[1.0]));
        assert!(!s.resize_split(id, &[1.0, f32::NAN]));
        assert!(!s.resize_split(id, &[1.0, -1.0]));
        assert!(!s.resize_split(99, &[1.0, 1.0]));
    }
}
