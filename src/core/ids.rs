use std::collections::HashMap;

/// Short, stable ids for windows (`w1`) and elements (`e1`) so the AI never
/// has to repeat long handles or runtime ids.
#[derive(Default, Debug)]
pub struct IdMap {
    wins: HashMap<u64, u32>,
    win_rev: HashMap<u32, u64>,
    elems: HashMap<(u64, Vec<i32>), u32>,
    elem_rev: HashMap<u32, (u64, Vec<i32>)>,
}

fn parse(id: &str, prefix: char) -> Option<u32> {
    id.strip_prefix(prefix)?.parse().ok()
}

impl IdMap {
    pub fn win_id(&mut self, handle: u64) -> String {
        let next = self.wins.len() as u32 + 1;
        let n = *self.wins.entry(handle).or_insert(next);
        self.win_rev.insert(n, handle);
        format!("w{n}")
    }

    pub fn win_handle(&self, id: &str) -> Option<u64> {
        self.win_rev.get(&parse(id, 'w')?).copied()
    }

    pub fn elem_id(&mut self, handle: u64, key: &[i32]) -> String {
        let next = self.elems.len() as u32 + 1;
        let k = (handle, key.to_vec());
        let n = *self.elems.entry(k.clone()).or_insert(next);
        self.elem_rev.insert(n, k);
        format!("e{n}")
    }

    pub fn elem_key(&self, id: &str) -> Option<(u64, Vec<i32>)> {
        self.elem_rev.get(&parse(id, 'e')?).cloned()
    }
}
