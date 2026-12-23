use scormcraft_auth::Role;
use scormcraft_core::schema::Course;
use scormcraft_core::{now, Id};
use scormcraft_store::*;

fn course() -> Course {
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
    serde_json::from_value(serde_json::json!({
        "id": id(1),
        "metadata": { "title": { "en": "Safety" } },
        "scenes": [{ "id": id(2), "name": "Scene 1", "slides": [
            { "id": id(3), "name": "Welcome", "type": "content" }
        ]}]
    }))
    .unwrap()
}

struct Setup {
    db: Database,
    tenant: Tenant,
    owner: User,
    course: Id,
}

async fn setup() -> Setup {
    let db = Database::in_memory().await.unwrap();
    let (owner, tenant) = db.create_account("ada@example.com", "Ada", "x", "Acme", &["acme".into()]).await.unwrap();
    let rec = db.create_course(&tenant.id, course(), Some(&owner.id)).await.unwrap();
    Setup { db, tenant, owner, course: rec.id }
}

impl Setup {
    async fn link(&self, token: &str) -> ReviewLink {
        self.db
            .create_review_link(
                &self.tenant.id,
                NewReviewLink {
                    course: &self.course,
                    revision: 1,
                    reviewer_name: " Grace ",
                    reviewer_email: "Grace@Example.com",
                    created_by: &self.owner.id,
                    token_hash: token,
                    expires_at: now() + chrono::Duration::days(30),
                },
            )
            .await
            .unwrap()
    }

    fn says(&self, body: &str) -> NewComment {
        NewComment { revision: 1, body: body.into(), ..Default::default() }
    }
}

#[tokio::test]
async fn a_link_works_until_it_is_withdrawn_and_renewing_replaces_its_token() {
    let s = setup().await;
    let link = s.link("hash-1").await;
    assert_eq!((link.reviewer_name.as_str(), link.reviewer_email.as_str()), ("Grace", "grace@example.com"));
    assert_eq!(s.db.live_review_link("hash-1").await.unwrap().id, link.id);
    assert!(matches!(s.db.live_review_link("nope").await, Err(StoreError::NotFound)));

    s.db.revoke_review_link(&s.tenant.id, &s.course, &link.id).await.unwrap();
    assert!(matches!(s.db.live_review_link("hash-1").await, Err(StoreError::NotFound)));

    let renewed =
        s.db.renew_review_link(&s.tenant.id, &s.course, &link.id, "hash-2", now() + chrono::Duration::days(7)).await.unwrap();
    assert!(renewed.is_live());
    assert!(matches!(s.db.live_review_link("hash-1").await, Err(StoreError::NotFound)));
    assert_eq!(s.db.live_review_link("hash-2").await.unwrap().id, link.id);
    assert_eq!(s.db.review_links(&s.tenant.id, &s.course).await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_expired_link_or_a_deleted_course_stops_the_link() {
    let s = setup().await;
    s.db.create_review_link(
        &s.tenant.id,
        NewReviewLink {
            course: &s.course,
            revision: 1,
            reviewer_name: "Grace",
            reviewer_email: "grace@example.com",
            created_by: &s.owner.id,
            token_hash: "old",
            expires_at: now() - chrono::Duration::seconds(1),
        },
    )
    .await
    .unwrap();
    assert!(matches!(s.db.live_review_link("old").await, Err(StoreError::NotFound)));

    s.link("fresh").await;
    s.db.delete_course(&s.tenant.id, &s.course).await.unwrap();
    assert!(matches!(s.db.live_review_link("fresh").await, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn a_reviewer_sees_only_their_own_threads_and_the_replies_to_them() {
    let s = setup().await;
    let grace = s.link("g").await;
    let other = s.link("o").await;
    let mine = s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&grace), s.says("Typo on slide 1")).await.unwrap();
    assert_eq!(mine.author_name, "Grace");
    s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&other), s.says("Someone else's")).await.unwrap();
    let reply = NewComment { parent_id: Some(mine.id.clone()), ..s.says("Fixed, thanks") };
    s.db.add_comment(&s.tenant.id, &s.course, Author::Member(&s.owner), reply).await.unwrap();

    let threads = s.db.link_threads(&grace).await.unwrap();
    assert_eq!(threads.iter().map(|c| c.body.as_str()).collect::<Vec<_>>(), ["Typo on slide 1", "Fixed, thanks"]);
    assert_eq!(s.db.comments(&s.tenant.id, &s.course).await.unwrap().len(), 3);

    // Nobody replies to a reply, and a reviewer can't join another's thread.
    let theirs = s.db.link_threads(&other).await.unwrap()[0].id.clone();
    let into_other = NewComment { parent_id: Some(theirs), ..s.says("Me too") };
    assert!(matches!(
        s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&grace), into_other).await,
        Err(StoreError::Invalid(_))
    ));
    let nested = NewComment { parent_id: Some(threads[1].id.clone()), ..s.says("Nested") };
    assert!(matches!(s.db.add_comment(&s.tenant.id, &s.course, Author::Member(&s.owner), nested).await, Err(StoreError::Invalid(_))));
}

