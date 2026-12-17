use scormcraft_core::schema::{Block, BlockKind, Course, Position, ShapeKind, Size, Slide};
use scormcraft_core::{Id, Validate};
use scormcraft_edit::{apply, locate, slide_with_fresh_ids, with_fresh_ids, EditError, History, Op, Parent};
use serde_json::json;

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn iid(n: u32) -> Id {
    Id::try_from(id(n)).unwrap()
}

fn course() -> Course {
    let shape = |n: u32| json!({ "id": id(n), "type": "shape", "shape": "rectangle",
        "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } });
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Edit" } },
        "scenes": [
            { "id": id(2), "name": "A", "slides": [
                { "id": id(3), "name": "One", "type": "content",
                  "blocks": [shape(10), { "id": id(11), "type": "group", "children": [shape(12)],
                                          "position": { "x": 0, "y": 0 }, "size": { "width": 50, "height": 50 } }],
                  "layers": [{ "id": id(20), "name": "L", "blocks": [shape(21)] }] },
                { "id": id(4), "name": "Two", "type": "content" }
            ]},
            { "id": id(5), "name": "B", "slides": [{ "id": id(6), "name": "Three", "type": "content" }] }
        ]
    }))
    .unwrap()
}

fn shape(n: u32) -> Block {
    let mut b = Block::new(Position { x: 5.0, y: 5.0 }, Size { width: 20.0, height: 20.0 },
        BlockKind::Shape { shape: ShapeKind::Star, icon_id: None, color: None });
    b.base.id = iid(n);
    b
}

/// Applying then undoing every op returns the original course exactly.
#[test]
fn every_op_inverts_exactly() {
    let original = course();
    let mut moved = shape(12);
    moved.base.position = Position { x: 99.0, y: 1.0 };
    let ops = vec![
        Op::InsertBlock { parent: Parent::Slide(iid(4)), index: 0, block: shape(30) },
        Op::InsertBlock { parent: Parent::Block(iid(11)), index: 1, block: shape(31) },
        Op::InsertBlock { parent: Parent::Layer(iid(20)), index: 0, block: shape(32) },
        Op::RemoveBlock { id: iid(12) },
        Op::MoveBlock { id: iid(10), parent: Parent::Block(iid(11)), index: 0 },
        Op::MoveBlock { id: iid(21), parent: Parent::Slide(iid(6)), index: 0 },
        Op::ReplaceBlock { block: moved },
        Op::RemoveSlide { id: iid(3) },
        Op::MoveSlide { id: iid(4), scene: iid(5), index: 1 },
        Op::MoveSlide { id: iid(3), scene: iid(2), index: 1 },
        Op::RenameScene { id: iid(2), name: "Renamed".into() },
        Op::RemoveScene { id: iid(5) },
        Op::Batch { ops: vec![
            Op::RenameScene { id: iid(5), name: "x".into() },
            Op::RemoveBlock { id: iid(21) },
        ]},
    ];
    for op in ops {
        let mut c = original.clone();
        let label = format!("{op:?}").chars().take(60).collect::<String>();
        let undo = apply(&mut c, op).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_ne!(c, original, "{label} changed nothing");
        let redo = apply(&mut c, undo).unwrap();
        assert_eq!(c, original, "{label} didn't invert");
        apply(&mut c, redo).unwrap();
        assert_ne!(c, original, "{label} redo");
    }
}

