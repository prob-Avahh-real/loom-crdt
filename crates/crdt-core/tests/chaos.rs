//! Randomized multi-peer convergence.
//!
//! Each seed builds 3–5 offline replicas, applies hundreds of concurrent edits
//! under partitions, then reconnects the replicas in a shuffled order and
//! asserts byte-for-byte identical materialized state.

use crdt_core::{Document, StateVector};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};

const WORDS: &[&str] = &["loom", "peer", "offline", "merge", "delta", "clock", "yarn"];

fn run_chaos(seed: u64, peers: usize, steps: usize) {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut docs: Vec<Document> = (0..peers)
        .map(|i| {
            let mut secret = [0u8; 32];
            secret[0] = (i as u8) + 1;
            secret[1] = seed as u8;
            secret[31] = 0xA5;
            Document::from_secret(secret)
        })
        .collect();

    // Start from a shared paragraph so later edits have interior indexes.
    docs[0]
        .insert_text(0, "Loom keeps the yarn.", 1_700_000_000_000)
        .unwrap();
    let boot = docs[0].diff(&StateVector::default());
    for doc in docs.iter_mut().skip(1) {
        doc.merge(&boot, 1_700_000_000_001);
    }

    let mut online = vec![true; peers];
    let mut now = 1_700_000_000_100;

    for step in 0..steps {
        now += 1;
        // Occasionally flip a peer offline or online to open a partition.
        if step % 17 == 0 {
            let i = rng.gen_range(0..peers);
            online[i] = !online[i];
        }

        let actor = rng.gen_range(0..peers);
        let len = docs[actor].text().chars().count();
        let roll: u8 = rng.gen_range(0..10);
        if roll < 6 {
            let index = if len == 0 { 0 } else { rng.gen_range(0..=len) };
            let word = WORDS[rng.gen_range(0..WORDS.len())];
            // Mostly single scalars so the randomized suite stays in the
            // "hundreds of edits" range without turning every debug run into
            // a multi-minute integration of a novel-length document.
            let piece = if rng.gen_bool(0.15) {
                format!("{word} ")
            } else {
                word.chars().next().unwrap().to_string()
            };
            docs[actor].insert_text(index, &piece, now).unwrap();
        } else if roll < 8 && len > 0 {
            let index = rng.gen_range(0..len);
            let max = (len - index).min(3);
            let count = rng.gen_range(1..=max);
            docs[actor].delete_text(index, count, now).unwrap();
        } else if roll == 8 {
            let title = format!("draft-{seed}-{step}");
            docs[actor].set_meta("title", &title, now).unwrap();
        } else {
            docs[actor]
                .set_meta("tag", &format!("p{actor}"), now)
                .unwrap();
        }

        // Best-effort gossip among currently online peers, sometimes dropping
        // the message so delivery order stays shuffled.
        if online[actor] && rng.gen_bool(0.7) {
            let mut targets: Vec<usize> =
                (0..peers).filter(|i| online[*i] && *i != actor).collect();
            targets.shuffle(&mut rng);
            if let Some(target) = targets.first().copied() {
                let delta = docs[actor].diff(&docs[target].state_vector());
                docs[target].merge(&delta, now);
            }
        }
    }

    // Heal the partition and anti-entropy in a random order until quiescent.
    online.fill(true);
    let mut order: Vec<usize> = (0..peers).collect();
    for round in 0..peers * 3 {
        order.shuffle(&mut rng);
        now += 1;
        for i in 0..peers {
            let from = order[i];
            let to = order[(i + 1) % peers];
            let delta = docs[from].diff(&docs[to].state_vector());
            docs[to].merge(&delta, now + round as u64);
        }
    }

    // Final full mesh so a missed ring edge cannot hide a divergence.
    for from in 0..peers {
        for to in 0..peers {
            if from == to {
                continue;
            }
            let delta = docs[from].diff(&docs[to].state_vector());
            docs[to].merge(&delta, now + 50);
        }
    }

    let expected_text = docs[0].text();
    let expected_meta = docs[0].metadata();
    let expected_hash = docs[0].document_hash();
    for (i, doc) in docs.iter().enumerate() {
        assert_eq!(
            doc.pending_count(),
            0,
            "seed {seed}: peer {i} still has pending ops"
        );
        assert!(
            doc.signatures_valid(),
            "seed {seed}: peer {i} has an invalid signature in its log"
        );
        assert_eq!(
            doc.text(),
            expected_text,
            "seed {seed}: peer {i} text diverged"
        );
        assert_eq!(
            doc.metadata(),
            expected_meta,
            "seed {seed}: peer {i} metadata diverged"
        );
        assert_eq!(
            doc.document_hash(),
            expected_hash,
            "seed {seed}: peer {i} hash diverged"
        );
        assert_eq!(
            doc.text().as_bytes(),
            expected_text.as_bytes(),
            "seed {seed}: peer {i} bytes diverged"
        );
    }
}

#[test]
fn three_peers_converge_after_shuffled_reconnect() {
    run_chaos(1, 3, 240);
}

#[test]
fn four_peers_converge_across_partitions() {
    run_chaos(2, 4, 320);
}

#[test]
fn five_peers_converge_after_hundreds_of_edits() {
    run_chaos(7, 5, 400);
}

#[test]
fn several_seeds_stay_convergent() {
    for seed in [11, 19, 23, 42] {
        run_chaos(seed, 4, 180);
    }
}

#[test]
fn merge_is_commutative_associative_and_idempotent() {
    let mut a = Document::from_secret([1u8; 32]);
    let mut b = Document::from_secret([2u8; 32]);
    let mut c = Document::from_secret([3u8; 32]);
    a.insert_text(0, "alpha", 10).unwrap();
    b.insert_text(0, "beta", 10).unwrap();
    c.insert_text(0, "gamma", 10).unwrap();
    a.set_meta("title", "A", 11).unwrap();
    b.set_meta("title", "B", 12).unwrap();

    let da = a.diff(&StateVector::default());
    let db = b.diff(&StateVector::default());
    let dc = c.diff(&StateVector::default());

    let mut left = Document::from_secret([9u8; 32]);
    left.merge(&da, 20);
    left.merge(&db, 21);
    left.merge(&dc, 22);
    left.merge(&da, 23); // idempotent replay

    let mut right = Document::from_secret([8u8; 32]);
    right.merge(&dc, 20);
    right.merge(&da, 21);
    right.merge(&db, 22);

    let mut assoc = Document::from_secret([7u8; 32]);
    let mut ab = DeltaJoin::default();
    ab.merge(&da);
    ab.merge(&db);
    assoc.merge(&ab.delta, 20);
    assoc.merge(&dc, 21);

    assert_eq!(left.text(), right.text());
    assert_eq!(left.text(), assoc.text());
    assert_eq!(left.metadata(), right.metadata());
    assert_eq!(left.document_hash(), right.document_hash());
    assert_eq!(left.document_hash(), assoc.document_hash());
}

#[derive(Default)]
struct DeltaJoin {
    delta: crdt_core::Delta,
}

impl DeltaJoin {
    fn merge(&mut self, other: &crdt_core::Delta) {
        self.delta.ops.extend(other.ops.clone());
    }
}
