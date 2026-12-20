use ropey::Rope;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Retain(usize),
    Delete(usize),
    Insert(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    pub ops: Vec<Operation>,
    pub len: usize,
    pub len_after: usize,
}

impl ChangeSet {
    pub fn from_change(doc: &Rope, from: usize, to: usize, insert: &str) -> Self {
        let len = doc.len_chars();
        let from = from.min(len);
        let to = to.clamp(from, len);
        let mut ops = Vec::new();
        if from > 0 {
            ops.push(Operation::Retain(from));
        }
        if to > from {
            ops.push(Operation::Delete(to - from));
        }
        let ins_chars = insert.chars().count();
        if ins_chars > 0 {
            ops.push(Operation::Insert(insert.to_string()));
        }
        let tail = len - to;
        if tail > 0 {
            ops.push(Operation::Retain(tail));
        }
        let len_after = len - (to - from) + ins_chars;
        Self {
            ops,
            len,
            len_after,
        }
    }

    pub fn is_empty(&self) -> bool {
        !self
            .ops
            .iter()
            .any(|op| matches!(op, Operation::Delete(n) if *n > 0) || matches!(op, Operation::Insert(s) if !s.is_empty()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub changes: ChangeSet,
}

impl Transaction {
    pub fn from_change(doc: &Rope, from: usize, to: usize, insert: &str) -> Self {
        Self {
            changes: ChangeSet::from_change(doc, from, to, insert),
        }
    }

    pub fn from_full_replace(doc: &Rope, new_text: &str) -> Self {
        let old_len = doc.len_chars();
        let new_chars: Vec<char> = new_text.chars().collect();
        let prefix = doc.chars().zip(&new_chars).take_while(|(a, b)| a == *b).count();
        let suffix = doc
            .chars_at(old_len)
            .reversed()
            .zip(new_chars.iter().rev())
            .take(old_len.min(new_chars.len()) - prefix)
            .take_while(|(a, b)| a == *b)
            .count();
        let (old_end, new_end) = (old_len - suffix, new_chars.len() - suffix);
        let inserted: String = new_chars[prefix..new_end].iter().collect();
        Self::from_change(doc, prefix, old_end, &inserted)
    }

    pub fn apply(&self, doc: &mut Rope) {
        let mut pos = 0usize;
        for op in &self.changes.ops {
            match op {
                Operation::Retain(n) => pos += *n,
                Operation::Delete(n) => {
                    let end = (pos + *n).min(doc.len_chars());
                    if pos < end {
                        doc.remove(pos..end);
                    }
                }
                Operation::Insert(s) => {
                    doc.insert(pos.min(doc.len_chars()), s);
                    pos += s.chars().count();
                }
            }
        }
    }

    pub fn invert(&self, before: &Rope) -> Self {
        let mut inv_ops = Vec::new();
        let mut pos = 0usize;
        for op in &self.changes.ops {
            match op {
                Operation::Retain(n) => {
                    inv_ops.push(Operation::Retain(*n));
                    pos += *n;
                }
                Operation::Delete(n) => {
                    let end = (pos + *n).min(before.len_chars());
                    let deleted = before.slice(pos..end).to_string();
                    if !deleted.is_empty() {
                        inv_ops.push(Operation::Insert(deleted));
                    }
                    pos = end;
                }
                Operation::Insert(s) => {
                    let n = s.chars().count();
                    if n > 0 {
                        inv_ops.push(Operation::Delete(n));
                    }
                }
            }
        }
        Self {
            changes: ChangeSet {
                ops: inv_ops,
                len: self.changes.len_after,
                len_after: self.changes.len,
            },
        }
    }

    pub fn to_char_edits(&self) -> Vec<(usize, usize, String)> {
        let mut edits = Vec::new();
        let mut pos = 0usize;
        let mut i = 0;
        let ops = &self.changes.ops;
        while i < ops.len() {
            match &ops[i] {
                Operation::Retain(n) => {
                    pos += *n;
                    i += 1;
                }
                Operation::Delete(n) => {
                    let del_len = *n;
                    let ins = if let Some(Operation::Insert(s)) = ops.get(i + 1) {
                        i += 2;
                        s.clone()
                    } else {
                        i += 1;
                        String::new()
                    };
                    edits.push((pos, pos + del_len, ins.clone()));
                    pos += ins.chars().count();
                }
                Operation::Insert(s) => {
                    edits.push((pos, pos, s.clone()));
                    pos += s.chars().count();
                    i += 1;
                }
            }
        }
        edits
    }
}