/// The ops `every_op_inverts_exactly` leaves out: scene and slide inserts,
/// slide replacement and every course-setting op.
#[test]
fn insert_replace_and_setting_ops_invert_exactly() {
    let original = course();
    let scene: scormcraft_core::schema::Scene = serde_json::from_value(json!({ "id": id(50), "name": "New",
        "slides": [{ "id": id(51), "name": "S", "type": "content" }] })).unwrap();
    let slide: scormcraft_core::schema::Slide =
        serde_json::from_value(json!({ "id": id(52), "name": "Inserted", "type": "content" })).unwrap();
    let replacement: scormcraft_core::schema::Slide =
        serde_json::from_value(json!({ "id": id(4), "name": "Two, replaced", "type": "content", "blocks": [
            { "id": id(53), "type": "shape", "shape": "circle", "position": { "x": 0, "y": 0 }, "size": { "width": 1, "height": 1 } }
        ] })).unwrap();
    let mut metadata = original.metadata.clone();
    metadata.title.0.insert(scormcraft_core::LocaleKey::try_from("en").unwrap(), "Retitled".into());
    let mut theme = original.theme.clone();
    theme.colors.primary = scormcraft_core::Color::hex("#123456");
    let mut navigation = original.navigation.clone();
    navigation.allow_skip = true;
    let mut scoring = original.scoring.clone();
    scoring.passing_score = 50.0;
    let variables = serde_json::from_value(json!([{ "id": id(54), "name": "v", "type": "boolean", "defaultValue": false }])).unwrap();
    let ops = vec![
        Op::InsertScene { index: 2, scene },
        Op::InsertSlide { scene: iid(5), index: 0, slide },
        Op::ReplaceSlide { slide: replacement },
        Op::SetMetadata { metadata },
        Op::SetTheme { theme },
        Op::SetFonts { fonts: serde_json::from_value(json!({ "a": { "id": id(55), "family": "Archivo", "source": "uploaded", "url": "media/a.woff2" } })).unwrap() },
        Op::SetStageSize { size: scormcraft_core::schema::StageSize { width: 800, height: 600 } },
        Op::SetNavigation { navigation },
        Op::SetScoring { scoring },
        Op::SetVariables { variables },
        Op::SetCompletion { completion: Some(Default::default()) },
        Op::SetPlayer { player: Some(Default::default()) },
    ];
    for op in ops {
        let mut c = original.clone();
        let label = format!("{op:?}").chars().take(60).collect::<String>();
        let undo = apply(&mut c, op).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_ne!(c, original, "{label} changed nothing");
        let redo = apply(&mut c, undo).unwrap();
        assert_eq!(c, original, "{label} didn't invert");
        apply(&mut c, redo).unwrap();
        assert_ne!(c, original, "{label} redo");
    }
}

