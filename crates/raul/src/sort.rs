//! The order each tab keeps its rows in.
//!
//! The order each tab keeps its rows in, as the comparators and the tree's
//! branches read it.

use std::cmp::Ordering;

use coding_crew_core::store::by_number;

use crate::path::Branch;
use crate::tabs::Tab;

/// The order a tab puts its rows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// The Overview is a summary, not a list: it has no order.
    None,
    /// The longest wait first, then the id.
    LongestWait,
    /// The claimable tasks in dependency order, then the waiting branches.
    Dependency,
    /// The id, ascending.
    Id,
    /// The file's own order: its sections, top to bottom.
    File,
    /// The Tasks tab's order, which the window holds for the session.
    Tasks,
    /// The Backlog tab's order, which the window holds for the session.
    Backlog,
}

impl Sort {
    /// The comparator of the longest-wait order: the longest wait first,
    /// and the id when two waits are equal.
    ///
    /// The order is asserted, not assumed: a release build that is handed
    /// another `Sort` stops here instead of sorting another way.
    pub fn compare_waits(self, one: (i64, &str), other: (i64, &str)) -> Ordering {
        assert_eq!(
            self,
            Sort::LongestWait,
            "compare_waits is not the longest-wait order"
        );
        other.0.cmp(&one.0).then_with(|| by_number(one.1, other.1))
    }

    /// The comparator of the id order.
    ///
    /// The order is asserted, not assumed: a release build that is handed
    /// another `Sort` stops here instead of sorting another way.
    #[cfg(test)]
    pub fn compare_ids(self, one: &str, other: &str) -> Ordering {
        assert_eq!(self, Sort::Id, "compare_ids is not the id order");
        by_number(one, other)
    }

    /// The branches of a tree tab, in the order the tab draws them.
    pub fn branches(self) -> &'static [Branch] {
        match self {
            Sort::Dependency => &Branch::ALL,
            _ => &[],
        }
    }
}

impl Tab {
    /// The order this tab keeps its rows in.
    pub fn sort(self) -> Sort {
        match self {
            Tab::Overview => Sort::None,
            Tab::NeedsYou => Sort::LongestWait,
            Tab::Path => Sort::Dependency,
            Tab::Tasks => Sort::Tasks,
            Tab::Backlog => Sort::Backlog,
            Tab::Batches => Sort::Id,
            Tab::Settings => Sort::File,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_names_the_order_it_keeps() {
        assert_eq!(Tab::Overview.sort(), Sort::None);
        assert_eq!(Tab::NeedsYou.sort(), Sort::LongestWait);
        assert_eq!(Tab::Path.sort(), Sort::Dependency);
        assert_eq!(Tab::Tasks.sort(), Sort::Tasks);
        assert_eq!(Tab::Backlog.sort(), Sort::Backlog);
        assert_eq!(Tab::Batches.sort(), Sort::Id);
        assert_eq!(Tab::Settings.sort(), Sort::File);
    }

    #[test]
    fn the_path_order_is_the_branch_order_the_tree_draws() {
        assert_eq!(Tab::Path.sort().branches(), &Branch::ALL);
        // The other sorts have no branches; a tab that gains one says so.
        for tab in [
            Tab::Overview,
            Tab::NeedsYou,
            Tab::Tasks,
            Tab::Backlog,
            Tab::Batches,
            Tab::Settings,
        ] {
            assert!(tab.sort().branches().is_empty(), "{tab:?}");
        }
    }

    #[test]
    fn the_comparators_sort_the_way_their_order_says() {
        // The longest wait first, then the id.
        let sort = Tab::NeedsYou.sort();
        let mut rows = [("TSK02", 10i64), ("TSK01", 10), ("TSK03", 20)];
        rows.sort_by(|one, other| sort.compare_waits((one.1, one.0), (other.1, other.0)));
        assert_eq!(rows, [("TSK03", 20), ("TSK01", 10), ("TSK02", 10)]);
        // The id, ascending.
        let sort = Tab::Batches.sort();
        let mut ids = ["ITM02", "ITM01", "TSK27"];
        ids.sort_by(|one, other| sort.compare_ids(one, other));
        assert_eq!(ids, ["ITM01", "ITM02", "TSK27"]);
    }

    #[test]
    fn the_id_comparator_counts_numbers_by_value() {
        let sort = Tab::Batches.sort();
        let mut ids = vec!["TSK100", "TSK11", "TSK10", "TSK09"];
        ids.sort_by(|one, other| sort.compare_ids(one, other));
        assert_eq!(ids, ["TSK09", "TSK10", "TSK11", "TSK100"]);
    }

    #[test]
    #[should_panic(expected = "compare_ids is not the id order")]
    fn the_id_comparator_refuses_another_sort() {
        // The order is a real assertion, not a debug one: a release build
        // stops here instead of mis-sorting in silence.
        Tab::Settings.sort().compare_ids("ITM01", "ITM02");
    }

    #[test]
    #[should_panic(expected = "compare_waits is not the longest-wait order")]
    fn the_wait_comparator_refuses_another_sort() {
        Tab::Backlog
            .sort()
            .compare_waits((1, "TSK01"), (2, "TSK02"));
    }
}
