//! `tonka ls`: open items with their anchor counts, or closed items from
//! history.

use std::collections::{HashMap, HashSet};

use crate::history::{ClosedItem, ItemsHistory};
use crate::id::Id;
use crate::items::{Item, ItemsFile};
use crate::scan::Anchor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenItem {
    pub item: Item,
    pub anchors: usize,
}

/// Open items in file order, optionally only those in `area`.
pub fn open_items(
    items: Option<&ItemsFile>,
    anchors: &[Anchor],
    area: Option<&str>,
) -> Vec<OpenItem> {
    let mut counts: HashMap<&Id, usize> = HashMap::new();
    for anchor in anchors {
        *counts.entry(&anchor.id).or_default() += 1;
    }
    items
        .into_iter()
        .flat_map(|file| file.items())
        .map(|(_, item)| item)
        .filter(|item| area.is_none_or(|area| item.id.area() == area))
        .map(|item| OpenItem {
            item: item.clone(),
            anchors: counts.get(&item.id).copied().unwrap_or(0),
        })
        .collect()
}

/// Closed items sorted by ID, optionally only those in `area`.
pub fn closed_items(
    items: Option<&ItemsFile>,
    history: &ItemsHistory,
    area: Option<&str>,
) -> Vec<ClosedItem> {
    let open: HashSet<Id> = items
        .into_iter()
        .flat_map(|file| file.items())
        .map(|(_, item)| item.id.clone())
        .collect();
    history
        .closed_items(&open)
        .into_iter()
        .filter(|closed| area.is_none_or(|area| closed.item.id.area() == area))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::FileChange;

    fn anchor(id: &str) -> Anchor {
        Anchor {
            path: "a.ts".into(),
            line: 1,
            column: 1,
            kind: "TODO".into(),
            id: Id::parse(id).unwrap(),
            text: String::new(),
        }
    }

    #[test]
    fn counts_anchors_per_open_item() {
        let items = ItemsFile::parse("# tonka 1\nauth-7f3k  A\nauth-zzzz  B\nbill-2m9q  C\n");
        let anchors = [
            anchor("auth-7f3k"),
            anchor("auth-7f3k"),
            anchor("bill-2m9q"),
        ];
        let listed: Vec<_> = open_items(Some(&items), &anchors, None)
            .into_iter()
            .map(|o| format!("{} {}", o.item.id, o.anchors))
            .collect();
        assert_eq!(listed, ["auth-7f3k 2", "auth-zzzz 0", "bill-2m9q 1"]);

        let auth = open_items(Some(&items), &anchors, Some("auth"));
        assert_eq!(auth.len(), 2);
        assert!(open_items(None, &anchors, None).is_empty());
    }

    #[test]
    fn lists_closed_items_by_area() {
        let items = ItemsFile::parse("# tonka 1\nauth-7f3k  A\n");
        let history = ItemsHistory::from_changes(vec![FileChange {
            hash: "c1".into(),
            removed: vec![
                "auth-7f3k  A".into(),
                "bill-2m9q  B".into(),
                "auth-zzzz  C".into(),
            ],
            ..FileChange::default()
        }]);
        let ids = |area| -> Vec<String> {
            closed_items(Some(&items), &history, area)
                .into_iter()
                .map(|c| c.item.id.to_string())
                .collect()
        };
        assert_eq!(ids(None), ["auth-zzzz", "bill-2m9q"]);
        assert_eq!(ids(Some("bill")), ["bill-2m9q"]);
    }
}
