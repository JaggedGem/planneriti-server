use std::{
  collections::{BTreeSet, HashMap, hash_map::Entry},
  sync::{Mutex, MutexGuard},
  time::Duration,
};

use tokio::time::Instant;

use crate::{
  config::quorum::ChallengesConfig,
  domain::quorum::challenge::{ChallengeNonce, ContributorChallenge},
};

use super::error::{ChallengeError, ChallengeResult};

/// A bounded, process-local store for one-time quorum challenges.
pub struct ChallengeStore {
  challenges: Mutex<StoredChallenges>,
  ttl: Duration,
  capacity: usize,
}

#[derive(Default)]
struct StoredChallenges {
  by_nonce: HashMap<ChallengeNonce, ContributorChallenge>,
  by_creation: BTreeSet<(Instant, ChallengeNonce)>,
}

impl StoredChallenges {
  fn clear_expired(&mut self, now: Instant, ttl: Duration) -> usize {
    let initial_count = self.by_nonce.len();
    while let Some(&(created_at, nonce)) = self.by_creation.first() {
      if now.duration_since(created_at) < ttl {
        break;
      }
      self.by_creation.pop_first();
      self.by_nonce.remove(&nonce);
    }
    initial_count - self.by_nonce.len()
  }
}

impl ChallengeStore {
  pub fn new(config: ChallengesConfig) -> Self {
    Self {
      challenges: Mutex::new(StoredChallenges::default()),
      ttl: config.ttl.to_std().unwrap_or_default(),
      capacity: config.capacity,
    }
  }

  /// Inserts a live challenge, reclaiming expired slots before enforcing capacity.
  pub async fn insert(&self, challenge: ContributorChallenge) -> ChallengeResult<()> {
    let mut challenges = self.lock()?;
    let now = Instant::now();
    let age = now
      .checked_duration_since(challenge.created_at)
      .ok_or(ChallengeError::FutureCreationTime)?;
    if age >= self.ttl {
      return Err(ChallengeError::ExpiredChallenge);
    }

    challenges.clear_expired(now, self.ttl);
    if challenges.by_nonce.contains_key(&challenge.nonce) {
      return Err(ChallengeError::DuplicateNonce);
    }
    if challenges.by_nonce.len() >= self.capacity {
      return Err(ChallengeError::CapacityReached);
    }

    challenges
      .by_creation
      .insert((challenge.created_at, challenge.nonce));
    challenges.by_nonce.insert(challenge.nonce, challenge);
    Ok(())
  }

  /// Returns a snapshot of a live challenge. Expired entries are removed on access.
  pub fn get(&self, nonce: ChallengeNonce) -> ChallengeResult<ContributorChallenge> {
    self.access(nonce, false)
  }

  /// Atomically removes and returns a live challenge.
  pub fn consume(&self, nonce: ChallengeNonce) -> ChallengeResult<ContributorChallenge> {
    self.access(nonce, true)
  }

  /// Counts stored entries, including expired entries awaiting removal.
  pub fn len(&self) -> ChallengeResult<usize> {
    Ok(self.lock()?.by_nonce.len())
  }

  /// Checks whether any entries are stored.
  pub fn is_empty(&self) -> ChallengeResult<bool> {
    Ok(self.lock()?.by_nonce.is_empty())
  }

  /// Removes expired entries and returns the number removed.
  pub fn clear_expired(&self) -> ChallengeResult<usize> {
    let mut challenges = self.lock()?;
    Ok(challenges.clear_expired(Instant::now(), self.ttl))
  }

  fn access(&self, nonce: ChallengeNonce, consume: bool) -> ChallengeResult<ContributorChallenge> {
    let mut challenges = self.lock()?;
    let StoredChallenges {
      by_nonce,
      by_creation,
    } = &mut *challenges;
    let Entry::Occupied(entry) = by_nonce.entry(nonce) else {
      return Err(ChallengeError::InexistentChallenge);
    };

    let created_at = entry.get().created_at;
    let expired = created_at.elapsed() >= self.ttl;
    if !expired && !consume {
      return Ok(entry.get().clone());
    }

    let challenge = entry.remove();
    by_creation.remove(&(created_at, nonce));
    if expired {
      return Err(ChallengeError::ExpiredChallenge);
    }
    Ok(challenge)
  }

  fn lock(&self) -> ChallengeResult<MutexGuard<'_, StoredChallenges>> {
    self
      .challenges
      .lock()
      .map_err(|_| ChallengeError::FailedLockAcquisition)
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use tokio::{sync::Barrier, time::advance};

  use super::*;
  use crate::domain::quorum::challenge::ChallengePurpose;

  const TTL: Duration = Duration::from_secs(10);

  fn store(capacity: usize) -> ChallengeStore {
    ChallengeStore::new(ChallengesConfig {
      ttl: chrono::Duration::from_std(TTL).unwrap(),
      capacity,
    })
  }

