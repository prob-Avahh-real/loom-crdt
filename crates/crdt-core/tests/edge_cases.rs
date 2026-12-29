use crdt_core::{Delta, Document, StateVector};

fn now(step: u64) -> u64 {
    1_700_000_000_000 + step
}

fn sync_pair(a: &mut Document, b: &mut Document, t: u64) {
    let da = a.diff(&b.state_vector());
    let db = b.diff(&a.state_vector());
    a.merge(&db, t);
    b.merge(&da, t);
}

#[test]
fn concurrent_inserts_at_the_same_index_converge() {
    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);

    a.insert_text(0, "A", now(1)).unwrap();
    b.insert_text(0, "B", now(1)).unwrap();

    let from_a = a.diff(&StateVector::default());
    let from_b = b.diff(&StateVector::default());
    a.merge(&from_b, now(2));
    b.merge(&from_a, now(2));

    assert_eq!(a.text(), b.text());
    assert_eq!(a.text().chars().count(), 2);
    assert!(a.text().contains('A') && a.text().contains('B'));
    assert_eq!(a.document_hash(), b.document_hash());
}

#[test]
fn concurrent_inserts_in_the_middle_converge() {
    let mut seed = Document::from_secret([9u8; 32]);
    seed.insert_text(0, "XY", now(1)).unwrap();
    let bootstrap = seed.diff(&StateVector::default());

    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);
    a.merge(&bootstrap, now(2));
    b.merge(&bootstrap, now(2));

    a.insert_text(1, "a", now(3)).unwrap();
    b.insert_text(1, "b", now(3)).unwrap();
    sync_pair(&mut a, &mut b, now(4));

    assert_eq!(a.text(), b.text());
    assert_eq!(a.text().len(), 4);
    assert!(a.text().starts_with('X') && a.text().ends_with('Y'));
}

#[test]
fn delete_versus_insert_race_converges() {
    let mut seed = Document::from_secret([9u8; 32]);
    seed.insert_text(0, "cat", now(1)).unwrap();
    let bootstrap = seed.diff(&StateVector::default());

    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);
    a.merge(&bootstrap, now(2));
    b.merge(&bootstrap, now(2));

    // A deletes 'a'; B concurrently inserts '!' after 'c'.
    a.delete_text(1, 1, now(3)).unwrap();
    b.insert_text(2, "!", now(3)).unwrap();
    sync_pair(&mut a, &mut b, now(4));

    assert_eq!(a.text(), b.text());
    assert_eq!(a.text(), "c!t");
    assert_eq!(a.pending_count(), 0);
    assert_eq!(b.pending_count(), 0);
}

#[test]
fn duplicate_delivery_is_idempotent() {
    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);
    a.insert_text(0, "hello", now(1)).unwrap();
    let delta = a.diff(&b.state_vector());

    let first = b.merge(&delta, now(2));
    let second = b.merge(&delta, now(3));
    assert_eq!(first.applied, 5);
    assert_eq!(second.applied, 0);
    assert_eq!(second.duplicates, 5);
    assert_eq!(b.text(), "hello");
}

#[test]
fn out_of_order_delivery_waits_for_the_origin() {
    let mut a = Document::from_secret([1u8; 32]);
    a.insert_text(0, "ab", now(1)).unwrap();
    let ops = a.ops();
    assert_eq!(ops.len(), 2);

    let mut b = Document::from_secret([2u8; 32]);
    // Deliver the second character before the first.
    let late = Delta::new(vec![ops[1].clone()]);
    let early = Delta::new(vec![ops[0].clone()]);

    let pending = b.merge(&late, now(2));
    assert_eq!(pending.pending, 1);
    assert_eq!(b.text(), "");

    let done = b.merge(&early, now(3));
    assert_eq!(done.pending, 0);
    assert_eq!(b.text(), "ab");
    assert_eq!(b.document_hash(), a.document_hash());
}

#[test]
fn tampered_signature_is_rejected() {
    let mut a = Document::from_secret([1u8; 32]);
    a.insert_text(0, "secret", now(1)).unwrap();
    let mut delta = a.diff(&StateVector::default());
    // Flip one hex nibble of the first signature.
    let sig = &mut delta.ops[0].sig;
    let flipped = if sig.starts_with('0') { '1' } else { '0' };
    sig.replace_range(0..1, &flipped.to_string());

    let mut b = Document::from_secret([2u8; 32]);
    let report = b.merge(&delta, now(2));
    assert!(!report.verified);
    assert_eq!(report.rejected, 1);
    // The tampered insert is the origin of the rest of the word, so those
    // later characters stay pending and never become visible text.
    assert_eq!(b.text(), "");
    assert!(b.pending_count() > 0);
    assert!(!b.text().contains("secret"));
}

#[test]
fn peer_key_mismatch_is_rejected() {
    let mut a = Document::from_secret([1u8; 32]);
    a.insert_text(0, "z", now(1)).unwrap();
    let mut delta = a.diff(&StateVector::default());
    delta.ops[0].peer = Document::from_secret([3u8; 32]).peer_id();

    let mut b = Document::from_secret([2u8; 32]);
    let report = b.merge(&delta, now(2));
    assert_eq!(report.rejected, 1);
    assert_eq!(b.text(), "");
}

#[test]
fn lww_metadata_converges_under_concurrent_writes() {
    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);
    a.set_meta("title", "Alpha", now(5)).unwrap();
    b.set_meta("title", "Beta", now(5)).unwrap();
    a.set_meta("tag", "draft", now(6)).unwrap();
    sync_pair(&mut a, &mut b, now(7));

    assert_eq!(a.metadata(), b.metadata());
    assert_eq!(a.metadata().get("tag").map(String::as_str), Some("draft"));
    assert_eq!(a.document_hash(), b.document_hash());
}

#[test]
fn snapshot_round_trip_preserves_text_and_identity() {
    let mut a = Document::from_secret([4u8; 32]);
    a.insert_text(0, "persist me", now(1)).unwrap();
    a.set_meta("title", "Notes", now(2)).unwrap();
    let json = a.export_snapshot_json(true).unwrap();

    let restored = Document::from_snapshot_json(&json).unwrap();
    assert_eq!(restored.peer_id(), a.peer_id());
    assert_eq!(restored.text(), "persist me");
    assert_eq!(
        restored.metadata().get("title").map(String::as_str),
        Some("Notes")
    );
    assert_eq!(restored.document_hash(), a.document_hash());
}

#[test]
fn shareable_snapshot_merges_without_replacing_identity() {
    let mut a = Document::from_secret([4u8; 32]);
    a.insert_text(0, "airgap", now(1)).unwrap();
    let shared = a.export_snapshot_json(false).unwrap();
    assert!(!shared.contains("secret_key"));

    let mut b = Document::from_secret([5u8; 32]);
    let before = b.peer_id();
    b.merge_snapshot_json(&shared, now(2)).unwrap();
    assert_eq!(b.peer_id(), before);
    assert_eq!(b.text(), "airgap");
}

#[test]
fn unicode_scalars_survive_insert_and_delete() {
    let mut a = Document::from_secret([1u8; 32]);
    a.insert_text(0, "A🧶B", now(1)).unwrap();
    assert_eq!(a.text(), "A🧶B");
    a.delete_text(1, 1, now(2)).unwrap();
    assert_eq!(a.text(), "AB");
}
