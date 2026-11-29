use coding_crew_core::store::{DATA_DIR, WORK_DIR};
use coding_crew_core::{Item, ItemError, ItemKind, ItemStatus, Store, StoreError, Task, TaskKind};
use std::path::PathBuf;

/// A store inside a scratch project. The store's lock sits beside `work/`, so
/// the work folder must not be the bare scratch folder: that would lock a file
/// in the shared temp dir. Returns the project folder, for cleanup.
fn temp_store(name: &str) -> (Store, PathBuf) {
    let dir = std::env::temp_dir().join(format!("coding-crew-items-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    let work = dir.join(DATA_DIR).join(WORK_DIR);
    std::fs::create_dir_all(&work).expect("a work folder");
    (Store::new(work), dir)
}

#[test]
fn an_idea_may_not_be_promoted() {
    let mut item = Item::new("ITM01", "Maybe a lorem thing");
    assert_eq!(item.kind, ItemKind::Idea);
    assert!(!item.is_small_task());

    let error = item
        .promote("TSK01")
        .expect_err("an idea is not promotable");
    assert!(matches!(error, ItemError::NotPromotable(ItemKind::Idea)));
    assert!(
        error
            .to_string()
            .contains("shape it into a small task first")
    );
    assert_eq!(item.status, ItemStatus::Open, "a refusal changes nothing");
}

#[test]
fn shaping_keeps_the_id() {
    let mut item = Item::new("ITM01", "Maybe a lorem thing");
    item.shape(ItemKind::Bug, vec!["the lorem pane".to_string()])
        .expect("shaping an idea");

    assert_eq!(item.id, "ITM01");
    assert_eq!(item.kind, ItemKind::Bug);
    assert!(item.is_small_task());
    assert_eq!(item.scope, vec!["the lorem pane".to_string()]);
}

#[test]
fn promotion_makes_a_small_task_with_one_criterion() {
    let mut item = Item::new("ITM01", "Fix the lorem pane");
    item.shape(ItemKind::Bug, vec!["the lorem pane".to_string()])
        .unwrap();

    let task = item.promote("TSK01").expect("a small task is promotable");

    assert_eq!(task.id, "TSK01");
    assert_eq!(task.kind, TaskKind::Bug);
    assert_eq!(task.promoted_from.as_deref(), Some("ITM01"));
    assert_eq!(task.status, coding_crew_core::Status::Draft);
    assert_eq!(task.acceptance_criteria.len(), 1);
    assert_eq!(
        task.acceptance_criteria[0].description,
        "Fix the lorem pane"
    );
    assert_eq!(task.scope.in_scope, vec!["the lorem pane".to_string()]);
    assert!(task.is_small_task());

    assert_eq!(item.status, ItemStatus::Promoted);
    assert_eq!(item.promoted_to.as_deref(), Some("TSK01"));
}

#[test]
fn a_settled_item_is_settled() {
    let mut item = Item::new("ITM01", "Fix the lorem pane");
    item.shape(ItemKind::Feature, vec![]).unwrap();
    item.dismiss("not worth it").unwrap();

    assert_eq!(item.status, ItemStatus::Dismissed);
    assert_eq!(item.dismissed_reason, "not worth it");
    assert!(item.promote("TSK01").is_err());
    assert!(item.dismiss("again").is_err());
}

#[test]
fn the_store_keeps_items_and_tasks_apart() {
    let (store, dir) = temp_store("store");

    store.create("A task").unwrap();
    store.create_item("An item").unwrap();

    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.list_items().unwrap().len(), 1);
    assert_eq!(store.next_id().unwrap(), "TSK02");
    assert_eq!(store.next_item_id().unwrap(), "ITM02");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn promotion_through_the_store_records_the_trail() {
    let (store, dir) = temp_store("promote");

    let mut item = store.create_item("Fix the lorem pane").unwrap();
    item.shape(ItemKind::Bug, vec![]).unwrap();
    store.lock().unwrap().save_item(&item).unwrap();

    let task = store.promote_item("ITM01").expect("promotion");

    assert_eq!(task.id, "TSK01");
    assert_eq!(task.promoted_from.as_deref(), Some("ITM01"));

    let stored = store.load_item("ITM01").unwrap();
    assert_eq!(stored.status, ItemStatus::Promoted);
    assert_eq!(stored.promoted_to.as_deref(), Some("TSK01"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_task_write_puts_the_item_back_as_it_was() {
    let (store, dir) = temp_store("promote-refused");

    let mut item = store.create_item("Fix the lorem pane").unwrap();
    item.shape(ItemKind::Bug, vec![]).unwrap();
    store.lock().unwrap().save_item(&item).unwrap();

    // A folder where the task's temporary file goes makes its write fail.
    let slug = Task::new("TSK01", "Fix the lorem pane").slug;
    let blocker = store.root().join(format!("TSK01-{slug}.json.tmp"));
    std::fs::create_dir_all(&blocker).unwrap();
    store
        .promote_item("ITM01")
        .expect_err("the task write is refused");

    let stored = store.load_item("ITM01").unwrap();
    assert_eq!(stored.status, ItemStatus::Open);
    assert_eq!(stored.promoted_to, None);

    // Once the obstacle is gone, the item promotes to the id it was refused.
    std::fs::remove_dir(&blocker).unwrap();
    let task = store.promote_item("ITM01").expect("promotion");
    assert_eq!(task.id, "TSK01");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_promotion_whose_restore_is_refused_too_names_both_causes() {
    let (store, dir) = temp_store("promote-stranded");

    let mut item = store.create_item("Fix the lorem pane").unwrap();
    item.shape(ItemKind::Bug, vec![]).unwrap();
    store.lock().unwrap().save_item(&item).unwrap();

    // The task is refused: its revision is stale. The restore is refused too:
    // the item holds a schema version this writer does not know.
    let was = Item {
        schema_version: 99,
        ..item.clone()
    };
    let mut promoted = item.clone();
    let mut task = promoted.promote("TSK01").unwrap();
    task.revision = 3;
    let error = store
        .lock()
        .unwrap()
        .save_promotion(&promoted, &was, &mut task)
        .expect_err("the promotion is refused");

    let item_file = store.root().join(format!("ITM01-{}.json", item.slug));
    assert!(
        matches!(
            &error,
            StoreError::PromotionStranded { item: path, task: id, .. }
                if path == &item_file && id == "TSK01"
        ),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(message.contains("TSK01"), "{message}");
    assert!(message.contains("schema_version 99"), "{message}");

    // The item names the task that was never written: the state is reported,
    // not hidden.
    let stored = store.load_item("ITM01").unwrap();
    assert_eq!(stored.promoted_to.as_deref(), Some("TSK01"));
    assert!(store.load("TSK01").is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_promotion_whose_task_file_is_on_disk_keeps_the_item_promoted() {
    let (store, dir) = temp_store("promote-landed");

    let mut item = store.create_item("Fix the lorem pane").unwrap();
    item.shape(ItemKind::Bug, vec![]).unwrap();
    store.lock().unwrap().save_item(&item).unwrap();

    // A task file already holds TSK01, so the promotion's task write is
    // refused as stale. The item must not go back to open: the task exists.
    let mut existing = Task::new("TSK01", "Fix the lorem pane");
    store.lock().unwrap().save(&mut existing).unwrap();
    let mut promoted = item.clone();
    let mut task = promoted.promote("TSK01").unwrap();
    let error = store
        .lock()
        .unwrap()
        .save_promotion(&promoted, &item, &mut task)
        .expect_err("the promotion is refused");
    assert!(matches!(error, StoreError::Revision { .. }), "{error:?}");

    let stored = store.load_item("ITM01").unwrap();
    assert_eq!(stored.status, ItemStatus::Promoted);
    assert_eq!(stored.promoted_to.as_deref(), Some("TSK01"));

    let _ = std::fs::remove_dir_all(&dir);
}