/// Each op's error cases, beyond those in `invalid_edits_change_nothing`.
#[test]
fn every_op_rejects_bad_targets_and_indexes() {
    let original = course();
    let mut c = original.clone();
    let scene = |n: u32| serde_json::from_value::<scormcraft_core::schema::Scene>(json!({ "id": id(n), "name": "N", "slides": [] })).unwrap();
    let slide = |n: u32| serde_json::from_value::<scormcraft_core::schema::Slide>(json!({ "id": id(n), "name": "N", "type": "content" })).unwrap();
    let cases: Vec<(Op, EditError)> = vec![
        (Op::InsertScene { index: 3, scene: scene(60) }, EditError::BadIndex(3)),
        (Op::InsertScene { index: 0, scene: scene(3) }, EditError::DuplicateId(iid(3))),
        (Op::RemoveScene { id: iid(99) }, EditError::NotFound("scene", iid(99))),
        (Op::RenameScene { id: iid(99), name: "x".into() }, EditError::NotFound("scene", iid(99))),
        (Op::InsertSlide { scene: iid(99), index: 0, slide: slide(61) }, EditError::NotFound("scene", iid(99))),
        (Op::InsertSlide { scene: iid(2), index: 3, slide: slide(61) }, EditError::BadIndex(3)),
        (Op::InsertSlide { scene: iid(2), index: 0, slide: slide(10) }, EditError::DuplicateId(iid(10))),
        (Op::MoveSlide { id: iid(99), scene: iid(2), index: 0 }, EditError::NotFound("slide", iid(99))),
        (Op::MoveSlide { id: iid(3), scene: iid(99), index: 0 }, EditError::NotFound("scene", iid(99))),
        // Within one scene the slide's own place doesn't count.
        (Op::MoveSlide { id: iid(3), scene: iid(2), index: 2 }, EditError::BadIndex(2)),
        (Op::MoveSlide { id: iid(3), scene: iid(5), index: 2 }, EditError::BadIndex(2)),
        (Op::ReplaceSlide { slide: slide(99) }, EditError::NotFound("slide", iid(99))),
        (Op::InsertBlock { parent: Parent::Layer(iid(99)), index: 0, block: shape(62) }, EditError::NotFound("layer", iid(99))),
        (Op::InsertBlock { parent: Parent::Slide(iid(99)), index: 0, block: shape(62) }, EditError::NotFound("slide", iid(99))),
        (Op::InsertBlock { parent: Parent::Block(iid(99)), index: 0, block: shape(62) }, EditError::NotFound("block", iid(99))),
        (Op::RemoveBlock { id: iid(99) }, EditError::NotFound("block", iid(99))),
        (Op::MoveBlock { id: iid(99), parent: Parent::Slide(iid(3)), index: 0 }, EditError::NotFound("block", iid(99))),
        (Op::MoveBlock { id: iid(10), parent: Parent::Slide(iid(3)), index: 2 }, EditError::BadIndex(2)),
        (Op::MoveBlock { id: iid(10), parent: Parent::Slide(iid(4)), index: 1 }, EditError::BadIndex(1)),
        (Op::MoveBlock { id: iid(11), parent: Parent::Block(iid(11)), index: 0 }, EditError::Cycle),
        (Op::ReplaceBlock { block: shape(99) }, EditError::NotFound("block", iid(99))),
    ];
    for (op, want) in cases {
        let label = format!("{op:?}").chars().take(60).collect::<String>();
        assert_eq!(apply(&mut c, op), Err(want), "{label}");
        assert_eq!(c, original, "{label} changed the course");
    }
    // Replacing keeps the replaced entity's own ids but no one else's.
    let mut dup = shape(10);
    dup.kind = BlockKind::Group { children: vec![shape(21)] };
    assert_eq!(apply(&mut c, Op::ReplaceBlock { block: dup }), Err(EditError::DuplicateId(iid(21))));
    let mut same = shape(11);
    same.kind = BlockKind::Group { children: vec![shape(12)] };
    assert!(apply(&mut c, Op::ReplaceBlock { block: same }).is_ok());
}

#[test]
fn invalid_edits_change_nothing() {
    let original = course();
    let mut c = original.clone();
    assert_eq!(
        apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(4)), index: 0, block: shape(10) }),
        Err(EditError::DuplicateId(iid(10)))
    );
    assert_eq!(apply(&mut c, Op::MoveBlock { id: iid(11), parent: Parent::Block(iid(12)), index: 0 }), Err(EditError::Cycle));
    assert_eq!(apply(&mut c, Op::MoveBlock { id: iid(10), parent: Parent::Block(iid(12)), index: 0 }), Err(EditError::NotAContainer));
    assert_eq!(apply(&mut c, Op::RemoveSlide { id: iid(99) }), Err(EditError::NotFound("slide", iid(99))));
    assert_eq!(apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(4)), index: 5, block: shape(40) }), Err(EditError::BadIndex(5)));
    // A failing batch rolls back the steps before it.
    let batch = Op::Batch { ops: vec![Op::RemoveBlock { id: iid(10) }, Op::RemoveBlock { id: iid(99) }] };
    assert!(apply(&mut c, batch).is_err());
    assert_eq!(c, original);
}

#[test]
fn history_coalesces_drags() {
    let mut c = course();
    let start = c.clone();
    let mut h = History::default();
    for x in [10.0, 20.0, 30.0] {
        let mut b = shape(10);
        b.base.position.x = x;
        h.apply(&mut c, Op::ReplaceBlock { block: b }, Some("drag")).unwrap();
    }
    h.seal();
    h.apply(&mut c, Op::RenameScene { id: iid(2), name: "Z".into() }, None).unwrap();
    assert!(h.undo(&mut c).unwrap());
    assert_eq!(scormcraft_edit::find_block(&c, &iid(10)).unwrap().base.position.x, 30.0);
    assert!(h.undo(&mut c).unwrap());
    assert_eq!(c, start, "one undo reverts the whole drag");
    assert!(!h.undo(&mut c).unwrap());
    assert!(h.redo(&mut c).unwrap());
    assert_eq!(scormcraft_edit::find_block(&c, &iid(10)).unwrap().base.position.x, 30.0);
}

