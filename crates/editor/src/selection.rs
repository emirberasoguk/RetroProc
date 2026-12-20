#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub anchor: usize,
    pub head: usize,
}

impl Range {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn point(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn from(self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub ranges: Vec<Range>,
    pub primary: usize,
}

impl Default for Selection {
    fn default() -> Self {
        Self::point(0)
    }
}

impl Selection {
    pub fn point(pos: usize) -> Self {
        Self {
            ranges: vec![Range::point(pos)],
            primary: 0,
        }
    }

    pub fn single(anchor: usize, head: usize) -> Self {
        Self {
            ranges: vec![Range::new(anchor, head)],
            primary: 0,
        }
    }

    pub fn primary(&self) -> Range {
        self.ranges
            .get(self.primary)
            .copied()
            .unwrap_or_else(|| Range::point(0))
    }

    pub fn add_cursor(&mut self, pos: usize) {
        if !self.ranges.iter().any(|r| r.head == pos && r.is_empty()) {
            self.ranges.push(Range::point(pos));
            self.primary = self.ranges.len() - 1;
        }
    }

    pub fn clamp(&mut self, max_chars: usize) {
        for r in &mut self.ranges {
            r.anchor = r.anchor.min(max_chars);
            r.head = r.head.min(max_chars);
        }
        if self.ranges.is_empty() {
            self.ranges.push(Range::point(0));
            self.primary = 0;
        } else if self.primary >= self.ranges.len() {
            self.primary = self.ranges.len() - 1;
        }
    }
}
