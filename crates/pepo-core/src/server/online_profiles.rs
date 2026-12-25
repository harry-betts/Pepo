//! Which profiles are in the game, so that one profile is never in it twice.
//!
//! Vanilla keeps one `ServerPlayer` per profile: `PlayerList.disconnectAllPlayersWithProfile` at
//! login and the check in `ServerConfigurationPacketListenerImpl.handleConfigurationFinished`.
//! Here a profile is claimed before its saved data is read and stays claimed until the data of
//! the player that held it is written again, so a later session always starts from the state the
//! earlier one ended with. The world player lists are not used for this: a player changing
//! dimension is in none of them for a moment.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use uuid::Uuid;

struct Entry<T> {
    id: Uuid,
    name: String,
    claim: u64,
    /// The player holding the profile, once it exists.
    holder: Option<Weak<T>>,
}

struct State<T> {
    entries: Vec<Entry<T>>,
    next_claim: u64,
}

/// The profiles that are joining or in the game.
pub struct OnlineProfiles<T> {
    state: Mutex<State<T>>,
}

/// A profile held for one joining player. Dropping it gives the profile up again unless
/// [`ProfileClaim::keep`] was called.
pub struct ProfileClaim<'a, T> {
    profiles: &'a OnlineProfiles<T>,
    id: Uuid,
    claim: u64,
    kept: bool,
}

/// Why a profile could not be claimed.
pub enum ProfileTaken<T> {
    /// A player in the game holds it.
    By(Arc<T>),
    /// Another connection is joining with it right now.
    ByJoining,
}

impl<T> Default for OnlineProfiles<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                entries: Vec::new(),
                next_claim: 0,
            }),
        }
    }
}

impl<T> OnlineProfiles<T> {
    /// Claims the profile `id` / `name` when no one holds either (names compare without case, as
    /// `PlayerList.getPlayerByName` does).
    pub fn claim(&self, id: Uuid, name: &str) -> Result<ProfileClaim<'_, T>, ProfileTaken<T>> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // a holder that no longer exists cannot give its profile back
        state.entries.retain(|entry| {
            entry
                .holder
                .as_ref()
                .is_none_or(|holder| holder.strong_count() > 0)
        });
        if let Some(entry) = state
            .entries
            .iter()
            .find(|entry| entry.id == id || entry.name.eq_ignore_ascii_case(name))
        {
            return Err(entry
                .holder
                .as_ref()
                .and_then(Weak::upgrade)
                .map_or(ProfileTaken::ByJoining, ProfileTaken::By));
        }
        let claim = state.next_claim;
        state.next_claim += 1;
        state.entries.push(Entry {
            id,
            name: name.to_string(),
            claim,
            holder: None,
        });
        Ok(ProfileClaim {
            profiles: self,
            id,
            claim,
            kept: false,
        })
    }

    /// Gives up the profile `holder` holds. Nothing happens when `holder` is not the object that
    /// holds it, whatever its uuid and name are.
    pub fn release(&self, holder: &Arc<T>) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let before = state.entries.len();
        state.entries.retain(|entry| {
            entry
                .holder
                .as_ref()
                .is_none_or(|held| !std::ptr::eq(held.as_ptr(), Arc::as_ptr(holder)))
        });
        state.entries.len() != before
    }

    /// The player holding the profile `id`, when it is in the game.
    pub fn holder(&self, id: Uuid) -> Option<Arc<T>> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| entry.holder.as_ref())
            .and_then(Weak::upgrade)
    }

    /// How many profiles are joining or in the game.
    pub fn len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .len()
    }

    /// Whether no profile is joining or in the game.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> ProfileClaim<'_, T> {
    /// Names the player that now holds the claimed profile.
    pub fn bind(&self, holder: &Arc<T>) {
        let mut state = self
            .profiles
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = state
            .entries
            .iter_mut()
            .find(|entry| entry.id == self.id && entry.claim == self.claim)
        {
            entry.holder = Some(Arc::downgrade(holder));
        }
    }

    /// The player joined: the profile stays held until [`OnlineProfiles::release`].
    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl<T> Drop for ProfileClaim<'_, T> {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let mut state = self
            .profiles
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .retain(|entry| !(entry.id == self.id && entry.claim == self.claim));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use uuid::Uuid;

    use super::{OnlineProfiles, ProfileTaken};

    const ID: Uuid = Uuid::from_u128(1);
    const OTHER_ID: Uuid = Uuid::from_u128(2);

    /// Joins as the server does: claim, create the player, bind, keep.
    fn join(profiles: &OnlineProfiles<u32>, id: Uuid, name: &str) -> Option<Arc<u32>> {
        let claim = profiles.claim(id, name).ok()?;
        let player = Arc::new(0);
        claim.bind(&player);
        claim.keep();
        Some(player)
    }

    #[test]
    fn one_profile_is_in_the_game_once() {
        let profiles = OnlineProfiles::<u32>::default();
        let first = join(&profiles, ID, "Steve").unwrap();

        // the same uuid, and the same name under another uuid, name the player that is in the way
        for (id, name) in [(ID, "Steve"), (ID, "Other"), (OTHER_ID, "sTEVE")] {
            match profiles.claim(id, name) {
                Err(ProfileTaken::By(holder)) => assert!(Arc::ptr_eq(&holder, &first)),
                _ => panic!("{id} {name} joined a second time"),
            }
        }
        assert!(join(&profiles, OTHER_ID, "Alex").is_some());
        assert_eq!(profiles.len(), 2);
    }

    #[test]
    fn two_connections_joining_at_once_do_not_both_get_in() {
        let profiles = OnlineProfiles::<u32>::default();
        let first = profiles.claim(ID, "Steve").ok().unwrap();
        // the first has not created its player yet
        assert!(matches!(
            profiles.claim(ID, "Steve"),
            Err(ProfileTaken::ByJoining)
        ));
        // a join that fails gives the profile back
        drop(first);
        assert!(profiles.is_empty());
        assert!(join(&profiles, ID, "Steve").is_some());
    }

    #[test]
    fn only_the_holder_gives_its_profile_back() {
        let profiles = OnlineProfiles::<u32>::default();
        let holder = join(&profiles, ID, "Steve").unwrap();

        // an object that only looks the same (a refused second session) changes nothing
        let look_alike = Arc::new(0);
        assert!(!profiles.release(&look_alike));
        assert!(Arc::ptr_eq(&profiles.holder(ID).unwrap(), &holder));
        assert!(profiles.claim(ID, "Steve").is_err());

        assert!(profiles.release(&holder));
        assert!(profiles.holder(ID).is_none());
        let again = join(&profiles, ID, "Steve").unwrap();
        // the earlier holder leaving a second time does not free the new session's profile
        assert!(!profiles.release(&holder));
        assert!(Arc::ptr_eq(&profiles.holder(ID).unwrap(), &again));
    }

    #[test]
    fn concurrent_joins_admit_exactly_one() {
        let profiles = Arc::new(OnlineProfiles::<u32>::default());
        let barrier = Arc::new(std::sync::Barrier::new(8));
        #[expect(
            clippy::needless_collect,
            reason = "every thread is started before the first is joined"
        )]
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let profiles = profiles.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    join(&profiles, ID, "Steve")
                })
            })
            .collect();
        let joined: Vec<_> = handles
            .into_iter()
            .filter_map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(joined.len(), 1);
    }

    #[test]
    fn a_holder_that_is_gone_does_not_keep_the_profile() {
        let profiles = OnlineProfiles::<u32>::default();
        drop(join(&profiles, ID, "Steve"));
        assert!(join(&profiles, ID, "Steve").is_some());
    }
}