#[test]
fn duplicates_get_fresh_ids_and_keep_internal_references() {
    let mut c: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Dup" } },
        "scenes": [{ "id": id(2), "name": "A", "slides": [{
            "id": id(3), "name": "One", "type": "content",
            "blocks": [{ "id": id(10), "type": "button", "label": { "en": "x" },
                         "position": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 10 } }],
            "layers": [{ "id": id(20), "name": "L" }],
            "triggers": [{ "id": id(30), "event": { "type": "click", "targetId": id(10) },
                           "actions": [{ "type": "showLayer", "layerId": id(20) }] }]
        }]}]
    }))
    .unwrap();
    let copy = slide_with_fresh_ids(&c.scenes[0].slides[0]);
    apply(&mut c, Op::InsertSlide { scene: iid(2), index: 1, slide: copy }).unwrap();
    c.check().unwrap();

    let group = c.scenes[0].slides[0].base.blocks[0].clone();
    let dup = with_fresh_ids(&group);
    assert_ne!(dup.id(), group.id());
    apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(3)), index: 1, block: dup.clone() }).unwrap();
    assert_eq!(locate(&c, dup.id()), Some((Parent::Slide(iid(3)), 1)));
}

#[test]
fn duplicating_a_quiz_slide_gives_the_copy_its_own_question_id() {
    let mut c: Course = serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Quiz" } },
        "scenes": [{ "id": id(2), "name": "A", "slides": [{
            "id": id(3), "name": "Q", "type": "quiz",
            "question": { "id": id(4), "type": "true-false", "prompt": { "en": "?" }, "correctAnswer": true }
        }]}]
    }))
    .unwrap();
    let copy = slide_with_fresh_ids(&c.scenes[0].slides[0]);
    apply(&mut c, Op::InsertSlide { scene: iid(2), index: 1, slide: copy }).unwrap();
    c.check().unwrap();
}

#[test]
fn replacing_the_course_restores_another_version_and_undoes() {
    let mut now = course();
    let before = now.clone();
    let mut older = course();
    older.metadata.title = serde_json::from_value(json!({ "en": "Older" })).unwrap();
    // A restored version keeps this course's id, whatever its file says.
    older.id = iid(999);
    let undo = apply(&mut now, Op::ReplaceCourse { course: Box::new(older) }).unwrap();
    assert_eq!(now.id, before.id);
    assert_eq!(now.metadata.title.resolve("en", "en"), Some("Older"));
    apply(&mut now, undo).unwrap();
    assert_eq!(now, before);
}

/// Whole-course steps (restoring a revision) each hold a full copy of the
/// course, so only the newest few are kept.
#[test]
fn undo_memory_is_bounded_for_whole_course_steps() {
    use scormcraft_edit::history::MAX_WHOLE_COURSE_STEPS;
    let mut c = course();
    let mut h = History::default();
    for i in 0..(MAX_WHOLE_COURSE_STEPS + 4) {
        let mut next = c.clone();
        next.metadata.title = serde_json::from_value(json!({ "en": format!("Title {i}") })).unwrap();
        h.apply(&mut c, Op::ReplaceCourse { course: Box::new(next) }, None).unwrap();
    }
    let mut undone = 0;
    while h.undo(&mut c).unwrap() {
        undone += 1;
    }
    assert_eq!(undone, MAX_WHOLE_COURSE_STEPS, "only the newest whole-course steps can be undone");
}

