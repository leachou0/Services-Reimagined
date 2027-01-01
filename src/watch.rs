#[cfg(test)]
mod tests {
    use super::*;
    fn s(id: &str, state: &str, pid: u32) -> State { State { id: id.into(), state: state.into(), pid } }
    #[test]
    fn same_count_but_other_services_is_noticed() {
        let c = diff(&[s("a", "Running", 1), s("b", "Stopped", 0)], &[s("a", "Running", 1), s("c", "Stopped", 0)]);
        assert_eq!((c.added, c.removed, c.changed.len()), (vec!["c".to_string()], vec!["b".to_string()], 0));
    }
    #[test]
    fn a_restart_between_looks_is_noticed_by_its_pid() {
        assert_eq!(diff(&[s("a", "Running", 1)], &[s("a", "Running", 2)]).changed.len(), 1);
    }
    #[test]
    fn nothing_new_is_empty() { assert!(diff(&[s("a", "Running", 1)], &[s("a", "Running", 1)]).is_empty()); }
}
