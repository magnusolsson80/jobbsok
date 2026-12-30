use crate::Store;

/// The best new unassessed ads in the inbox, otherwise the best unassessed ones.
pub fn pick_for_auto_ai(store: &Store, count: usize) -> Vec<String> {
    let new: Vec<_> = store.list_jobs("hitta", "", "nya").unwrap_or_default().into_iter().filter(|j| j.ai.is_none()).collect();
    let pool = if new.is_empty() { store.list_jobs("hitta", "", "").unwrap_or_default().into_iter().filter(|j| j.ai.is_none()).collect() } else { new };
    pool.into_iter().take(count).map(|j| j.id).collect()
}