#[test]
fn undo_steps_are_capped() {
    use scormcraft_edit::history::MAX_STEPS;
    let mut c = course();
    let mut h = History::default();
    for i in 0..(MAX_STEPS + 50) {
        h.apply(&mut c, Op::RenameScene { id: iid(2), name: format!("n{i}") }, None).unwrap();
    }
    let mut undone = 0;
    while h.undo(&mut c).unwrap() {
        undone += 1;
    }
    assert_eq!(undone, MAX_STEPS);
}

/// Checking a new id against a big course is a pass that stops at the first
/// clash; many inserts into a big course stay quick, and a clash is found
/// wherever it sits.
#[test]
fn inserting_into_a_big_course_checks_ids_without_copying_them_all() {
    let mut c = course();
    for n in 100..3_000u32 {
        apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(4)), index: 0, block: shape(n) }).unwrap();
    }
    let started = std::time::Instant::now();
    for n in 3_000..3_300u32 {
        apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(6)), index: 0, block: shape(n) }).unwrap();
    }
    assert!(started.elapsed().as_secs() < 20, "300 inserts took {:?}", started.elapsed());
    assert_eq!(apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(6)), index: 0, block: shape(2_999) }).unwrap_err(), EditError::DuplicateId(iid(2_999)));
    assert_eq!(apply(&mut c, Op::InsertBlock { parent: Parent::Slide(iid(6)), index: 0, block: shape(21) }).unwrap_err(), EditError::DuplicateId(iid(21)));
}

/// What the desktop editor does when an AI assistant saves the open course:
/// the new course arrives as one step, and undo brings the author's back.
#[test]
fn a_whole_new_course_is_one_undoable_step() {
    let mine = course();
    let mut theirs = mine.clone();
    theirs.scenes[0].name = "Renamed by an assistant".into();
    let mut doc = mine.clone();
    let mut h = History::default();
    h.apply(&mut doc, Op::ReplaceCourse { course: Box::new(theirs.clone()) }, None).unwrap();
    assert_eq!(doc, theirs);
    assert!(h.undo(&mut doc).unwrap());
    assert_eq!(doc, mine, "undo restores the author's course exactly");
    assert!(h.redo(&mut doc).unwrap());
    assert_eq!(doc, theirs);
}

#[test]
fn many_edits_at_once_look_through_the_course_once() {
    let mut c = course();
    let slide = |n: usize| -> Slide { serde_json::from_value(json!({ "id": Id::new().to_string(), "name": format!("{n}"), "type": "content" })).unwrap() };
    let scene = c.scenes[0].id.clone();
    for n in 0..20_000 {
        c.scenes[0].slides.push(slide(n));
    }
    let before = c.clone();
    let new: Vec<Slide> = (0..5_000).map(slide).collect();
    let insert = |s: &Slide| Op::InsertSlide { scene: scene.clone(), index: 0, slide: s.clone() };
    let start = std::time::Instant::now();
    let undo = apply(&mut c, Op::Batch { ops: new.iter().map(insert).collect() }).unwrap();
    assert!(start.elapsed().as_secs() < 20, "took {:?}", start.elapsed());
    apply(&mut c, undo).unwrap();
    assert_eq!(c, before);

    // What the batch itself adds, removes and replaces counts.
    let batch = |ops: Vec<Op>| Op::Batch { ops: new.iter().skip(1).take(20).map(insert).chain(ops).collect() };
    let gone = Op::RemoveSlide { id: new[1].id().clone() };
    for twice in [insert(&new[1]), insert(&before.scenes[0].slides[9])] {
        assert!(matches!(apply(&mut c, batch(vec![twice])), Err(EditError::DuplicateId(_))));
        assert_eq!(c, before, "all or nothing");
    }
    let again = batch(vec![gone.clone(), insert(&new[1]), Op::ReplaceSlide { slide: new[2].clone() }, gone, insert(&new[1])]);
    let undo = apply(&mut c, again).unwrap();
    apply(&mut c, undo).unwrap();
    assert_eq!(c, before);
}