  fn challenge(id: u8, created_at: Instant) -> ContributorChallenge {
    ContributorChallenge {
      nonce: ChallengeNonce::from_bytes([id; 32]),
      purpose: ChallengePurpose::Registration,
      created_at,
    }
  }

  #[tokio::test(start_paused = true)]
  async fn get_and_consume_remove_expired_challenges_at_the_ttl() {
    let store = store(2);
    let now = Instant::now();
    let first = challenge(1, now);
    let second = challenge(2, now);
    let first_nonce = first.nonce;
    let second_nonce = second.nonce;

    assert!(store.is_empty().unwrap());
    store.insert(first).await.unwrap();
    store.insert(second).await.unwrap();
    advance(TTL - Duration::from_nanos(1)).await;
    assert_eq!(store.get(first_nonce).unwrap().created_at, now);
    assert_eq!(store.len().unwrap(), 2);

    advance(Duration::from_nanos(1)).await;
    assert!(matches!(
      store.get(first_nonce),
      Err(ChallengeError::ExpiredChallenge)
    ));
    assert!(matches!(
      store.consume(second_nonce),
      Err(ChallengeError::ExpiredChallenge)
    ));
    assert!(matches!(
      store.get(first_nonce),
      Err(ChallengeError::InexistentChallenge)
    ));
    assert!(matches!(
      store.get(second_nonce),
      Err(ChallengeError::InexistentChallenge)
    ));
    assert!(store.is_empty().unwrap());
  }

  #[tokio::test(start_paused = true)]
  async fn insertion_preserves_live_entries_and_reclaims_expired_capacity() {
    let store = store(1);
    let start = Instant::now();
    let first = challenge(1, start);
    let first_nonce = first.nonce;
    store.insert(first).await.unwrap();

    advance(TTL / 2).await;
    let now = Instant::now();
    assert!(matches!(
      store.insert(challenge(1, now)).await,
      Err(ChallengeError::DuplicateNonce)
    ));
    assert!(matches!(
      store.insert(challenge(2, now)).await,
      Err(ChallengeError::CapacityReached)
    ));
    assert_eq!(store.get(first_nonce).unwrap().created_at, start);

    advance(TTL / 2).await;
    store.insert(challenge(2, Instant::now())).await.unwrap();
    assert_eq!(store.len().unwrap(), 1);
    assert!(matches!(
      store.get(first_nonce),
      Err(ChallengeError::InexistentChallenge)
    ));
  }

  #[tokio::test(start_paused = true)]
  async fn clear_expired_uses_creation_order_and_counts_each_removal() {
    let store = store(3);
    let start = Instant::now();
    advance(TTL / 2).await;
    let newest = challenge(1, Instant::now());
    let newest_nonce = newest.nonce;
    store.insert(newest).await.unwrap();
    store.insert(challenge(2, start)).await.unwrap();
    store.insert(challenge(3, start)).await.unwrap();

    advance(TTL / 2).await;
    assert_eq!(store.len().unwrap(), 3);
    assert_eq!(store.clear_expired().unwrap(), 2);
    assert_eq!(store.clear_expired().unwrap(), 0);
    assert_eq!(store.consume(newest_nonce).unwrap().nonce, newest_nonce);
    assert!(store.lock().unwrap().by_creation.is_empty());
  }

  #[tokio::test(start_paused = true)]
  async fn insertion_rejects_expired_and_future_creation_times() {
    let store = store(1);
    let start = Instant::now();
    advance(TTL).await;

    assert!(matches!(
      store.insert(challenge(1, start)).await,
      Err(ChallengeError::ExpiredChallenge)
    ));
    assert!(matches!(
      store.insert(challenge(2, Instant::now() + TTL)).await,
      Err(ChallengeError::FutureCreationTime)
    ));
    assert!(store.is_empty().unwrap());
  }

  #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
  async fn only_one_concurrent_consumer_receives_the_challenge() {
    let store = Arc::new(store(1));
    let challenge = challenge(1, Instant::now());
    let nonce = challenge.nonce;
    store.insert(challenge).await.unwrap();

    let barrier = Arc::new(Barrier::new(2));
    let consume = || {
      let store = Arc::clone(&store);
      let barrier = Arc::clone(&barrier);
      tokio::spawn(async move {
        barrier.wait().await;
        store.consume(nonce)
      })
    };
    let (first, second) = tokio::join!(consume(), consume());
    match (first.unwrap(), second.unwrap()) {
      (Ok(challenge), Err(ChallengeError::InexistentChallenge))
      | (Err(ChallengeError::InexistentChallenge), Ok(challenge)) => {
        assert_eq!(challenge.nonce, nonce);
      }
      results => panic!("expected exactly one successful consumer, got {results:?}"),
    }
    assert!(store.is_empty().unwrap());
  }
}