#[tokio::test]
async fn comments_are_checked() {
    let s = setup().await;
    let grace = s.link("g").await;
    let add = |c: NewComment| s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&grace), c);
    assert!(matches!(add(s.says("   ")).await, Err(StoreError::Invalid(_))));
    let off_slide = NewComment { slide_id: Some(Id::new()), x: Some(1.5), y: Some(0.5), ..s.says("Here") };
    assert!(matches!(add(off_slide).await, Err(StoreError::Invalid(_))));
    let no_slide = NewComment { x: Some(0.5), y: Some(0.5), ..s.says("Here") };
    assert!(matches!(add(no_slide).await, Err(StoreError::Invalid(_))));
    let pinned = NewComment { slide_id: Some(Id::new()), x: Some(0.25), y: Some(0.75), ..s.says("Here") };
    let c = add(pinned).await.unwrap();
    assert_eq!((c.x, c.y), (Some(0.25), Some(0.75)));
}

#[tokio::test]
async fn threads_resolve_and_members_count_what_they_have_not_seen() {
    let s = setup().await;
    let grace = s.link("g").await;
    let first = s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&grace), s.says("One")).await.unwrap();
    s.db.add_comment(&s.tenant.id, &s.course, Author::Reviewer(&grace), s.says("Two")).await.unwrap();
    let counts = s.db.comment_counts(&s.tenant.id, &s.owner.id).await.unwrap();
    assert_eq!((counts[0].open, counts[0].unseen), (2, 2));

    s.db.mark_seen(&s.tenant.id, &s.course, &s.owner.id).await.unwrap();
    // The member's own reply never counts as unseen for them.
    let reply = NewComment { parent_id: Some(first.id.clone()), ..s.says("On it") };
    s.db.add_comment(&s.tenant.id, &s.course, Author::Member(&s.owner), reply).await.unwrap();
    s.db.set_resolved(&s.tenant.id, &s.course, &first.id, true).await.unwrap();
    let counts = s.db.comment_counts(&s.tenant.id, &s.owner.id).await.unwrap();
    assert_eq!((counts[0].open, counts[0].unseen), (1, 0));

    let reopened = s.db.set_resolved(&s.tenant.id, &s.course, &first.id, false).await.unwrap();
    assert!(reopened.resolved_at.is_none());
}

#[tokio::test]
async fn builders_are_the_members_who_worked_on_the_course() {
    let s = setup().await;
    let (bob, _) = s.db.create_account("bob@example.com", "Bob", "x", "Bob's", &["bobs".into()]).await.unwrap();
    s.db.add_member(&s.tenant.id, &bob.id, Role::Reviewer).await.unwrap();
    let names = |us: Vec<User>| us.into_iter().map(|u| u.email).collect::<Vec<_>>();
    assert_eq!(names(s.db.course_builders(&s.tenant.id, &s.course).await.unwrap()), ["ada@example.com"]);

    // An author who saves it becomes one; a reviewer who somehow saved does not.
    let (cy, _) = s.db.create_account("cy@example.com", "Cy", "x", "Cy's", &["cys".into()]).await.unwrap();
    s.db.add_member(&s.tenant.id, &cy.id, Role::Author).await.unwrap();
    let rec = s.db.get_course(&s.tenant.id, &s.course).await.unwrap();
    s.db.update_course(&s.tenant.id, &s.course, 1, rec.course.clone(), Some(&cy.id)).await.unwrap();
    s.db.update_course(&s.tenant.id, &s.course, 2, rec.course, Some(&bob.id)).await.unwrap();
    assert_eq!(names(s.db.course_builders(&s.tenant.id, &s.course).await.unwrap()), ["ada@example.com", "cy@example.com"]);
}

