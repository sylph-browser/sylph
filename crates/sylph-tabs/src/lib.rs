//! Where each tab sits in the sidebar: the essentials grid at the top, a folder,
//! or the loose list below. Tabs are referred to by id; the browser keeps the
//! webviews and asks this crate for the order.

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
}

/// Tab order. Within one place, tabs are shown in the order they appear in
/// `entries`. Places are shown as essentials, then each folder in `folders`
/// order, then loose tabs. A folder disappears when its last tab leaves.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    entries: Vec<(u64, Place)>,
    folders: Vec<Folder>,
    next_folder: u64,
}

impl Strip {
    pub fn new() -> Strip {
        Strip::default()
    }

    pub fn place(&self, tab: u64) -> Option<Place> {
        self.entries.iter().find(|(id, _)| *id == tab).map(|e| e.1)
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn tabs_in(&self, place: Place) -> Vec<u64> {
        self.entries
            .iter()
            .filter(|(_, p)| *p == place)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Every tab in display order, including tabs in closed folders.
    pub fn order(&self) -> Vec<u64> {
        let mut order = self.tabs_in(Place::Essentials);
        for folder in &self.folders {
            order.extend(self.tabs_in(Place::Folder(folder.id)));
        }
        order.extend(self.tabs_in(Place::Loose));
        order
    }

    /// Adds a tab. A tab opened from a loose or foldered tab goes right after
    /// it, in the same place; anything else goes to the end of the loose list.
    pub fn add(&mut self, tab: u64, opener: Option<u64>) {
        if self.place(tab).is_some() {
            return;
        }
        let next_to = opener.and_then(|o| {
            let index = self.index(o)?;
            match self.entries[index].1 {
                Place::Essentials => None,
                place => Some((index + 1, place)),
            }
        });
        match next_to {
            Some((index, place)) => self.entries.insert(index, (tab, place)),
            None => self.entries.push((tab, Place::Loose)),
        }
    }

    pub fn remove(&mut self, tab: u64) -> bool {
        let Some(index) = self.index(tab) else {
            return false;
        };
        self.entries.remove(index);
        self.prune();
        true
    }

    /// Moves a tab into `place`, in front of `before` if that tab is in the same
    /// place, otherwise to the end of it.
    pub fn move_tab(&mut self, tab: u64, place: Place, before: Option<u64>) -> bool {
        if before == Some(tab) || !self.is_valid(place) {
            return false;
        }
        let Some(from) = self.index(tab) else {
            return false;
        };
        self.entries.remove(from);
        let at = before
            .and_then(|b| self.index(b))
            .filter(|&i| self.entries[i].1 == place)
            .or_else(|| {
                self.entries
                    .iter()
                    .rposition(|(_, p)| *p == place)
                    .map(|i| i + 1)
            })
            .unwrap_or(self.entries.len());
        self.entries.insert(at, (tab, place));
        self.prune();
        true
    }

    pub fn pin(&mut self, tab: u64) -> bool {
        self.move_tab(tab, Place::Essentials, None)
    }

    /// Takes a tab out of the essentials and puts it at the top of the loose list.
    pub fn unpin(&mut self, tab: u64) -> bool {
        if self.place(tab) != Some(Place::Essentials) {
            return false;
        }
        let first = self.tabs_in(Place::Loose).first().copied();
        self.move_tab(tab, Place::Loose, first)
    }

    /// Creates a folder holding `tab`, placed after the folder the tab was in,
    /// or last.
    pub fn new_folder(&mut self, name: &str, tab: u64) -> Option<u64> {
        let from = self.place(tab)?;
        self.next_folder += 1;
        let id = self.next_folder;
        let name = name.trim();
        let folder = Folder {
            id,
            name: if name.is_empty() { "Folder" } else { name }.to_owned(),
            open: true,
        };
        let at = match from {
            Place::Folder(f) => self
                .folders
                .iter()
                .position(|x| x.id == f)
                .map_or(self.folders.len(), |i| i + 1),
            _ => self.folders.len(),
        };
        self.folders.insert(at, folder);
        self.move_tab(tab, Place::Folder(id), None);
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

    /// Removes a folder; its tabs go to the top of the loose list, in order.
    pub fn remove_folder(&mut self, id: u64) -> bool {
        let Some(at) = self.folders.iter().position(|f| f.id == id) else {
            return false;
        };
        self.folders.remove(at);
        let place = Place::Folder(id);
        let freed = self.tabs_in(place);
        self.entries.retain(|(_, p)| *p != place);
        let start = self
            .entries
            .iter()
            .position(|(_, p)| *p == Place::Loose)
            .unwrap_or(self.entries.len());
        for (offset, tab) in freed.into_iter().enumerate() {
            self.entries.insert(start + offset, (tab, Place::Loose));
        }
        true
    }

    fn index(&self, tab: u64) -> Option<usize> {
        self.entries.iter().position(|(id, _)| *id == tab)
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
            .retain(|f| entries.iter().any(|(_, p)| *p == Place::Folder(f.id)));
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
}