#[tokio::test]
async fn reactions_toggle_count_and_stay_inside_a_reviewers_own_threads() {
    use scormcraft_core::review::Reaction;
    let s = setup().await;
    let grace = s.link("hash-1").await;
    let hugo = s.link("hash-2").await;
    let t = &s.tenant.id;
    let thread =
        s.db.add_comment(t, &s.course, Author::Reviewer(&grace), s.says("Typo")).await.unwrap();
    let own = s.db.add_comment(t, &s.course, Author::Member(&s.owner), s.says("Note to team")).await.unwrap();

    // A member and the reviewer react; twice is once.
    let member = Author::Member(&s.owner);
    s.db.set_reaction(t, &s.course, &thread.id, member, Reaction::ThumbsUp, true).await.unwrap();
    s.db.set_reaction(t, &s.course, &thread.id, member, Reaction::ThumbsUp, true).await.unwrap();
    s.db.set_reaction(t, &s.course, &thread.id, Author::Reviewer(&grace), Reaction::ThumbsUp, true).await.unwrap();
    s.db.set_reaction(t, &s.course, &thread.id, Author::Reviewer(&grace), Reaction::Eyes, true).await.unwrap();
    let mine = s.db.reactions(t, &s.course, member).await.unwrap();
    let up = mine.iter().find(|r| r.reaction == Reaction::ThumbsUp).unwrap();
    assert_eq!((up.count, up.mine), (2, true));
    let eyes = mine.iter().find(|r| r.reaction == Reaction::Eyes).unwrap();
    assert_eq!((eyes.count, eyes.mine), (1, false));

    // Taking one back.
    s.db.set_reaction(t, &s.course, &thread.id, member, Reaction::ThumbsUp, false).await.unwrap();
    let after = s.db.reactions(t, &s.course, member).await.unwrap();
    assert_eq!(after.iter().find(|r| r.reaction == Reaction::ThumbsUp).unwrap().count, 1);

    // A reviewer reaches neither a member's note nor another reviewer's thread.
    for (who, id) in [(&grace, &own.id), (&hugo, &thread.id)] {
        let e = s.db.set_reaction(t, &s.course, id, Author::Reviewer(who), Reaction::Heart, true).await;
        assert!(matches!(e, Err(StoreError::NotFound)), "{e:?}");
    }
    // A reply is part of its thread.
    let reply = s
        .db
        .add_comment(t, &s.course, Author::Member(&s.owner), NewComment { parent_id: Some(thread.id.clone()), ..s.says("Fixed") })
        .await
        .unwrap();
    s.db.set_reaction(t, &s.course, &reply.id, Author::Reviewer(&grace), Reaction::Celebrate, true).await.unwrap();

    // Another organisation sees nothing and can't react.
    let (_, other) = s.db.create_account("eve@example.com", "Eve", "x", "Eve's", &["eves".into()]).await.unwrap();
    assert!(matches!(s.db.reactions(&other.id, &s.course, member).await, Err(StoreError::NotFound)));
    let e = s.db.set_reaction(&other.id, &s.course, &thread.id, member, Reaction::Heart, true).await;
    assert!(matches!(e, Err(StoreError::NotFound)));
}

#[tokio::test]
async fn slide_approvals_are_kept_per_slide_and_draft_clears_them() {
    use scormcraft_core::review::ApprovalStatus::*;
    let s = setup().await;
    let t = &s.tenant.id;
    let slide = Id::try_from("00000003-0000-4000-8000-000000000000".to_owned()).unwrap();
    assert!(s.db.slide_approvals(t, &s.course).await.unwrap().is_empty());
    s.db.set_slide_status(t, &s.course, &slide, InReview, "f1", &s.owner).await.unwrap();
    s.db.set_slide_status(t, &s.course, &slide, Approved, "f2", &s.owner).await.unwrap();
    let rows = s.db.slide_approvals(t, &s.course).await.unwrap();
    assert_eq!((rows.len(), rows[0].status, rows[0].fingerprint.as_str()), (1, Approved, "f2"));
    assert_eq!(s.db.courses_in_review(t, 10).await.unwrap(), vec![s.course.clone()]);

    // Another organisation can't set or read it.
    let (other_owner, other) = s.db.create_account("eve@example.com", "Eve", "x", "Eve's", &["eves".into()]).await.unwrap();
    assert!(matches!(s.db.set_slide_status(&other.id, &s.course, &slide, Approved, "f", &other_owner).await, Err(StoreError::NotFound)));
    assert!(s.db.slide_approvals(&other.id, &s.course).await.unwrap().is_empty());
    assert!(s.db.courses_in_review(&other.id, 10).await.unwrap().is_empty());

    s.db.set_slide_status(t, &s.course, &slide, Draft, "f3", &s.owner).await.unwrap();
    assert!(s.db.slide_approvals(t, &s.course).await.unwrap().is_empty());
    assert!(s.db.courses_in_review(t, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn one_person_cannot_use_up_a_courses_reactions() {
    use scormcraft_core::review::Reaction;
    let s = setup().await;
    let t = &s.tenant.id;
    let (bob, _) = s.db.create_account("bob@example.com", "Bob", "x", "Bob's", &["bobs".into()]).await.unwrap();
    let member = Author::Member(&s.owner);
    let mut added = 0;
    let last = 'all: loop {
        let c = s.db.add_comment(t, &s.course, member, s.says("x")).await.unwrap();
        for r in Reaction::ALL {
            if let Err(e) = s.db.set_reaction(t, &s.course, &c.id, member, r, true).await {
                assert!(matches!(e, StoreError::Invalid(_)), "{e:?}");
                break 'all c.id;
            }
            added += 1;
        }
    };
    assert_eq!(added, scormcraft_store::MAX_REACTIONS_PER_PERSON);
    // Everyone else still can.
    s.db.set_reaction(t, &s.course, &last, Author::Member(&bob), Reaction::Heart, true).await.unwrap();
}
